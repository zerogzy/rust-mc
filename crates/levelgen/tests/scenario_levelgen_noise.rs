//! 能力 levelgen-noise 的场景测试：和官方 26.3 jar 导出的对照数据逐位比。
//! 数据格式见 tests/data/README.md。要读本机的官方 jar，找不到就失败。

use std::collections::{BTreeSet, HashMap};
use std::fmt::Debug;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Arc, OnceLock};

use levelgen::*;

const SEEDS: [i64; 3] = [0, 12345, -4172144997902289642];
const RANDOM: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/random.txt"));
const NOISE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/noise.txt"));
const ROUTER: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/router.txt"));
const CHUNKS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/chunks.txt"));
const CHUNKS_ZIP: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/chunks.zip"));

/// 记不一致：总数，加前几处的说明
#[derive(Default)]
struct Diff {
    checked: usize,
    bad: usize,
    first: Vec<String>,
}

impl Diff {
    fn check(&mut self, ok: bool, message: impl FnOnce() -> String) {
        self.checked += 1;
        if !ok {
            self.bad += 1;
            if self.first.len() < 8 {
                self.first.push(message());
            }
        }
    }

    fn merge(parts: Vec<Diff>) -> Diff {
        let mut all = Diff::default();
        for p in parts {
            all.checked += p.checked;
            all.bad += p.bad;
            all.first.extend(p.first);
        }
        all.first.truncate(8);
        all
    }

    fn finish(self, what: &str) {
        assert!(self.checked > 0, "{what}：一条都没比到");
        assert!(self.bad == 0, "{what}：比了 {} 处，{} 处不一致，前几处：\n{}", self.checked, self.bad, self.first.join("\n"));
    }
}

fn parse<T: FromStr<Err: Debug>>(s: &str) -> T {
    s.parse().unwrap_or_else(|e| panic!("对照数据解析不了 {s:?}：{e:?}"))
}

fn bits32(s: &str) -> u32 {
    u32::from_str_radix(s, 16).unwrap_or_else(|e| panic!("不是 f32 的位 {s:?}：{e}"))
}

fn bits64(s: &str) -> u64 {
    u64::from_str_radix(s, 16).unwrap_or_else(|e| panic!("不是 64 位十六进制 {s:?}：{e}"))
}

/// 对照数据里以 kind 开头的行，拆成字段（不含 kind）；一行都没有就失败
fn rows(text: &'static str, kind: &str) -> Vec<Vec<&'static str>> {
    let rows: Vec<Vec<_>> = text
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|f| f.first() == Some(&kind))
        .map(|f| f[1..].to_vec())
        .collect();
    assert!(!rows.is_empty(), "对照数据里没有 {kind} 行");
    rows
}

/// 最多 4 个线程分着算，结果按原来的次序
fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let f = &f;
    std::thread::scope(|s| {
        let threads: Vec<_> = items
            .chunks(items.len().div_ceil(4).max(1))
            .map(|part| s.spawn(move || part.iter().map(f).collect::<Vec<R>>()))
            .collect();
        threads.into_iter().flat_map(|t| t.join().expect("线程里失败了，见上面的信息")).collect()
    })
}

fn data() -> &'static WorldgenData {
    static DATA: OnceLock<WorldgenData> = OnceLock::new();
    DATA.get_or_init(|| {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试要读它");
        WorldgenData::open(&jar).expect("读官方 jar 失败")
    })
}

fn new_generator(seed: i64, solid: bool) -> ChunkGenerator {
    let mut settings = data().noise_settings("overworld").expect("读 overworld 噪声设置失败");
    if solid {
        settings = settings.without_caves().expect("去掉洞穴失败");
    }
    ChunkGenerator::new(data(), settings, MultiNoiseBiomeSource::overworld(), seed).expect("建生成器失败")
}

/// solid：底层取法；否则完整取法
fn generator(seed: i64, solid: bool) -> &'static ChunkGenerator {
    static ALL: [OnceLock<ChunkGenerator>; 6] = [const { OnceLock::new() }; 6];
    let i = SEEDS.iter().position(|&s| s == seed).unwrap_or_else(|| panic!("没料到的种子 {seed}"));
    ALL[i * 2 + solid as usize].get_or_init(|| new_generator(seed, solid))
}

