//! 场景测试：游戏阶段的包表、包的编码、包走哪条通道（openspec 变更 net-packets，能力 net-protocol）。
//!
//! 往返和坏数据的检查都对 `protocol::game::samples()` 的每个例子做，加包的人只要补一个例子。
//! 手工拼的字节用测试自己的 VarInt 写法，不拿被测代码算。

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::{BTreeSet, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use net::Bytes;
use protocol::buf::{ByteReader, FriendlyByteBuf};
use protocol::codec::StreamCodec;
use protocol::game::login::{ClientCommandAction, ClientboundLogin, ServerboundClientCommand};
use protocol::game::testing::Sample;
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{ConnectionProtocol, PacketChannel, PacketFlow, PacketSpec, ProtocolInfo, Protocols};
use world::id::Identifier;

// ---------- 准备 ----------

thread_local! {
    static LARGEST: Cell<usize> = const { Cell::new(0) };
}

/// 记下每个线程单次分配的最大字节数，用来查"照着对端给的数量分配内存"。
/// 分配器对整个测试程序生效；按线程记，别的测试同时在跑也不会混进来，只有「数量不照着分配」那条读它。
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

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = LARGEST.try_with(|m| m.set(m.get().max(new_size)));
        unsafe { System.realloc(p, layout, new_size) }
    }
}

#[global_allocator]
static WATCH: Watch = Watch;

/// 执行 `f`，返回结果和期间本线程最大的一次分配。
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

/// 测试自己的 VarInt 读法：返回值和用掉的字节数。
fn read_vi(data: &[u8]) -> (i32, usize) {
    let mut v = 0u32;
    for (i, b) in data.iter().enumerate().take(5) {
        v |= ((b & 0x7f) as u32) << (i * 7);
        if b & 0x80 == 0 {
            return (v as i32, i + 1);
        }
    }
    panic!("开头不是 VarInt：{data:02x?}");
}

const FLOWS: [PacketFlow; 2] = [PacketFlow::Clientbound, PacketFlow::Serverbound];

fn game() -> Protocols {
    Protocols::game(Arc::default()).expect("游戏阶段的包表应当建得起来")
}

/// 游戏阶段某个方向的包表。
fn table(protocols: &Protocols, flow: PacketFlow) -> Arc<ProtocolInfo> {
    protocols.get(ConnectionProtocol::Play, flow).bind(None)
}

/// 两个方向的包表，按 [`pick`] 取。
fn tables() -> [Arc<ProtocolInfo>; 2] {
    let protocols = game();
    FLOWS.map(|flow| table(&protocols, flow))
}

fn pick(tables: &[Arc<ProtocolInfo>; 2], flow: PacketFlow) -> &ProtocolInfo {
    match flow {
        PacketFlow::Clientbound => &tables[0],
        PacketFlow::Serverbound => &tables[1],
    }
}

/// 全部例子。一个都没有时测试等于没跑，所以先断言。
fn samples() -> Vec<Sample> {
    let all = protocol::game::samples();
    assert!(!all.is_empty(), "game::samples() 一个例子也没有");
    all
}

fn encode(tables: &[Arc<ProtocolInfo>; 2], sample: &Sample) -> Vec<u8> {
    pick(tables, sample.flow)
        .encode(&*sample.packet)
        .unwrap_or_else(|e| panic!("例子编码失败：{}（{:?}）：{e}", sample.debug, sample.flow))
}

/// 包表里某个名字（带 `minecraft:`）的登记：包号和怎么发。
fn find(info: &ProtocolInfo, name: &str) -> Option<(usize, PacketSpec)> {
    info.list_packets().find(|(_, t, _)| t.id == name).map(|(n, _, s)| (n, s))
}

/// 查一组包的登记：缺的、不合要求的都收进 `problems`，一次报全。
fn check_specs(
    problems: &mut Vec<String>,
    info: &ProtocolInfo,
    names: &[&str],
    want: &str,
    ok: impl Fn(&PacketSpec) -> bool,
) {
    for name in names {
        let full = format!("minecraft:{name}");
        match find(info, &full) {
            None => problems.push(format!("{} 包表里没有 {full}", info.flow().id())),
            Some((_, spec)) if !ok(&spec) => {
                problems.push(format!("{}/{full} 应当{want}，登记的是 {spec:?}", info.flow().id()))
            }
            Some(_) => {}
        }
    }
}

