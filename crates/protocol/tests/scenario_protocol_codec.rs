//! 场景测试：基本类型的编码、包表、成包。
//!
//! 期望的字节都是按原版 26.3 的规则（`VarInt`、`Utf8String`、`FriendlyByteBuf`、`BlockPos.asLong`、`ChunkPos.pack`）
//! 手算的，不拿被测代码算。

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Debug;

use common::*;
use net::{Channel, Limits, Message};
use protocol::codec::{StreamCodec, byte_buf_codecs as c, unit};
use protocol::*;
use world::id::Identifier;

// ---------- 准备 ----------

thread_local! {
    static LARGEST: Cell<usize> = const { Cell::new(0) };
}

/// 记下每个线程单次分配的最大字节数，用来查"按对方声明的长度分配内存"。
struct Watch;

// SAFETY: 分配和释放原样交给系统分配器，另外只改一个不分配内存的线程局部变量。
unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = LARGEST.try_with(|m| m.set(m.get().max(layout.size())));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) }
    }
}

#[global_allocator]
static WATCH: Watch = Watch;

/// 执行 `f`，返回结果和期间最大的一次分配。
fn largest_alloc<T>(f: impl FnOnce() -> T) -> (T, usize) {
    LARGEST.set(0);
    let r = f();
    (r, LARGEST.get())
}