/// 对照区块：种子、cx、cz
fn chunks() -> Vec<(i64, i32, i32)> {
    let list: Vec<_> = CHUNKS
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|f| !f.is_empty())
        .map(|f| (parse(f[0]), parse(f[1]), parse(f[2])))
        .collect();
    assert!(!list.is_empty(), "chunks.txt 是空的");
    list
}

/// 全部对照区块不铺地表的结果，次序同 chunks()，几条测试共用
fn fills(solid: bool) -> &'static [Chunk] {
    static ALL: [OnceLock<Vec<Chunk>>; 2] = [const { OnceLock::new() }; 2];
    ALL[solid as usize].get_or_init(|| parallel(&chunks(), |&(seed, cx, cz)| generator(seed, solid).fill(cx, cz)))
}

/// 导出的一个区块的方块名，下标 (y + 64) + (x + z*16)*384
fn exported(seed: i64, cx: i32, cz: i32, kind: &str) -> Vec<&'static str> {
    static FILES: OnceLock<HashMap<String, String>> = OnceLock::new();
    let files = FILES.get_or_init(|| {
        let mut zip = zip::ZipArchive::new(Cursor::new(CHUNKS_ZIP)).expect("chunks.zip 打不开");
        (0..zip.len())
            .map(|i| {
                let mut file = zip.by_index(i).expect("chunks.zip 读不了");
                let mut text = String::new();
                file.read_to_string(&mut text).expect("chunks.zip 里的文件不是文本");
                (file.name().to_string(), text)
            })
            .collect()
    });
    let path = format!("{seed}/{cx}_{cz}/{kind}.txt");
    let mut lines = files.get(&path).unwrap_or_else(|| panic!("chunks.zip 里没有 {path}")).lines();
    let palette: Vec<&str> = lines.next().expect("没有调色板").split_whitespace().collect();
    let mut blocks = Vec::with_capacity(256 * 384);
    for (column, line) in lines.enumerate() {
        for run in line.split_whitespace() {
            let (index, count) = run.split_once('*').unwrap_or_else(|| panic!("{path}：游程写法不对 {run:?}"));
            blocks.extend(std::iter::repeat_n(palette[parse::<usize>(index)], parse(count)));
        }
        assert_eq!(blocks.len(), (column + 1) * 384, "{path}：第 {column} 列不是 384 格");
    }
    assert_eq!(blocks.len(), 256 * 384, "{path}：不是 256 列");
    blocks
}

/// 一种取法的全部对照区块和导出的逐格比
fn check_fills(solid: bool, kind: &str) {
    let mut diff = Diff::default();
    for ((seed, cx, cz), chunk) in chunks().into_iter().zip(fills(solid)) {
        assert_eq!((chunk.min_y(), chunk.height()), (-64, 384), "种子 {seed} 区块 {cx},{cz} 的高度范围");
        for (i, want) in exported(seed, cx, cz, kind).into_iter().enumerate() {
            let (x, y, z) = (i / 384 % 16, i as i32 % 384 - 64, i / 384 / 16);
            let got = chunk.get(x, y, z).name();
            diff.check(got == want, || format!("种子 {seed} 区块 {cx},{cz} 内 {x},{y},{z}：期望 {want}，实际 {got}"));
        }
    }
    diff.finish(kind);
}

fn source(kind: &str, seed: i64) -> RandomSource {
    match kind {
        "xoroshiro" => RandomSource::xoroshiro(seed),
        "legacy" => RandomSource::legacy(seed),
        _ => panic!("不认识的随机源 {kind}"),
    }
}