fn report(problems: Vec<String>) {
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

// ---------- 需求「游戏阶段的包表」 ----------

/// 能力 net-protocol / 需求「游戏阶段的包表」 / 场景「两次建出的表一样」
#[test]
fn two_builds_list_the_same() {
    let (a, b) = (game(), game());
    for flow in FLOWS {
        let list = |p: &Protocols| -> Vec<(usize, &'static str, PacketChannel, bool, PacketSpec)> {
            table(p, flow).list_packets().map(|(n, t, s)| (n, t.id, s.channel, s.fence, s)).collect()
        };
        let (first, second) = (list(&a), list(&b));
        assert!(!first.is_empty(), "{flow:?}：包表是空的");
        assert_eq!(first, second, "{flow:?}：两次建出的包表不一样");

        let mut seen = HashSet::new();
        for (i, (n, name, ..)) in first.iter().enumerate() {
            assert_eq!(*n, i, "{flow:?}：{name} 的包号不是按次序排的");
            assert!(seen.insert(*name), "{flow:?}：{name} 出现了两次");
        }
    }
}

/// 规格里列的下行包（第一步必须有的）。
const REQUIRED_CLIENTBOUND: &[&str] = &[
    "add_entity",
    "block_entity_data",
    "block_event",
    "block_update",
    "clear_titles",
    "container_close",
    "container_set_content",
    "container_set_data",
    "container_set_slot",
    "damage_event",
    "entity_event",
    "entity_position_sync",
    "explode",
    "forget_level_chunk",
    "game_event",
    "hurt_animation",
    "level_chunk_with_light",
    "level_event",
    "level_particles",
    "login",
    "map_item_data",
    "move_entity_pos",
    "move_entity_pos_rot",
    "move_entity_rot",
    "open_screen",
    "open_sign_editor",
    "player_abilities",
    "player_combat_kill",
    "player_position",
    "remove_entities",
    "remove_mob_effect",
    "respawn",
    "rotate_head",
    "section_blocks_update",
    "set_action_bar_text",
    "set_chunk_cache_center",
    "set_chunk_cache_radius",
    "set_cursor_item",
    "set_entity_data",
    "set_entity_link",
    "set_entity_motion",
    "set_equipment",
    "set_health",
    "set_held_slot",
    "set_passengers",
    "set_player_inventory",
    "set_subtitle_text",
    "set_time",
    "set_title_text",
    "set_titles_animation",
    "sound",
    "system_chat",
    "take_item_entity",
    "teleport_entity",
    "update_mob_effect",
    "custom_payload",
    "disconnect",
];

/// 规格里列的上行包。
const REQUIRED_SERVERBOUND: &[&str] = &[
    "accept_teleportation",
    "attack",
    "chat_command",
    "chat",
    "client_command",
    "container_button_click",
    "container_click",
    "container_close",
    "interact",
    "move_player_pos",
    "move_player_pos_rot",
    "move_player_rot",
    "move_player_status_only",
    "move_vehicle",
    "pick_item_from_block",
    "pick_item_from_entity",
    "place_recipe",
    "player_abilities",
    "player_action",
    "player_command",
    "player_input",
    "rename_item",
    "set_carried_item",
    "set_creative_mode_slot",
    "sign_update",
    "use_item_on",
    "use_item",
    "client_information",
    "custom_payload",
];

/// 能力 net-protocol / 需求「游戏阶段的包表」 / 场景「第一步必须的包都在」
#[test]
fn required_packets_registered() {
    // 清单的个数照规格数的，防止抄漏。
    assert_eq!(REQUIRED_CLIENTBOUND.len(), 57);
    assert_eq!(REQUIRED_SERVERBOUND.len(), 29);

    let tables = tables();
    let mut missing = Vec::new();
    for (flow, required) in [(PacketFlow::Clientbound, REQUIRED_CLIENTBOUND), (PacketFlow::Serverbound, REQUIRED_SERVERBOUND)] {
        let info = pick(&tables, flow);
        let have: HashSet<&str> = info.list_packets().map(|(_, t, _)| t.id).collect();
        for name in required {
            let full = format!("minecraft:{name}");
            if !have.contains(full.as_str()) {
                missing.push(format!("{}/{full}", flow.id()));
            }
        }
    }
    assert!(missing.is_empty(), "包表里缺 {} 个必须的包：\n{}", missing.len(), missing.join("\n"));
}

/// 框架自己的包（`packets.rs` 里登记的），不要求 `game::samples` 给例子。照规格里列的。
const FRAMEWORK_PACKETS: &[&str] = &[
    "minecraft:bundle",
    "minecraft:custom_payload",
    "minecraft:keep_alive",
    "minecraft:disconnect",
    "minecraft:ping",
    "minecraft:pong",
    "minecraft:start_configuration",
    "minecraft:configuration_acknowledged",
    "minecraft:client_information",
    "neoforge:config_file",
];

/// 能力 net-protocol / 需求「游戏阶段的包表」 / 场景「登记了的包都有例子」
#[test]
fn every_registered_packet_has_a_sample() {
    let tables = tables();
    // 例子的包号＝编码后的第一个 VarInt（`ProtocolInfo::encode` 写的是 `VarInt(包号) + 内容`）。
    let mut covered = [BTreeSet::new(), BTreeSet::new()];
    for sample in samples() {
        let bytes = encode(&tables, &sample);
        let (id, _) = read_vi(&bytes);
        covered[(sample.flow == PacketFlow::Serverbound) as usize].insert(id as usize);
    }

    let mut without = Vec::new();
    for (i, flow) in FLOWS.into_iter().enumerate() {
        let info = pick(&tables, flow);
        let mut game_packets = 0;
        for (n, ty, _) in info.list_packets() {
            if FRAMEWORK_PACKETS.contains(&ty.id) {
                continue;
            }
            game_packets += 1;
            if !covered[i].contains(&n) {
                without.push(format!("{ty}（包号 {n}）"));
            }
        }
        assert!(game_packets > 0, "{flow:?}：包表里没有 game 模块的包");
        // 例子的包号都得是这张表里的。
        let count = info.list_packets().count();
        assert!(covered[i].iter().all(|n| *n < count), "{flow:?}：例子的包号超出了包表");
    }
    assert!(without.is_empty(), "这些包没有例子：\n{}", without.join("\n"));
}

// ---------- 需求「游戏包的编码」 ----------

/// 能力 net-protocol / 需求「游戏包的编码」 / 场景「往返」
#[test]
fn samples_round_trip() {
    let tables = tables();
    for sample in samples() {
        let info = pick(&tables, sample.flow);
        let bytes = encode(&tables, &sample);
        let got = info.decode(&bytes).unwrap_or_else(|e| panic!("解不回来：{}：{e}", sample.debug));
        assert_eq!(got.packet_type.flow, sample.flow, "{}", sample.debug);
        assert!(sample.same(&got), "解出来的和例子不一样：{}，解出的是 {got:?}", sample.debug);
        // 解出来的再编码，字节也一样。
        assert_eq!(info.encode(&*got.packet).unwrap(), bytes, "再编码的字节变了：{}", sample.debug);
    }
}

/// 能力 net-protocol / 需求「游戏包的编码」 / 场景「截短」
#[test]
fn truncated_samples_fail() {
    let tables = tables();
    for sample in samples() {
        let info = pick(&tables, sample.flow);
        let bytes = encode(&tables, &sample);
        assert!(info.decode(&bytes).is_ok(), "完整的应当能解：{}", sample.debug);
        for n in 0..bytes.len() {
            assert!(info.decode(&bytes[..n]).is_err(), "截到 {n} 字节（共 {}）应当报错：{}", bytes.len(), sample.debug);
        }
    }
}

/// 能力 net-protocol / 需求「游戏包的编码」 / 场景「多出字节」
#[test]
fn trailing_byte_fails() {
    let tables = tables();
    for sample in samples() {
        let info = pick(&tables, sample.flow);
        let bytes = encode(&tables, &sample);
        for extra in [0, 1, 0xff] {
            let mut longer = bytes.clone();
            longer.push(extra);
            assert!(info.decode(&longer).is_err(), "后面多一个字节 {extra:#04x} 应当报错：{}", sample.debug);
        }
    }
}

/// 能力 net-protocol / 需求「游戏包的编码」 / 场景「改坏字节」
#[test]
fn corrupted_samples_do_not_panic() {
    let tables = tables();
    for sample in samples() {
        let info = pick(&tables, sample.flow);
        let bytes = encode(&tables, &sample);
        for i in 0..bytes.len() {
            for v in [0, 1, 0x7f, 0x80, 0xff] {
                let mut bad = bytes.clone();
                bad[i] = v;
                let decoded = catch_unwind(AssertUnwindSafe(|| info.decode(&bad)));
                let Ok(decoded) = decoded else {
                    panic!("解码 panic：第 {i} 个字节改成 {v:#04x}：{}\n字节：{bad:02x?}", sample.debug)
                };
                // 解得出来的，再编码也不 panic（报错可以）。
                if let Ok(got) = decoded {
                    let again = catch_unwind(AssertUnwindSafe(|| info.encode(&*got.packet).is_ok()));
                    assert!(
                        again.is_ok(),
                        "再编码 panic：第 {i} 个字节改成 {v:#04x}，解出 {got:?}：{}\n字节：{bad:02x?}",
                        sample.debug
                    );
                }
            }
        }
    }
}

/// 能力 net-protocol / 需求「游戏包的编码」 / 场景「枚举越界」
#[test]
fn enum_out_of_range_fails() {
    let tables = tables();
    let info = pick(&tables, PacketFlow::Serverbound);
    let (id, _) = find(info, "minecraft:client_command").expect("上行包表里应当有 minecraft:client_command");
    let packet = |action: i32| [vi(id as i32), vi(action)].concat();

    // 先确认字节拼对了：0、2 是有的动作。
    let first = info.decode(&packet(0)).expect("动作 0 应当能解");
    assert_eq!(first.get(), Some(&ServerboundClientCommand { action: ClientCommandAction::PerformRespawn }));
    let last = info.decode(&packet(2)).expect("动作 2 应当能解");
    assert_eq!(last.get(), Some(&ServerboundClientCommand { action: ClientCommandAction::RequestGameruleValues }));

    for action in [3, -1] {
        let r = info.decode(&packet(action));
        assert!(r.is_err(), "动作的编号是 {action} 应当报错，解出了 {:?}", r.ok().and_then(|p| p.get::<ServerboundClientCommand>().cloned()));
    }
}

fn enc_item(v: &ItemStack) -> Vec<u8> {
    let mut out = FriendlyByteBuf::new();
    ITEM_STACK.encode(&mut out, v).expect("物品堆应当能编码");
    out.into_vec()
}

/// 解一叠物品，字节要正好用完。
fn dec_item(data: &[u8]) -> Result<ItemStack, String> {
    let mut input = ByteReader::new(data);
    let v = ITEM_STACK.decode(&mut input).map_err(|e| e.0)?;
    match input.remaining() {
        0 => Ok(v),
        n => Err(format!("剩下 {n} 字节没读")),
    }
}

/// 能力 net-protocol / 需求「游戏包的编码」 / 场景「空物品只有一种写法」
#[test]
fn empty_item_stack_has_one_form() {
    let component = (Identifier::parse("minecraft:damage").unwrap(), Bytes::from_static(&[1, 2, 3]));

    // 先确认不空的物品堆带着编号和组件往返，下面"变成空的"才有意义。
    let full = ItemStack { item: 42, count: 3, components: vec![component.clone()] };
    assert_eq!(dec_item(&enc_item(&full)), Ok(full.clone()));
    assert_ne!(enc_item(&full), [0]);

    // 数量是 0、编号和组件不为空。
    let zero = ItemStack { count: 0, ..full.clone() };
    let bytes = enc_item(&zero);
    assert_eq!(bytes, [0], "空物品堆只写一个数量 0");
    let got = dec_item(&bytes).expect("空物品堆应当能解");
    assert_eq!(got, ItemStack::EMPTY);
    assert_eq!((got.item, got.count, got.components.len()), (0, 0, 0), "空物品堆：编号 0、没有组件");
    assert_eq!(enc_item(&ItemStack::EMPTY), bytes, "空物品堆只有一种写法");

    // 数量是负数的字节：单独一个数量、后面跟着编号和组件数的，都报错。
    for count in [-1, -64, i32::MIN] {
        let alone = vi(count);
        assert!(dec_item(&alone).is_err(), "数量 {count} 应当报错");
        let with_rest = [vi(count), vi(42), vi(0)].concat();
        assert!(dec_item(&with_rest).is_err(), "数量 {count}、后面带编号的应当报错");
    }
}

/// 能力 net-protocol / 需求「游戏包的编码」 / 场景「数量不照着分配」
#[test]
fn huge_count_does_not_allocate() {
    // 先确认记录分配的办法有效。
    let (_, most) = largest_alloc(|| std::hint::black_box(Vec::<u8>::with_capacity(3 << 20)));
    assert_eq!(most, 3 << 20);

    let tables = tables();
    let info = pick(&tables, PacketFlow::Clientbound);
    let (id, _) = find(info, "minecraft:login").expect("下行包表里应当有 minecraft:login");

    // 包号 + player_id（int）+ hardcore（bool），接下来就是维度表的数量。
    let head = [vi(id as i32), 7i32.to_be_bytes().to_vec(), vec![0]].concat();

    // 先确认 `login` 的字段确实是这样排的：例子编出来的开头和手拼的一样，后面跟的数量是例子里的个数。
    let sample = samples()
        .into_iter()
        .find(|s| s.packet.downcast_ref::<ClientboundLogin>().is_some_and(|l| l.player_id == 7 && !l.hardcore))
        .expect("应当有一个 player_id 是 7、不是极限模式的 login 例子");
    let levels = sample.packet.downcast_ref::<ClientboundLogin>().unwrap().levels.len();
    assert!((1..128).contains(&levels), "例子的维度表个数要能写成一个字节");
    let encoded = encode(&tables, &sample);
    assert_eq!(encoded[..head.len()], head[..], "login 的开头不是 包号 + player_id + hardcore");
    assert_eq!(encoded[head.len()], levels as u8, "hardcore 后面不是维度表的数量");

    // 数量写成 0x7fffffff，后面没有内容；后面只有几个字节的也一样。
    let count = vi(0x7fff_ffff);
    assert_eq!(count, [0xff, 0xff, 0xff, 0xff, 0x07]);
    for tail in [&[][..], &[1; 8]] {
        let data = [&head[..], &count, tail].concat();
        let (failed, most) = largest_alloc(|| info.decode(&data).is_err());
        assert!(failed, "维度表的数量是 0x7fffffff、后面 {} 字节：应当报错", tail.len());
        assert!(most <= 1 << 20, "后面 {} 字节：解码时一次分配了 {most} 字节", tail.len());
    }
}

// ---------- 需求「游戏包的通道」 ----------

/// 能力 net-protocol / 需求「游戏包的通道」 / 场景「换世界的包是栅栏包」
#[test]
fn world_change_packets_are_fences() {
    let tables = tables();
    let mut problems = Vec::new();
    check_specs(&mut problems, pick(&tables, PacketFlow::Clientbound), &["login", "respawn"], "在 Control 通道、是栅栏包", |s| {
        s.channel == PacketChannel::Control && s.fence
    });
    report(problems);
}

/// 能力 net-protocol / 需求「游戏包的通道」 / 场景「移动走不可靠通道」
#[test]
fn movement_is_unreliable() {
    let tables = tables();
    let mut problems = Vec::new();
    let unreliable = |s: &PacketSpec| s.channel == PacketChannel::Unreliable;
    check_specs(
        &mut problems,
        pick(&tables, PacketFlow::Clientbound),
        &["move_entity_pos", "move_entity_pos_rot", "move_entity_rot", "rotate_head", "set_entity_motion"],
        "在 Unreliable 通道",
        unreliable,
    );
    check_specs(
        &mut problems,
        pick(&tables, PacketFlow::Serverbound),
        &["move_player_pos", "move_player_pos_rot", "move_player_rot", "move_player_status_only", "move_vehicle", "player_input"],
        "在 Unreliable 通道",
        unreliable,
    );
    report(problems);
}

/// 能力 net-protocol / 需求「游戏包的通道」 / 场景「纠正位置走可靠通道」
#[test]
fn position_corrections_are_reliable() {
    let tables = tables();
    let mut problems = Vec::new();
    let reliable = |s: &PacketSpec| s.channel != PacketChannel::Unreliable;
    check_specs(
        &mut problems,
        pick(&tables, PacketFlow::Clientbound),
        &["player_position", "teleport_entity", "entity_position_sync"],
        "不在 Unreliable 通道",
        reliable,
    );
    check_specs(&mut problems, pick(&tables, PacketFlow::Serverbound), &["accept_teleportation"], "不在 Unreliable 通道", reliable);
    report(problems);
}

/// 能力 net-protocol / 需求「游戏包的通道」 / 场景「一起用的包在同一条通道」
#[test]
fn packets_used_together_share_a_channel() {
    let tables = tables();
    let info = pick(&tables, PacketFlow::Clientbound);
    let mut problems = Vec::new();
    check_specs(
        &mut problems,
        info,
        &["add_entity", "set_entity_data", "set_equipment", "remove_entities", "set_passengers"],
        "在 Entity 通道",
        |s| s.channel == PacketChannel::Entity,
    );
    check_specs(
        &mut problems,
        info,
        &["open_screen", "container_set_content", "container_set_slot", "container_close"],
        "在 PlayerAction 通道",
        |s| s.channel == PacketChannel::PlayerAction,
    );
    report(problems);
}

// 能力 net-protocol / 需求「游戏包的通道」 / 场景「区块给出大小」
//
// 包表的 `ProtocolInfo::size_hint` 是 `pub(crate)`，测试够不着，这里问的是 `GamePacket::size_hint`
// （包表登记时用的就是它，见 `game::AddGamePacket`）。包表有了公开的问大小的接口，就改成先编码拿包号、再问包表。
/// 能力 net-protocol / 需求「游戏包的通道」 / 场景「区块给出大小」
#[test]
fn chunk_gives_its_size() {
    use protocol::game::GamePacket;
    use protocol::game::chunk::{
        ClientboundLevelChunkPacketData, ClientboundLevelChunkWithLight, ClientboundLightUpdatePacketData,
    };

    const SIZE: usize = 100 * 1024;
    let packet = ClientboundLevelChunkWithLight {
        x: 3,
        z: -4,
        chunk_data: ClientboundLevelChunkPacketData {
            heightmaps: Vec::new(),
            buffer: Bytes::from(vec![0x5a; SIZE]),
            block_entities_data: Vec::new(),
        },
        light_data: ClientboundLightUpdatePacketData::default(),
    };

    // 登记在下行包表里，名字照原版。
    let tables = tables();
    let info = pick(&tables, PacketFlow::Clientbound);
    assert_eq!(ClientboundLevelChunkWithLight::ID, "minecraft:level_chunk_with_light");
    let (id, _) = find(info, ClientboundLevelChunkWithLight::ID).expect("下行包表里应当有 level_chunk_with_light");

    // 先确认造出来的包确实带着 100 KiB：编码后不小于这么多，包号是表里那个。
    let bytes = info.encode(&packet).expect("区块包应当能编码");
    assert_eq!(read_vi(&bytes).0 as usize, id);
    assert!(bytes.len() >= SIZE, "编码后只有 {} 字节", bytes.len());

    let hint = packet.size_hint();
    assert!(hint >= SIZE, "带 {SIZE} 字节数据的区块，给出的大小只有 {hint}");
}