/// 测试自己的 VarInt 写法，照 `VarInt.write`，和被测代码无关。
fn vi(v: i32) -> Vec<u8> {
    let mut v = v as u32;
    let mut out = Vec::new();
    while v & !127 != 0 {
        out.push((v & 127) as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
    out
}

/// 测试自己的字符串写法：字节数加 UTF-8 内容。
fn utf(s: &str) -> Vec<u8> {
    cat(&[&vi(s.len() as i32), s.as_bytes()])
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn enc<C: StreamCodec>(codec: &C, v: &C::Value) -> Vec<u8> {
    let mut out = FriendlyByteBuf::new();
    codec.encode(&mut out, v).unwrap();
    out.into_vec()
}

/// 客户端方向解码，返回值和剩下的字节数。
fn dec<C: StreamCodec>(codec: &C, data: &[u8]) -> Result<(C::Value, usize), CodecError> {
    let mut input = ByteReader::new(data);
    let v = codec.decode(&mut input)?;
    Ok((v, input.remaining()))
}

/// 编码再解码，要得到原来的值、字节正好用完；后面多一个字节时那个字节要留着。返回编出的字节。
fn round<C: StreamCodec<Value: PartialEq + Debug>>(codec: &C, v: C::Value) -> Vec<u8> {
    let mut bytes = enc(codec, &v);
    assert_eq!(dec(codec, &bytes).unwrap(), (v, 0));
    bytes.push(0x55);
    assert_eq!(dec(codec, &bytes).unwrap().1, 1, "多读或少读了字节");
    bytes.pop();
    bytes
}

/// 在每个位置截断都要报错。
fn truncated<C: StreamCodec>(what: &str, codec: &C, full: &[u8]) {
    assert!(matches!(dec(codec, full), Ok((_, 0))), "{what}：完整的数据应当能解");
    for n in 0..full.len() {
        assert!(dec(codec, &full[..n]).is_err(), "{what}：截到 {n} 字节（共 {}）应当报错", full.len());
    }
}

/// 固定种子的随机数，失败能重现。
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// 各种长度都会出现的随机数，VarInt、VarLong 的每种字节数都能碰到。
    fn sized(&mut self) -> u64 {
        let shift = self.next() % 64;
        self.next() >> shift
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn string(&mut self, max: u64) -> String {
        const CHARS: [char; 8] = ['a', ' ', '\0', 'é', '石', '\u{ffff}', '😀', '\u{10ffff}'];
        (0..self.below(max + 1)).map(|_| CHARS[self.below(8) as usize]).collect()
    }
}

// ---------- 基本类型的编码 ----------

/// 能力 net-protocol / 需求「基本类型的编码」 / 场景「和原版的字节一样」
#[test]
fn bytes_match_vanilla() {
    let var_ints: [(i32, &[u8]); 6] = [
        (0, &[0x00]),
        (127, &[0x7f]),
        (128, &[0x80, 0x01]),
        (25565, &[0xdd, 0xc7, 0x01]),
        (2147483647, &[0xff, 0xff, 0xff, 0xff, 0x07]),
        (-1, &[0xff, 0xff, 0xff, 0xff, 0x0f]),
    ];
    for (v, bytes) in var_ints {
        assert_eq!(enc(&c::VAR_INT, &v), bytes, "VarInt {v}");
        assert_eq!(dec(&c::VAR_INT, bytes).unwrap(), (v, 0));
    }

    // 石 是 U+77F3，UTF-8 三个字节；长度写的是字节数，不是字符数。
    assert_eq!(enc(&c::STRING_UTF8, &"石a".to_string()), [4, 0xe7, 0x9f, 0xb3, 0x61]);
    assert_eq!(enc(&c::IDENTIFIER, &id("minecraft:stone")), b"\x0fminecraft:stone");
    assert_eq!(enc(&c::optional(c::VAR_INT), &None), [0]);
    assert_eq!(enc(&c::list(c::VAR_INT), &vec![1, 300]), [2, 1, 0xac, 0x02]);
}

/// 能力 net-protocol / 需求「基本类型的编码」 / 场景「和原版的字节一样」（需求里列的其余类型）
#[test]
fn other_types_match_vanilla() {
    assert_eq!(enc(&c::VAR_LONG, &128), [0x80, 0x01]);
    assert_eq!(enc(&c::VAR_LONG, &-1), [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
    assert_eq!(enc(&c::VAR_LONG, &i64::MAX), [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f]);

    // 定长数都是大端。
    assert_eq!(enc(&c::BOOL, &true), [1]);
    assert_eq!(enc(&c::BOOL, &false), [0]);
    assert_eq!(enc(&c::BYTE, &0xfe), [0xfe]);
    assert_eq!(enc(&c::SHORT, &0x0102), [1, 2]);
    assert_eq!(enc(&c::SHORT, &-2), [0xff, 0xfe]);
    assert_eq!(enc(&c::INT, &0x0102_0304), [1, 2, 3, 4]);
    assert_eq!(enc(&c::LONG, &0x0102_0304_0506_0708), [1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(enc(&c::FLOAT, &1.0), [0x3f, 0x80, 0, 0]);
    assert_eq!(enc(&c::DOUBLE, &-2.0), [0xc0, 0, 0, 0, 0, 0, 0, 0]);

    // 先高 64 位再低 64 位。
    let uuid = Uuid(0xb50ad385_829d_3141_a216_7e7d7539ba7f);
    let uuid_bytes =
        [0xb5, 0x0a, 0xd3, 0x85, 0x82, 0x9d, 0x31, 0x41, 0xa2, 0x16, 0x7e, 0x7d, 0x75, 0x39, 0xba, 0x7f];
    assert_eq!(enc(&c::UUID, &uuid), uuid_bytes);

    assert_eq!(enc(&c::BYTE_ARRAY, &vec![9, 8, 7]), [3, 9, 8, 7]);
    assert_eq!(enc(&c::BYTE_ARRAY, &vec![0; 128])[..3], [0x80, 0x01, 0]);
    assert_eq!(enc(&c::optional(c::VAR_INT), &Some(300)), [1, 0xac, 0x02]);
    assert_eq!(enc(&c::map(c::VAR_INT, c::BOOL), &HashMap::from([(300, true)])), [1, 0xac, 0x02, 1]);
    let either = c::either(c::VAR_INT, c::SHORT);
    assert_eq!(enc(&either, &c::Either::Left(300)), [1, 0xac, 0x02]);
    assert_eq!(enc(&either, &c::Either::Right(300)), [0, 0x01, 0x2c]);

    // x << 38 | z << 12 | y，各取低 26、26、12 位。
    let blocks: [([i32; 3], u64); 6] = [
        ([0, 0, 0], 0),
        ([1, 2, 3], 0x0000_0040_0000_3002),
        ([-1, 0, 0], 0xffff_ffc0_0000_0000),
        ([0, -1, 0], 0x0000_0000_0000_0fff),
        ([0, 0, -1], 0x0000_003f_ffff_f000),
        ([18357644, 831, -20882616], 0x4607_632c_15b4_833f),
    ];
    for (pos, packed) in blocks {
        assert_eq!(enc(&c::BLOCK_POS, &pos), packed.to_be_bytes(), "方块坐标 {pos:?}");
    }
    // x 在低 32 位，z 在高 32 位。
    assert_eq!(enc(&c::CHUNK_POS, &[1, 2]), [0, 0, 0, 2, 0, 0, 0, 1]);
    assert_eq!(enc(&c::CHUNK_POS, &[-1, 0]), [0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]);
    assert_eq!(enc(&c::CHUNK_POS, &[0, -2]), [0xff, 0xff, 0xff, 0xfe, 0, 0, 0, 0]);
}

/// 能力 net-protocol / 需求「基本类型的编码」 / 场景「编码再解码」（边界值）
#[test]
fn round_trip_boundaries() {
    // 每多一个字节的分界两侧。
    for bits in 0..32 {
        for v in [1i32 << bits, (1i32 << bits).wrapping_sub(1), (1i32 << bits).wrapping_neg()] {
            round(&c::VAR_INT, v);
            round(&c::INT, v);
        }
    }
    for bits in 0..64 {
        for v in [1i64 << bits, (1i64 << bits).wrapping_sub(1), (1i64 << bits).wrapping_neg()] {
            round(&c::VAR_LONG, v);
            round(&c::LONG, v);
        }
    }
    for v in [0, 1, -1, i16::MIN, i16::MAX] {
        round(&c::SHORT, v);
    }
    for v in 0..=u8::MAX {
        round(&c::BYTE, v);
    }
    round(&c::BOOL, true);
    round(&c::BOOL, false);
    for v in [0.0, f32::MIN, f32::MAX, f32::MIN_POSITIVE, f32::INFINITY, f32::NEG_INFINITY] {
        round(&c::FLOAT, v);
    }
    for v in [0.0, f64::MIN, f64::MAX, f64::MIN_POSITIVE, f64::INFINITY, f64::NEG_INFINITY] {
        round(&c::DOUBLE, v);
    }
    // -0 和 NaN 用相等比不出来，比位。
    for v in [-0.0f64, f64::NAN] {
        assert_eq!(dec(&c::DOUBLE, &enc(&c::DOUBLE, &v)).unwrap().0.to_bits(), v.to_bits());
        let v = v as f32;
        assert_eq!(dec(&c::FLOAT, &enc(&c::FLOAT, &v)).unwrap().0.to_bits(), v.to_bits());
    }

    // 上限按 UTF-16 单位算：32767 个三字节的字、16383 个占两个单位的表情都放得下。
    for s in [String::new(), "a".repeat(32767), "石".repeat(32767), "😀".repeat(16383)] {
        round(&c::STRING_UTF8, s);
    }
    round(&c::PLAYER_NAME, "a".repeat(16));
    round(&c::string_utf8(3), "石石石".to_string());
    round(&c::IDENTIFIER, id("rmc_test:codec/round-trip_1.x"));
    round(&c::UUID, Uuid(0));
    round(&c::UUID, Uuid(u128::MAX));
    round(&c::BYTE_ARRAY, vec![]);
    round(&c::BYTE_ARRAY, vec![0xff; 200_000]);
    round(&c::byte_array(3), vec![1, 2, 3]);

    round(&c::optional(c::STRING_UTF8), None);
    round(&c::optional(c::STRING_UTF8), Some(String::new()));
    round(&c::list(c::VAR_INT), vec![]);
    // 比预分配的上限（65536）多，照样要能解。
    round(&c::list(c::VAR_INT), (0..70_000).collect());
    round(&c::list_max(c::VAR_INT, 2), vec![1, -1]);
    round(&c::map(c::VAR_INT, c::STRING_UTF8), HashMap::new());

    // 各轴能表示的最小和最大值。
    const H: i32 = 1 << 25;
    for v in [[0, 0, 0], [-H, -2048, -H], [H - 1, 2047, H - 1], [-H, 2047, H - 1], [H - 1, -2048, -H]] {
        round(&c::BLOCK_POS, v);
    }
    for v in [[0, 0], [i32::MIN, i32::MAX], [i32::MAX, i32::MIN], [-1, -1]] {
        round(&c::CHUNK_POS, v);
    }

    round(&c::GAME_PROFILE, GameProfile { id: Uuid(7), name: "a".repeat(16), properties: vec![] });
    round(&c::COMPONENT, Component::literal("石"));
    let nested = Component::Translatable {
        key: "rmc_test.key".into(),
        args: vec![Component::literal(""), Component::translatable_with("rmc_test.inner", ["x"])],
    };
    round(&c::COMPONENT, nested);
}

/// 能力 net-protocol / 需求「基本类型的编码」 / 场景「编码再解码」（随机值）
#[test]
fn round_trip_random() {
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let names = ["rmc_test:codec_a", "rmc_test:codec_b/c", "minecraft:stone"].map(id);
    let either = c::either(c::STRING_UTF8, c::VAR_LONG);
    for _ in 0..500 {
        round(&c::VAR_INT, r.sized() as i32);
        round(&c::VAR_LONG, r.sized() as i64);
        round(&c::BOOL, r.below(2) == 1);
        round(&c::BYTE, r.next() as u8);
        round(&c::SHORT, r.next() as i16);
        round(&c::INT, r.next() as i32);
        round(&c::LONG, r.next() as i64);
        let f = f32::from_bits(r.next() as u32);
        assert_eq!(dec(&c::FLOAT, &enc(&c::FLOAT, &f)).unwrap().0.to_bits(), f.to_bits());
        let d = f64::from_bits(r.next());
        assert_eq!(dec(&c::DOUBLE, &enc(&c::DOUBLE, &d)).unwrap().0.to_bits(), d.to_bits());
        round(&c::STRING_UTF8, r.string(40));
        round(&c::IDENTIFIER, names[r.below(3) as usize]);
        round(&c::UUID, Uuid((r.next() as u128) << 64 | r.next() as u128));
        let n = r.below(300);
        round(&c::BYTE_ARRAY, (0..n).map(|_| r.next() as u8).collect());
        let some = r.below(2) == 1;
        round(&c::optional(c::VAR_LONG), some.then(|| r.sized() as i64));
        let n = r.below(20);
        round(&c::list(c::optional(c::STRING_UTF8)), (0..n).map(|i| (i % 3 != 0).then(|| r.string(5))).collect());
        round(&c::map(c::INT, c::STRING_UTF8), (0..n).map(|_| (r.next() as i32, r.string(5))).collect());

        let s = r.string(10);
        match dec(&either, &enc(&either, &c::Either::Left(s.clone()))).unwrap() {
            (c::Either::Left(got), 0) => assert_eq!(got, s),
            _ => panic!("左边解成了别的"),
        }
        let l = r.sized() as i64;
        match dec(&either, &enc(&either, &c::Either::Right(l))).unwrap() {
            (c::Either::Right(got), 0) => assert_eq!(got, l),
            _ => panic!("右边解成了别的"),
        }

        let h = |r: &mut Rng| (r.next() as i32) >> 6; // 26 位有符号
        let pos = [h(&mut r), (r.next() as i32) >> 20, h(&mut r)];
        round(&c::BLOCK_POS, pos);
        round(&c::CHUNK_POS, [r.next() as i32, r.next() as i32]);
    }
}

/// 能力 net-protocol / 需求「基本类型的编码」 / 场景「坏数据」（VarInt 太长、字符串不对）
#[test]
fn bad_var_ints_and_strings() {
    assert!(dec(&c::VAR_INT, &[0x80, 0x80, 0x80, 0x80, 0x80, 0x00]).is_err());
    assert!(dec(&c::VAR_INT, &[0xff, 0xff, 0xff, 0xff, 0xff, 0x01]).is_err());
    let long = cat(&[&[0x80; 10], &[0x00]]);
    assert!(dec(&c::VAR_LONG, &long).is_err(), "11 个字节的 VarLong");

    let text = [b'a'; 100];
    for n in [-1, i32::MIN] {
        assert!(dec(&c::STRING_UTF8, &cat(&[&vi(n), &text])).is_err(), "长度 {n} 的字符串");
        assert!(dec(&c::BYTE_ARRAY, &cat(&[&vi(n), &text])).is_err(), "长度 {n} 的字节数组");
        assert!(dec(&c::list(c::BYTE), &cat(&[&vi(n), &text])).is_err(), "个数 {n} 的列表");
        assert!(dec(&c::map(c::BYTE, c::BYTE), &cat(&[&vi(n), &text])).is_err(), "个数 {n} 的映射");
    }

    // 内容都在，只是超过上限：字符数超、字节数超（上限的 3 倍）、表情按两个单位算。
    assert!(dec(&c::STRING_UTF8, &utf(&"a".repeat(32767))).is_ok());
    assert!(dec(&c::STRING_UTF8, &utf(&"a".repeat(32768))).is_err());
    assert!(dec(&c::STRING_UTF8, &utf(&"石".repeat(32768))).is_err());
    assert!(dec(&c::STRING_UTF8, &utf(&"😀".repeat(16384))).is_err());
    assert!(dec(&c::PLAYER_NAME, &utf(&"a".repeat(17))).is_err());
    assert!(dec(&c::string_utf8(2), &utf("abc")).is_err());
    assert!(dec(&c::byte_array(2), &[3, 1, 2, 3]).is_err());
    assert!(dec(&c::list_max(c::BYTE, 2), &[3, 1, 2, 3]).is_err());

    // 不是 UTF-8：后续字节不对、多字节的字只有一半、代理项。
    for bad in [&[2, 0xc3, 0x28][..], &[2, 0xe7, 0x9f], &[1, 0xff], &[3, 0xed, 0xa0, 0x80]] {
        assert!(dec(&c::STRING_UTF8, bad).is_err(), "{bad:02x?}");
    }
    for bad in ["Rmc_Test:Upper", "rmc_test:a b", "a:b:c"] {
        assert!(dec(&c::IDENTIFIER, &utf(bad)).is_err(), "{bad} 不是合法的名字");
    }
}

/// 能力 net-protocol / 需求「基本类型的编码」 / 场景「坏数据」（声明 20 亿个元素，不按它分配内存）
#[test]
fn huge_count_does_not_allocate() {
    // 先确认记录分配的办法有效。
    let (_, most) = largest_alloc(|| std::hint::black_box(Vec::<u8>::with_capacity(3 << 20)));
    assert_eq!(most, 3 << 20);

    let data = cat(&[&vi(2_000_000_000), &[1, 1, 1, 1, 1, 1, 1, 1]]);
    fn check<C: StreamCodec>(what: &str, codec: C, data: &[u8]) {
        let (failed, most) = largest_alloc(|| dec(&codec, data).is_err());
        assert!(failed, "{what}：应当报错");
        assert!(most <= 1 << 20, "{what}：一次分配了 {most} 字节");
    }
    check("列表", c::list(c::LONG), &data);
    check("VarInt 列表", c::list(c::VAR_INT), &data);
    check("不占字节的元素", c::list(unit(1u8)), &data);
    check("映射", c::map(c::VAR_INT, c::VAR_INT), &data);
    check("字节数组", c::BYTE_ARRAY, &data);
    check("字符串", c::STRING_UTF8, &data);
}

/// 能力 net-protocol / 需求「基本类型的编码」 / 场景「坏数据」（在任意位置截断；乱来的字节不崩溃）
#[test]
fn truncated_and_garbage() {
    let stone = utf("minecraft:stone");
    truncated("VarInt", &c::VAR_INT, &vi(-1));
    truncated("VarLong", &c::VAR_LONG, &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
    truncated("布尔", &c::BOOL, &[1]);
    truncated("BYTE", &c::BYTE, &[1]);
    truncated("SHORT", &c::SHORT, &[1; 2]);
    truncated("INT", &c::INT, &[1; 4]);
    truncated("LONG", &c::LONG, &[1; 8]);
    truncated("FLOAT", &c::FLOAT, &[1; 4]);
    truncated("DOUBLE", &c::DOUBLE, &[1; 8]);
    truncated("字符串", &c::STRING_UTF8, &utf("石a"));
    truncated("长字符串", &c::STRING_UTF8, &utf(&"a".repeat(200)));
    truncated("Identifier", &c::IDENTIFIER, &stone);
    truncated("UUID", &c::UUID, &[1; 16]);
    truncated("字节数组", &c::BYTE_ARRAY, &[3, 1, 2, 3]);
    truncated("可空", &c::optional(c::IDENTIFIER), &cat(&[&[1], &stone]));
    truncated("列表", &c::list(c::VAR_INT), &[2, 1, 0xac, 0x02]);
    truncated("映射", &c::map(c::VAR_INT, c::BOOL), &[2, 1, 1, 2, 0]);
    truncated("二选一左", &c::either(c::VAR_INT, c::SHORT), &[1, 0xac, 0x02]);
    truncated("二选一右", &c::either(c::VAR_INT, c::SHORT), &[0, 1, 2]);
    truncated("方块坐标", &c::BLOCK_POS, &[1; 8]);
    truncated("区块坐标", &c::CHUNK_POS, &[1; 8]);

    let mut r = Rng(12345);
    for _ in 0..5000 {
        let n = r.below(24);
        let data: Vec<u8> = (0..n).map(|_| r.next() as u8).collect();
        // 只要求不崩溃；解得出来时用掉的不会比给的多。
        let _ = dec(&c::VAR_INT, &data);
        let _ = dec(&c::VAR_LONG, &data);
        let _ = dec(&c::STRING_UTF8, &data);
        let _ = dec(&c::BYTE_ARRAY, &data);
        let _ = dec(&c::list(c::optional(c::STRING_UTF8)), &data);
        let _ = dec(&c::map(c::VAR_INT, c::BYTE_ARRAY), &data);
        let _ = dec(&c::either(c::UUID, c::BLOCK_POS), &data);
        let _ = dec(&c::COMPONENT, &data);
        let _ = dec(&c::GAME_PROFILE, &data);
    }
}

struct Named(Identifier);

/// 能力 net-protocol / 需求「基本类型的编码」 / 场景「服务端不登记客户端编的名字」
#[test]
fn server_does_not_intern_names() {
    // 这几个名字别处都不能出现，也不能先 parse。
    let name = "rmc_test:codec_never_seen_direct";
    let data = utf(name);
    let server = |data: &[u8]| c::IDENTIFIER.decode(&mut ByteReader::with(data, None, false));
    assert!(server(&data).is_err());
    assert_eq!(Identifier::get(name), None, "服务端解码把名字登记了");
    // 套在别的编码里也一样。
    let nested = cat(&[&[1, 1], &data]);
    let list = c::list(c::optional(c::IDENTIFIER));
    assert!(list.decode(&mut ByteReader::with(&nested, None, false)).is_err());
    assert_eq!(Identifier::get(name), None);

    let client = c::IDENTIFIER.decode(&mut ByteReader::with(&data, None, true)).unwrap();
    assert_eq!(client.as_str(), name);
    // 已经有的名字服务端认得。
    assert_eq!(server(&data).unwrap(), client);

    // 按包表的方向走：发往服务端的那张不登记，发往客户端的那张登记。
    let name = "rmc_test:codec_never_seen_in_packet";
    let table = |flow| {
        ProtocolInfoBuilder::new(ConnectionProtocol::Play, flow)
            .add_packet("rmc_test:named", c::IDENTIFIER.map(Named, |n: &Named| n.0), PacketSpec::on(PacketChannel::Chat))
            .build()
            .unwrap()
            .bind(None)
    };
    let data = cat(&[&[0], &utf(name)]);
    assert!(table(PacketFlow::Serverbound).decode(&data).is_err());
    assert_eq!(Identifier::get(name), None, "服务端解包把名字登记了");
    let got = table(PacketFlow::Clientbound).decode(&data).unwrap();
    assert_eq!(got.get::<Named>().unwrap().0.as_str(), name);
}

// ---------- 包表 ----------

#[derive(Debug, PartialEq)]
struct A(i32);
#[derive(Debug, PartialEq)]
struct B(i32);
#[derive(Debug, PartialEq)]
struct C(i32);
/// 走另一条通道的。
#[derive(Debug, PartialEq)]
struct Elsewhere(i32);
#[derive(Debug, PartialEq)]
struct Terminal(i32);
#[derive(Debug, PartialEq)]
struct Fence(i32);
/// 内容一样的两种大包：没标的，和标了已经压过的。
struct Plain(Vec<u8>);
struct Packed(Vec<u8>);

/// 一个 VarInt 的包的编码。
macro_rules! int_codec {
    ($t:ident) => {
        c::VAR_INT.map($t, |p: &$t| p.0)
    };
}

const CHAT: PacketSpec = PacketSpec::on(PacketChannel::Chat);

fn play(flow: PacketFlow) -> ProtocolInfoBuilder {
    ProtocolInfoBuilder::new(ConnectionProtocol::Play, flow)
}

/// 能力 net-protocol / 需求「包表」 / 场景「包号按顺序」
#[test]
fn packet_ids_in_order() {
    let specs = [CHAT, PacketSpec::on(PacketChannel::Chunk).compress(), PacketSpec::on(PacketChannel::Control).terminal()];
    // 名字故意不按字母排，包号只看加入的先后。
    for (flow, prefix) in [(PacketFlow::Clientbound, "clientbound"), (PacketFlow::Serverbound, "serverbound")] {
        let info = play(flow)
            .add_packet("rmc_test:zebra", int_codec!(A), specs[0])
            .add_packet("rmc_test:apple", int_codec!(B), specs[1])
            .add_packet("minecraft:mango", int_codec!(C), specs[2])
            .build()
            .unwrap()
            .bind(None);
        assert_eq!((info.id(), info.flow()), (ConnectionProtocol::Play, flow));

        let mut listed: Vec<_> = info.list_packets().map(|(n, t, s)| (n, t.to_string(), s)).collect();
        listed.sort_by_key(|p| p.0);
        let want = ["rmc_test:zebra", "rmc_test:apple", "minecraft:mango"];
        assert_eq!(listed.len(), 3);
        for (i, (n, name, spec)) in listed.into_iter().enumerate() {
            assert_eq!((n, name), (i, format!("{prefix}/{}", want[i])));
            assert_eq!(spec.channel, specs[i].channel);
            assert_eq!(spec.terminal, i == 2);
            assert_eq!(spec.compress, i == 1);
        }

        assert_eq!(info.encode(&A(300)).unwrap(), [0, 0xac, 0x02]);
        assert_eq!(info.encode(&B(5)).unwrap(), [1, 5]);
        assert_eq!(info.encode(&C(6)).unwrap(), [2, 6]);
        let got = info.decode(&[1, 7]).unwrap();
        assert_eq!(got.get::<B>(), Some(&B(7)));
        assert_eq!(got.packet_type.to_string(), format!("{prefix}/rmc_test:apple"));
    }
}

/// 能力 net-protocol / 需求「包表」 / 场景「重复加入」
#[test]
fn duplicate_packets_rejected() {
    let same_name = play(PacketFlow::Clientbound)
        .add_packet("rmc_test:first", int_codec!(A), CHAT)
        .add_packet("rmc_test:twice", int_codec!(B), CHAT)
        .add_packet("rmc_test:twice", int_codec!(C), CHAT)
        .build();
    let e = same_name.err().expect("名字相同应当报错");
    assert!(e.0.contains("rmc_test:twice"), "{e}");

    // 类型相同、名字不同：报后加的那个。
    let same_type = play(PacketFlow::Clientbound)
        .add_packet("rmc_test:first", int_codec!(A), CHAT)
        .add_packet("rmc_test:second", int_codec!(B), CHAT)
        .add_packet("rmc_test:third", int_codec!(A), CHAT)
        .build();
    let e = same_type.err().expect("类型相同应当报错");
    assert!(e.0.contains("rmc_test:third"), "{e}");
}

fn bound(p: &Protocols, protocol: ConnectionProtocol, flow: PacketFlow) -> std::sync::Arc<ProtocolInfo> {
    p.get(protocol, flow).bind(None)
}

/// 包表里某个名字的包号。
fn packet_id(p: &Protocols, protocol: ConnectionProtocol, flow: PacketFlow, name: &str) -> i32 {
    let info = bound(p, protocol, flow);
    info.list_packets().find(|(_, t, _)| t.id == name).unwrap_or_else(|| panic!("没有 {name}")).0 as i32
}

/// 能发 `A`（走聊天通道）给服务端的包表。
fn chat_protocols() -> Protocols {
    Protocols::new(std::sync::Arc::default(), |b| b, |b| b.add_packet("rmc_test:chat", int_codec!(A), CHAT)).unwrap()
}

/// 服务端从某条连接收到的全部 `A`。
fn chats(server: &Server, from: &str) -> Vec<i32> {
    let one = |e: &ServerEvent| match e {
        ServerEvent::Packet { connection, packet } if connection.profile().unwrap().name == from => {
            packet.get::<A>().map(|a| a.0)
        }
        _ => None,
    };
    server.events.iter().filter_map(one).collect()
}

/// 正常的客户端还在游戏里，发的包服务端还收得到。
fn still_works(server: &mut Server, good: &mut Client, mark: i32) {
    good.inner.send(A(mark)).unwrap();
    wait_until("正常客户端的包", || {
        server.step();
        good.step();
        assert_eq!(good.disconnected(), None, "正常的客户端被牵连断开了");
        chats(server, "Good").contains(&mark)
    });
    assert_eq!(server.inner.players().count(), 1);
}

/// 能力 net-protocol / 需求「包表」 / 场景「不认识的包」（手写字节，登录阶段）
#[test]
fn unknown_packet_from_raw_connection() {
    let protocols = chat_protocols();
    let mut server = Server::new(protocols.clone(), ServerOptions::default(), ServerData::default());
    let mut good = Client::connect(&server, Kind::Quic, protocols.clone(), ClientOptions::new("Good"));
    join(&mut server, &mut good);

    let login = ConnectionProtocol::Login;
    let hello = packet_id(&protocols, login, PacketFlow::Serverbound, "minecraft:hello");
    // 0 号通道：阶段（登录是 0）+ VarInt(包号+1) + 内容。
    let unknown = cat(&[&[0], &vi(9876 + 1), &[1, 2, 3]]);
    let trailing = cat(&[&[0], &vi(hello + 1), &utf("Bad"), &[0; 16], &[0xaa]]);

    let mut mark = 0;
    for kind in NETWORK {
        for (bytes, in_reason) in [(&unknown, "9876"), (&trailing, "minecraft:hello")] {
            let raw = connect_net(server.inner.listener(), kind, Limits::default());
            raw.try_send(Channel::Reliable(0), Message::from(bytes.clone())).unwrap();

            let mut received = Vec::new();
            let mut closed = None;
            wait_until("服务端断开手写字节的连接", || {
                server.step();
                good.step();
                loop {
                    match raw.try_recv() {
                        Ok(Some((_, m))) => received.push(m.into_bytes()),
                        Ok(None) => return false,
                        Err(reason) => {
                            closed = Some(reason);
                            return true;
                        }
                    }
                }
            });
            // 只收到一个带原因的 login_disconnect。
            assert_eq!(received.len(), 1, "{kind:?}：{closed:?}");
            let m = &received[0];
            assert_eq!(m[0], 0, "登录阶段的包");
            assert!((1..128).contains(&m[1]));
            let body = cat(&[&[m[1] - 1], &m[2..]]);
            let packet = bound(&protocols, login, PacketFlow::Clientbound).decode(&body).unwrap();
            let reason = &packet.get::<packets::Disconnect>().expect("应当是断开").reason;
            assert!(format!("{reason:?}").contains(in_reason), "{kind:?}：原因里没有 {in_reason}：{reason:?}");

            mark += 1;
            still_works(&mut server, &mut good, mark);
            assert_eq!(server.inner.connection_count(), 1, "断开的连接没有清掉");
        }
    }
    assert_eq!(server.joined(), 1, "坏的连接不能进游戏");
}

/// 能力 net-protocol / 需求「包表」 / 场景「不认识的包」（已经在游戏里的客户端）
#[test]
fn unknown_packet_in_play() {
    let protocols = chat_protocols();
    let mut server = Server::new(protocols.clone(), ServerOptions::default(), ServerData::default());
    let mut good = Client::connect(&server, Kind::Quic, protocols.clone(), ClientOptions::new("Good"));
    join(&mut server, &mut good);

    let chat = packet_id(&protocols, ConnectionProtocol::Play, PacketFlow::Serverbound, "rmc_test:chat");
    // 4 号通道没有阶段字节；0 号通道有，游戏阶段是 2。
    let cases = [
        (4, cat(&[&vi(9876 + 1), &[1]]), "9876"),
        (0, cat(&[&[2], &vi(9876 + 1), &[1]]), "9876"),
        (4, cat(&[&vi(chat + 1), &[77, 0]]), "rmc_test:chat"),
    ];
    let mut mark = 0;
    for kind in NETWORK {
        for (channel, bytes, in_reason) in &cases {
            let left = server.left().len();
            let mut bad = Client::connect(&server, kind, protocols.clone(), ClientOptions::new("Bad"));
            wait_until("坏客户端先正常进游戏", || {
                server.step();
                good.step();
                bad.step();
                bad.joined() && server.inner.players().count() == 2
            });
            let transport = bad.inner.handle().transport();
            // 前面一个手写的正常包要收到，证明通道和格式没写错。
            mark += 1;
            let ok = cat(&[&vi(chat + 1), &vi(mark)]);
            transport.try_send(Channel::Reliable(4), Message::from(ok)).unwrap();
            wait_until("手写的正常包", || {
                server.step();
                chats(&server, "Bad").contains(&mark)
            });

            transport.try_send(Channel::Reliable(*channel), Message::from(bytes.clone())).unwrap();
            wait_until("服务端报告玩家离开", || {
                server.step();
                good.step();
                server.left().len() > left
            });
            let LeaveReason::Disconnected(reason) = server.left().pop().unwrap() else { panic!("不是断开") };
            assert!(format!("{reason:?}").contains(in_reason), "{kind:?}：原因里没有 {in_reason}：{reason:?}");
            assert!(!chats(&server, "Bad").contains(&77), "多出字节的包不能交给调用方");

            mark += 1;
            still_works(&mut server, &mut good, mark);
        }
    }
}

// ---------- 成包 ----------

/// 发送的服务端、接收的客户端，都在游戏阶段。
struct Pair {
    client: Connection,
    server: Connection,
    _listener: net::Listener,
}

const BUNDLE_KINDS: [Kind; 3] = [Kind::Memory, Kind::MemoryEncoded, Kind::Quic];

impl Pair {
    fn new(kind: Kind) -> Pair {
        let (client, server, _listener) = net_pair(kind, Limits::default());
        let mut client = Connection::new(client, options(kind));
        let mut server = Connection::new(server, options(kind));
        let control = PacketSpec::on(PacketChannel::Control);
        let clientbound = play(PacketFlow::Clientbound)
            .with_bundle_packet("rmc_test:bundle")
            .add_packet("rmc_test:a", int_codec!(A), CHAT)
            .add_packet("rmc_test:b", int_codec!(B), CHAT)
            .add_packet("rmc_test:c", int_codec!(C), CHAT)
            .add_packet("rmc_test:elsewhere", int_codec!(Elsewhere), PacketSpec::on(PacketChannel::World))
            .add_packet("rmc_test:terminal", int_codec!(Terminal), control.terminal())
            .add_packet("rmc_test:fence", int_codec!(Fence), control.fence())
            .add_packet_sized("rmc_test:plain", c::BYTE_ARRAY.map(Plain, |p: &Plain| p.0.clone()), CHAT, |p| p.0.len())
            .add_packet_sized(
                "rmc_test:packed",
                c::BYTE_ARRAY.map(Packed, |p: &Packed| p.0.clone()),
                CHAT.precompressed(),
                |p| p.0.len(),
            )
            .build()
            .unwrap()
            .bind(None);
        let serverbound =
            play(PacketFlow::Serverbound).add_packet("rmc_test:a", int_codec!(A), CHAT).build().unwrap().bind(None);
        server.setup_inbound_protocol(serverbound.clone());
        client.setup_inbound_protocol(clientbound.clone());
        server.handle().setup_outbound_protocol(clientbound);
        client.handle().setup_outbound_protocol(serverbound);
        Pair { client, server, _listener }
    }

    /// 客户端收到的下一个包。
    fn next(&mut self) -> Received {
        let mut got = None;
        wait_until("客户端收到下一个包", || {
            self.server.flush();
            self.client.flush();
            got = self.client.receive();
            assert_eq!(self.client.closed(), None);
            assert_eq!(self.server.closed(), None);
            got.is_some()
        });
        got.unwrap()
    }

    fn send<T: Send + Sync + 'static>(&self, packet: T) -> Result<(), SendError> {
        self.server.handle().send(packet)
    }
}

/// 能力 net-protocol / 需求「成包」 / 场景「一次到齐」
#[test]
fn bundle_arrives_whole() {
    for kind in BUNDLE_KINDS {
        let mut p = Pair::new(kind);
        p.send(A(1)).unwrap();
        p.send(BundlePacket::new().with(C(2)).with(A(3)).with(B(4))).unwrap();
        p.send(A(5)).unwrap();

        assert_eq!(p.next().get::<A>(), Some(&A(1)), "{kind:?}");
        let r = p.next();
        assert_eq!(r.packet_type.to_string(), "clientbound/rmc_test:bundle");
        let subs = &r.get::<BundlePacket>().unwrap_or_else(|| panic!("{kind:?}：第二个应当是成包")).0;
        assert_eq!(subs.len(), 3, "{kind:?}");
        assert_eq!(subs[0].downcast_ref::<C>(), Some(&C(2)), "{kind:?}");
        assert_eq!(subs[1].downcast_ref::<A>(), Some(&A(3)), "{kind:?}");
        assert_eq!(subs[2].downcast_ref::<B>(), Some(&B(4)), "{kind:?}");
        assert_eq!(p.next().get::<A>(), Some(&A(5)), "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「成包」 / 场景「不合规的成包」
#[test]
fn bad_bundles_rejected() {
    let many = |n: i32| BundlePacket((0..n).map(|i| std::sync::Arc::new(A(i)) as AnyPacket).collect());
    for kind in BUNDLE_KINDS {
        let mut p = Pair::new(kind);
        let bad = [
            ("空的", many(0)),
            ("4097 个子包", many(4097)),
            ("不同通道", BundlePacket::new().with(A(1)).with(Elsewhere(2))),
            ("含终结包", BundlePacket::new().with(A(1)).with(Terminal(2))),
            ("只有终结包", BundlePacket::new().with(Terminal(1))),
            ("只有栅栏包", BundlePacket::new().with(Fence(1))),
            ("套着成包", BundlePacket::new().with(A(1)).with(BundlePacket::new().with(A(2)))),
        ];
        for (i, (what, bundle)) in bad.into_iter().enumerate() {
            let e = p.send(bundle).expect_err(what);
            assert!(matches!(e, SendError::BadPacket(_)), "{kind:?} {what}：{e:?}");
            // 终结包没有发出去，出站的阶段不能变。
            assert_eq!(p.server.handle().outbound_protocol(), Some(ConnectionProtocol::Play), "{kind:?} {what}");
            // 什么也没发出：在每条用到的通道上，下一个到的都是后来发的。
            let i = i as i32;
            p.send(A(100 + i)).unwrap();
            assert_eq!(p.next().get::<A>(), Some(&A(100 + i)), "{kind:?} {what}");
            p.send(Elsewhere(200 + i)).unwrap();
            assert_eq!(p.next().get::<Elsewhere>(), Some(&Elsewhere(200 + i)), "{kind:?} {what}");
            p.send(Fence(300 + i)).unwrap();
            assert_eq!(p.next().get::<Fence>(), Some(&Fence(300 + i)), "{kind:?} {what}");
        }

        // 正好 4096 个可以，连接也还能发成包。
        p.send(many(4096)).unwrap();
        let r = p.next();
        let subs = &r.get::<BundlePacket>().unwrap().0;
        assert_eq!(subs.len(), 4096, "{kind:?}");
        assert!(subs.iter().enumerate().all(|(i, s)| s.downcast_ref::<A>() == Some(&A(i as i32))), "{kind:?}：次序变了");
    }
}

// ---------- 已经压过的包 ----------

/// 能力 net-protocol / 需求「已经压过的包」 / 场景「标了的不再压」
#[test]
fn precompressed_packets_are_not_compressed() {
    const MIB: usize = 1 << 20;
    let mut p = Pair::new(Kind::Quic);
    let data = b"minecraft:stone;".repeat(MIB / 16);
    let sent = |p: &Pair| p.server.handle().transport().stats().bytes_sent;

    let start = sent(&p);
    p.send(Plain(data.clone())).unwrap();
    assert!(p.next().get::<Plain>().is_some_and(|r| r.0 == data), "没标的：内容变了");
    // 计数可能比包到对端晚一点点
    wait_until("没标的发送字节数变多", || sent(&p) > start);
    let plain = sent(&p) - start;
    assert!(plain < 200_000, "没标的发了 {plain} 字节");

    let start = sent(&p);
    p.send(Packed(data.clone())).unwrap();
    assert!(p.next().get::<Packed>().is_some_and(|r| r.0 == data), "标了的：内容变了");
    wait_until("标了的发送字节数到 1 MiB", || sent(&p) - start >= MIB as u64);
}