// 场景：顺序取数
#[test]
fn random_sequence() {
    let mut diff = Diff::default();
    let mut kinds = BTreeSet::new();
    for row in rows(RANDOM, "sequence") {
        let mut random = source(row[0], parse(row[1]));
        for (i, item) in row[2..].iter().enumerate() {
            let (op, want) = item.split_once(':').unwrap_or_else(|| panic!("写法不对 {item:?}"));
            // 都化成导出的写法再比：浮点是位的十六进制，相等即逐位相等
            let got = match op {
                "int" => random.next_int().to_string(),
                "long" => random.next_long().to_string(),
                "float" => format!("{:x}", random.next_float().to_bits()),
                "double" => format!("{:x}", random.next_double().to_bits()),
                "bool" => random.next_boolean().to_string(),
                "gaussian" => format!("{:x}", random.next_gaussian().to_bits()),
                _ => {
                    let bound = op.strip_prefix("bounded/").unwrap_or_else(|| panic!("不认识的取数 {op}"));
                    random.next_int_bounded(parse(bound)).to_string()
                }
            };
            kinds.insert((row[0], op.split('/').next().unwrap()));
            diff.check(got == want, || format!("{} 种子 {} 第 {i} 个 {op}：期望 {want}，实际 {got}", row[0], row[1]));
        }
    }
    assert_eq!(kinds.len(), 2 * 7, "两种随机源、七种取数没有都比到：{kinds:?}");
    diff.finish("顺序取数");
}

// 场景：按位置和按名字派生
#[test]
fn random_fork() {
    let mut diff = Diff::default();
    let mut kinds = BTreeSet::new();
    let mut negative = false;
    for row in rows(RANDOM, "at") {
        let [x, y, z] = [row[2], row[3], row[4]].map(parse::<i32>);
        negative |= x < 0 || z < 0;
        let (want, got) = (parse::<i64>(row[5]), source(row[0], parse(row[1])).fork_positional().at(x, y, z).next_long());
        kinds.insert(("at", row[0]));
        diff.check(got == want, || format!("{} 种子 {} at({x},{y},{z})：期望 {want}，实际 {got}", row[0], row[1]));
    }
    for row in rows(RANDOM, "hash") {
        let name = if row[2] == "-" { "" } else { row[2] };
        let (want, got) = (parse::<i64>(row[3]), source(row[0], parse(row[1])).fork_positional().from_hash_of(name).next_long());
        kinds.insert(("hash", row[0]));
        diff.check(got == want, || format!("{} 种子 {} 名字 {name:?}：期望 {want}，实际 {got}", row[0], row[1]));
    }
    assert!(negative, "对照数据里没有负坐标");
    assert_eq!(kinds.len(), 4, "两种随机源的两种派生没有都比到：{kinds:?}");
    diff.finish("派生");
}

// 场景：每个登记的噪声
#[test]
fn every_registered_noise() {
    let mut noises = HashMap::new();
    let mut diff = Diff::default();
    for row in rows(NOISE, "noise") {
        let (seed, name) = (parse::<i64>(row[0]), row[1]);
        let noise = noises
            .entry((seed, name))
            .or_insert_with(|| generator(seed, false).state().noise(name).unwrap_or_else(|e| panic!("噪声 {name}：{e}")));
        let [x, y, z] = [row[2], row[3], row[4]].map(|s| f64::from_bits(bits64(s)));
        let (want, got) = (bits32(row[5]), noise.get(x, y, z).to_bits());
        diff.check(got == want, || format!("种子 {seed} {name} ({x},{y},{z})：期望 {want:x}，实际 {got:x}"));
    }
    // jar 里登记的每个噪声、每个种子都要有对照
    let names = data().noise_names();
    assert!(!names.is_empty(), "jar 里一个噪声都没读到");
    for seed in SEEDS {
        let missing: Vec<_> = names.iter().filter(|n| !noises.contains_key(&(seed, n.as_str()))).collect();
        assert!(missing.is_empty(), "种子 {seed} 没有对照数据的噪声：{missing:?}");
    }
    diff.finish("登记的噪声");
}

// 场景：每个登记的噪声（同一需求里的 SimplexNoise 和 BlendedNoise）
#[test]
fn simplex_and_blended_noise() {
    let mut diff = Diff::default();
    for row in rows(NOISE, "simplex") {
        let noise = SimplexNoise::new(&mut RandomSource::legacy(parse(row[0])));
        let [x, y, z] = [row[1], row[2], row[3]].map(|s| f64::from_bits(bits64(s)));
        for (what, want, got) in [("二维", row[4], noise.get2(x, y)), ("三维", row[5], noise.get3(x, y, z))] {
            let (want, got) = (bits32(want), got.to_bits());
            diff.check(got == want, || format!("simplex {what} 种子 {} ({x},{y},{z})：期望 {want:x}，实际 {got:x}", row[0]));
        }
    }
    let blended = BlendedNoise { xz_scale: 0.25, y_scale: 0.125, xz_factor: 80.0, y_factor: 160.0, smear_scale_multiplier: 8.0 };
    for row in rows(NOISE, "blended") {
        let sampler = blended.compile(&mut RandomSource::xoroshiro(parse(row[0])));
        let [x, y, z] = [row[1], row[2], row[3]].map(parse::<i32>);
        let (want, got) = (bits32(row[4]), sampler.sample_value(&mut SamplerContext::uncached(), x, y, z).to_bits());
        diff.check(got == want, || format!("blended 种子 {} ({x},{y},{z})：期望 {want:x}，实际 {got:x}", row[0]));
    }
    diff.finish("simplex、blended");
}

// 场景：全部噪声设置都读得进来
#[test]
fn all_noise_settings_load() {
    for name in ["overworld", "large_biomes", "amplified", "nether", "end", "caves", "floating_islands"] {
        let settings = data().noise_settings(name).unwrap_or_else(|e| panic!("{name}：{e}"));
        let state = RandomState::new(data(), &settings, 0).unwrap_or_else(|e| panic!("{name}：{e}"));
        for item in NoiseRouter::NAMES {
            let function = settings.noise_router.get(item).unwrap_or_else(|| panic!("{name} 的路由没有 {item}"));
            let value = state.sampler(function).sample_value(&mut SamplerContext::uncached(), 5, settings.min_y + 9, -7);
            assert!(value.is_finite(), "{name} 的 {item} 采出 {value}");
        }
    }
}

/// 用给定的文件造数据再取密度函数；错误可以在造的时候报，也可以在取的时候报
fn load_function(files: &[(&str, &str)], name: &str) -> Result<(), Error> {
    WorldgenData::from_files(files.iter().copied())?.density_function(name).map(|_| ())
}

// 场景：不认识的密度函数类型
#[test]
fn unknown_density_function_type() {
    let outer = ("density_function/outer.json", r#"{"type":"minecraft:abs","input":"minecraft:inner"}"#);
    // 对照：同样的形状、类型都认识时读得进来
    let good = ("density_function/inner.json", r#"{"type":"minecraft:abs","input":1.0}"#);
    load_function(&[outer, good], "outer").expect("类型都认识时应该成功");

    let direct = ("density_function/inner.json", r#"{"type":"minecraft:no_such_type","input":1.0}"#);
    let nested = ("density_function/inner.json", r#"{"type":"minecraft:abs","input":{"type":"minecraft:no_such_type"}}"#);
    // 直接取；经引用走到；经引用走到、又嵌在别的函数里
    for (files, name) in [(vec![direct], "inner"), (vec![outer, direct], "outer"), (vec![outer, nested], "outer")] {
        let error = load_function(&files, name).expect_err("不认识的类型应该报错").to_string();
        assert!(error.contains("density_function/inner.json"), "错误里没有出错的文件：{error}");
        assert!(error.contains("no_such_type"), "错误里没有那个类型：{error}");
    }
}

// 场景：没有这个 jar
#[test]
fn missing_or_broken_jar() {
    let dir = std::env::temp_dir().join(format!("rmc-test-levelgen-noise-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("建临时目录失败");
    let not_zip: PathBuf = dir.join("not-a-zip.jar");
    std::fs::write(&not_zip, "这不是 zip").expect("写临时文件失败");
    let missing = WorldgenData::open(&dir.join("missing.jar")).map(|_| ());
    let broken = WorldgenData::open(&not_zip).map(|_| ());
    std::fs::remove_dir_all(&dir).expect("删临时目录失败");
    assert!(missing.is_err(), "路径不存在应该报错");
    assert!(broken.is_err(), "不是 zip 应该报错");
}

// 场景：没有这个 jar（同一需求里的“数据缺失”：错误要说明是哪个文件）
#[test]
fn missing_data_names_the_file() {
    let error = WorldgenData::from_files([])
        .and_then(|d| d.noise_settings("overworld").map(|_| ()))
        .expect_err("没有数据应该报错")
        .to_string();
    assert!(error.contains("noise_settings/overworld.json"), "错误里没有缺的文件：{error}");
}

// 场景：引用成环
#[test]
fn reference_cycle() {
    let a = ("density_function/a.json", r#"{"type":"minecraft:abs","input":"minecraft:b"}"#);
    let b = ("density_function/b.json", r#"{"type":"minecraft:abs","input":"minecraft:a"}"#);
    let own = ("density_function/own.json", r#"{"type":"minecraft:abs","input":"minecraft:own"}"#);
    for (files, name) in [(vec![a, b], "a"), (vec![a, b], "b"), (vec![own], "own")] {
        assert!(load_function(&files, name).is_err(), "从 {name} 开始成环，应该报错");
    }
}

/// 路由项的采样器；solid_final_density 是底层取法的 final_density
fn router_sampler(seed: i64, item: &str) -> Arc<dyn DensitySampler> {
    let (solid, name) = if item == "solid_final_density" { (true, "final_density") } else { (false, item) };
    let generator = generator(seed, solid);
    let function = generator.settings().noise_router.get(name).unwrap_or_else(|| panic!("路由没有 {name}"));
    generator.state().sampler(function)
}

/// 每个种子的路由八项和 solid_final_density 都要有对照
fn assert_router_covered(rows: &[Vec<&str>]) {
    let seen: BTreeSet<(i64, &str)> = rows.iter().map(|r| (parse(r[0]), r[1])).collect();
    for seed in SEEDS {
        for item in NoiseRouter::NAMES.into_iter().chain(["solid_final_density"]) {
            assert!(seen.contains(&(seed, item)), "种子 {seed} 的 {item} 没有对照数据");
        }
    }
}

// 场景：路由各项按单点
#[test]
fn router_by_value() {
    let rows = rows(ROUTER, "value");
    assert_router_covered(&rows);
    let mut samplers = HashMap::new();
    let mut diff = Diff::default();
    for row in &rows {
        let (seed, item) = (parse::<i64>(row[0]), row[1]);
        let sampler = samplers.entry((seed, item)).or_insert_with(|| router_sampler(seed, item));
        let [x, y, z] = [row[2], row[3], row[4]].map(parse::<i32>);
        let (want, got) = (bits32(row[5]), sampler.sample_value(&mut SamplerContext::uncached(), x, y, z).to_bits());
        diff.check(got == want, || format!("种子 {seed} {item} ({x},{y},{z})：期望 {want:x}，实际 {got:x}"));
    }
    diff.finish("路由单点");
}

// 场景：路由各项按体积
#[test]
fn router_by_volume() {
    let rows = rows(ROUTER, "volume");
    assert_router_covered(&rows);
    let parts = parallel(&rows, |row| {
        let (seed, item, cx, cz) = (parse::<i64>(row[0]), row[1], parse::<i32>(row[2]), parse::<i32>(row[3]));
        let volume = DensityVolume::blocks(16, 384, 16, cx * 16, -64, cz * 16);
        let mut output = vec![0f32; volume.size()];
        assert_eq!(output.len(), 16 * 384 * 16, "整块体积的点数");
        router_sampler(seed, item).sample_volume(&mut SamplerContext::cached(), &mut output, &volume);
        let mut diff = Diff::default();
        // 先比抽样的值，能指出位置；哈希管住其余的
        for sample in &row[5..] {
            let (index, want) = sample.split_once(':').unwrap_or_else(|| panic!("写法不对 {sample:?}"));
            let (i, want) = (parse::<usize>(index), bits32(want));
            let got = output[i].to_bits();
            let (x, y, z) = (cx * 16 + (i / 384 % 16) as i32, (i % 384) as i32 - 64, cz * 16 + (i / 384 / 16) as i32);
            diff.check(got == want, || format!("种子 {seed} {item} 区块 {cx},{cz} 的 ({x},{y},{z})：期望 {want:x}，实际 {got:x}"));
        }
        let hash = output.iter().fold(0xcbf29ce484222325u64, |h, v| (h ^ v.to_bits() as u64).wrapping_mul(0x100000001b3));
        let want = bits64(row[4]);
        diff.check(hash == want, || format!("种子 {seed} {item} 区块 {cx},{cz} 整块哈希：期望 {want:x}，实际 {hash:x}"));
        diff
    });
    Diff::merge(parts).finish("路由体积");
}

// 场景：和采样的先后、线程无关
#[test]
fn independent_of_order_and_threads() {
    let seed = 12345;
    // 相邻的一片，加上远处的两块
    let mut list: Vec<(i32, i32)> = (-1..2).flat_map(|z| (-2..1).map(move |x| (x, z))).collect();
    list.extend([(1000, -2000), (-3000, 500)]);
    // 每次用新的生成器，免得后面的吃到前面留下的状态
    let forward: Vec<Chunk> = {
        let g = new_generator(seed, false);
        list.iter().map(|&(x, z)| g.generate(x, z)).collect()
    };
    let backward: Vec<(usize, Chunk)> = {
        let g = new_generator(seed, false);
        list.iter().enumerate().rev().map(|(i, &(x, z))| (i, g.generate(x, z))).collect()
    };
    // 4 个线程共用一个生成器，隔 4 个取一个，相邻的区块同时在算
    let threaded: Vec<(usize, Chunk)> = {
        let (g, list) = (&new_generator(seed, false), &list);
        std::thread::scope(|s| {
            let threads: Vec<_> = (0..4)
                .map(|t| s.spawn(move || (t..list.len()).step_by(4).map(|i| (i, g.generate(list[i].0, list[i].1))).collect::<Vec<_>>()))
                .collect();
            threads.into_iter().flat_map(|t| t.join().expect("生成线程失败了")).collect()
        })
    };
    let mut diff = Diff::default();
    for (how, chunks) in [("倒序", backward), ("分线程", threaded)] {
        assert_eq!(chunks.len(), list.len());
        for (i, chunk) in chunks {
            let (cx, cz) = list[i];
            let first = &forward[i];
            assert_eq!((chunk.min_y(), chunk.height()), (first.min_y(), first.height()), "{how} 区块 {cx},{cz} 的高度范围");
            for (x, z) in columns() {
                for y in first.min_y()..first.min_y() + first.height() {
                    let (want, got) = (first.get(x, y, z), chunk.get(x, y, z));
                    diff.check(got == want, || format!("种子 {seed} {how} 区块 {cx},{cz} 内 {x},{y},{z}：正序 {want:?}，实际 {got:?}"));
                }
            }
        }
    }
    diff.finish("次序和线程");
}

/// 区块里的 256 列
fn columns() -> impl Iterator<Item = (usize, usize)> {
    (0..16).flat_map(|z| (0..16).map(move |x| (x, z)))
}

// 场景：每个方块和原版一致
#[test]
fn full_fill_matches_vanilla() {
    check_fills(false, "full_fill");
}

// 场景：和原版去掉那几项后一致
#[test]
fn solid_fill_matches_vanilla() {
    check_fills(true, "solid_fill");
}

// 场景：和原版去掉那几项后一致（同一需求里的“找不到该去掉的部分时返回错误”）
#[test]
fn without_caves_fails_when_nothing_to_remove() {
    let nether = data().noise_settings("nether").expect("读 nether 失败");
    assert!(nether.without_caves().is_err(), "下界没有那几项，应该报错");
    let solid = generator(0, true).settings();
    assert!(solid.without_caves().is_err(), "已经去掉过，再去一次应该报错");
}

// 场景：地下没有洞
#[test]
fn solid_has_no_caves_underground() {
    let mut diff = Diff::default();
    let mut holes_in_full = 0;
    for (i, (seed, cx, cz)) in chunks().into_iter().enumerate() {
        let (solid, full) = (&fills(true)[i], &fills(false)[i]);
        let stone = generator(seed, true).settings().default_block;
        let level = router_sampler(seed, "chunk_surface_level");
        for (x, z) in columns() {
            let (wx, wz) = (cx * 16 + x as i32, cz * 16 + z as i32);
            let top = level.sample_value(&mut SamplerContext::uncached(), wx, 0, wz).floor() as i32 - 8;
            for y in solid.min_y()..top.min(solid.min_y() + solid.height()) {
                let got = solid.get(x, y, z);
                diff.check(got == stone, || format!("种子 {seed} ({wx},{y},{wz})，界线 {top}：期望 {}，实际 {}", stone.name(), got.name()));
                holes_in_full += (full.get(x, y, z) != stone) as usize;
            }
        }
    }
    // 同一范围里完整取法得有洞，否则这条测试什么都没验到
    assert!(holes_in_full > 0, "这批区块的完整取法在地下也没有洞，换一批");
    diff.finish("地下没有洞");
}

/// 一列里最高的默认方块；没有就是最低处再减 1
fn top_of(chunk: &Chunk, x: usize, z: usize, stone: BlockState) -> i32 {
    let min = chunk.min_y();
    (min..min + chunk.height()).rev().find(|&y| chunk.get(x, y, z) == stone).unwrap_or(min - 1)
}

// 场景：地表不低于完整取法
#[test]
fn solid_surface_not_below_full() {
    let mut diff = Diff::default();
    let mut equal = 0;
    for (i, (seed, cx, cz)) in chunks().into_iter().enumerate() {
        let stone = generator(seed, true).settings().default_block;
        for (x, z) in columns() {
            let [solid, full] = [true, false].map(|s| top_of(&fills(s)[i], x, z, stone));
            equal += (solid == full) as usize;
            diff.check(solid >= full, || format!("种子 {seed} 区块 {cx},{cz} 列 {x},{z}：完整 {full}，底层 {solid}"));
        }
    }
    let total = diff.checked;
    diff.finish("底层的地表低于完整的");
    assert!(equal * 2 > total, "{total} 列里只有 {equal} 列相等，不到多数");
}

// 场景：和整列生成的一致
#[test]
fn band_matches_whole_column() {
    band_matches(|seed| generator(seed, true), &chunks());
}

// 场景：和整列生成的一致（石柱、冰山高出地表很多的地方，和地表起伏大的一片）
#[test]
fn band_matches_where_surface_grows() {
    let area = |seed, x, z| (0..100).map(move |i| (seed, x - 5 + i % 10, z - 5 + i / 10));
    let near: Vec<_> = area(12345, -624, -224).chain(area(0, -160, 176)).chain(area(-4172144997902289642, 250, 1500)).collect();
    band_matches(|seed| generator(seed, true), &near);
    // 放大化的地形起伏最大，预估的高度离实际最远
    let settings = data().noise_settings("amplified").unwrap().without_caves().unwrap();
    let amplified = ChunkGenerator::new(data(), settings, MultiNoiseBiomeSource::overworld(), 12345).unwrap();
    band_matches(|_| &amplified, &area(12345, 0, 0).chain(area(12345, 300, -200)).collect::<Vec<_>>());
}

fn band_matches<'a>(generator: impl Fn(i64) -> &'a ChunkGenerator + Sync, chunks: &[(i64, i32, i32)]) {
    let parts = parallel(chunks, |&(seed, cx, cz)| {
        let g = generator(seed);
        let stone = g.settings().default_block;
        let (whole, band) = (g.generate(cx, cz), g.generate_band(cx, cz));
        let (low, high) = (band.min_y(), band.min_y() + band.height());
        let (bottom, top) = (whole.min_y(), whole.min_y() + whole.height());
        let at = format!("种子 {seed} 区块 {cx},{cz}（段 {low}..{high}）");
        assert!(band.height() > 0 && band.height() < whole.height(), "{at}：段应该比整列 {bottom}..{top} 矮");
        assert!(low >= bottom && high <= top, "{at}：段超出了整列 {bottom}..{top}");
        let mut diff = Diff::default();
        for (x, z) in columns() {
            for y in bottom..top {
                let want = whole.get(x, y, z);
                if y >= high {
                    diff.check(want != stone, || format!("{at} 内 {x},{y},{z}：段以上整列里有默认方块"));
                } else if y >= low {
                    let got = band.get(x, y, z);
                    diff.check(got == want, || format!("{at} 内 {x},{y},{z}：整列 {}，段 {}", want.name(), got.name()));
                } else {
                    // 段以下一律当默认方块，所以整列那边不能有空的（地表规则换成深板岩、基岩的不算）
                    diff.check(!want.is_air() && !want.is_fluid(), || format!("{at} 内 {x},{y},{z}：段以下整列里是 {}", want.name()));
                }
            }
        }
        diff
    });
    Diff::merge(parts).finish("只生成一段");
}
