//! 场景测试：其余的游戏包（openspec 变更 net-packets-2，能力 net-protocol，需求「其余的游戏包」）。
//!
//! 往返、截短、改坏字节对每个例子都做，在 `scenario_protocol_packets.rs` 里，这里不重复。
//! 坏数据都是手工拼的字节，用测试自己的 VarInt 写法；每种坏数据旁边都有一份只差那一处的好数据，
//! 先确认好的解得出来，免得"报错"是因为别处拼错了。

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use net::Bytes;
use protocol::game::GamePacket;
use protocol::game::chunk::ClientboundLightUpdatePacketData;
use protocol::game::commands::*;
use protocol::game::misc::*;
use protocol::game::scoreboard::*;
use protocol::{Component, ConnectionProtocol, PacketChannel, PacketFlow, ProtocolInfo, Protocols, Received, Uuid};
use world::id::Identifier;

// ---------- 准备 ----------

fn table(flow: PacketFlow) -> Arc<ProtocolInfo> {
    let protocols = Protocols::game(Arc::default()).expect("游戏阶段的包表应当建得起来");
    protocols.get(ConnectionProtocol::Play, flow).bind(None)
}

fn clientbound() -> Arc<ProtocolInfo> {
    table(PacketFlow::Clientbound)
}

fn serverbound() -> Arc<ProtocolInfo> {
    table(PacketFlow::Serverbound)
}

fn id(s: &str) -> Identifier {
    Identifier::parse(s).expect("写死的名字")
}

/// 测试自己的 VarInt 写法，照 `VarInt.write`。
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

/// VarInt 长度加内容。
fn data(bytes: &[u8]) -> Vec<u8> {
    [vi(bytes.len() as i32), bytes.to_vec()].concat()
}

/// 包号，写成 VarInt。
fn head(info: &ProtocolInfo, name: &str) -> Vec<u8> {
    let full = format!("minecraft:{name}");
    let (n, ..) = info.list_packets().find(|(_, t, _)| t.id == full).unwrap_or_else(|| panic!("包表里没有 {full}"));
    vi(n as i32)
}

/// 编码再解码，要和原来一样。
fn round_trip<T: Send + Sync + PartialEq + std::fmt::Debug + 'static>(info: &ProtocolInfo, packet: T) {
    let bytes = info.encode(&packet).unwrap_or_else(|e| panic!("编不出来：{packet:?}：{e}"));
    let got = info.decode(&bytes).unwrap_or_else(|e| panic!("解不回来：{packet:?}：{e}"));
    assert_eq!(got.get::<T>(), Some(&packet));
}

// ---------- 场景「这些包都在」 ----------

/// 规格里列的下行包。
const CLIENTBOUND: &[&str] = &[
    "animate",
    "award_stats",
    "block_destruction",
    "boss_event",
    "change_difficulty",
    "chunks_biomes",
    "command_suggestions",
    "commands",
    "cooldown",
    "custom_chat_completions",
    "debug_sample",
    "disguised_chat",
    "initialize_border",
    "light_update",
    "mount_screen_open",
    "move_vehicle",
    "place_ghost_recipe",
    "game_rule_values",
    "player_chat",
    "player_combat_end",
    "player_combat_enter",
    "player_look_at",
    "player_rotation",
    "recipe_book_add",
    "recipe_book_remove",
    "recipe_book_settings",
    "select_advancements_tab",
    "server_data",
    "set_border_center",
    "set_border_lerp_size",
    "set_border_size",
    "set_border_warning_delay",
    "set_border_warning_distance",
    "set_camera",
    "set_display_objective",
    "set_experience",
    "set_objective",
    "set_player_team",
    "set_score",
    "reset_score",
    "sound_entity",
    "stop_sound",
    "swing_animation",
    "tab_list",
    "ticking_state",
    "ticking_step",
    "update_advancements",
    "update_attributes",
    "update_recipes",
    "update_tags",
    "projectile_power",
    "waypoint",
    "transfer",
    "show_dialog",
    "clear_dialog",
    "post_effects",
];

/// 规格里列的上行包。
const SERVERBOUND: &[&str] = &[
    "change_difficulty",
    "change_game_mode",
    "command_suggestion",
    "container_slot_state_changed",
    "lock_difficulty",
    "recipe_book_change_settings",
    "recipe_book_seen_recipe",
    "seen_advancements",
    "set_game_rule",
    "spectator_action",
    "teleport_to_entity",
    "custom_click_action",
];

/// 能力 net-protocol / 需求「其余的游戏包」 / 场景「这些包都在」
#[test]
fn the_rest_of_the_packets_are_registered() {
    // 清单的个数照规格数的，防止抄漏。
    assert_eq!((CLIENTBOUND.len(), SERVERBOUND.len()), (56, 12));

    let mut missing = Vec::new();
    for (info, names) in [(clientbound(), CLIENTBOUND), (serverbound(), SERVERBOUND)] {
        let have: HashSet<&str> = info.list_packets().map(|(_, t, _)| t.id).collect();
        for name in names {
            let full = format!("minecraft:{name}");
            if !have.contains(full.as_str()) {
                missing.push(format!("{}/{full}", info.flow().id()));
            }
        }
    }
    assert!(missing.is_empty(), "包表里缺 {} 个：\n{}", missing.len(), missing.join("\n"));
}

// ---------- 场景「编号越界」 ----------

/// `packet` 用的是最大的操作编号 `max`，编号写在包号后面第 `offset` 个字节。
/// 先确认位置找对了，再把编号加一：后面跟什么都该报错。
fn operation_past_the_end<T: GamePacket + PartialEq + std::fmt::Debug>(packet: T, offset: usize, max: u8) {
    let info = clientbound();
    let name = T::ID.strip_prefix("minecraft:").unwrap();
    let bytes = info.encode(&packet).expect("最大的编号应当编得出来");
    let at = head(&info, name).len() + offset;
    assert_eq!(bytes[at], max, "{name}：第 {at} 个字节不是操作编号：{bytes:02x?}");
    assert_eq!(info.decode(&bytes).expect("最大的编号应当解得出来").get::<T>(), Some(&packet));

    let mut bad = bytes.clone();
    bad[at] = max + 1;
    assert!(info.decode(&bad).is_err(), "{name}：编号 {} 应当报错", max + 1);
    // 不是因为后面的字段对不上才报错：什么都不跟、跟多少个 0 都不行。
    bad.truncate(at + 1);
    for n in 0..64 {
        assert!(info.decode(&bad).is_err(), "{name}：编号 {}、后面 {n} 个 0，应当报错", max + 1);
        bad.push(0);
    }
}

/// 能力 net-protocol / 需求「其余的游戏包」 / 场景「编号越界」
#[test]
fn operation_out_of_range_fails() {
    // 编号照原版：boss 条 0 到 5，记分项 0 到 2，队伍 0 到 4，路径点 0 到 2。
    operation_past_the_end(
        ClientboundBossEvent { id: Uuid(7), operation: BossEventOperation::UpdateProperties(BossBar::FOG) },
        16,
        5,
    );
    let parameters = ObjectiveParameters {
        display_name: Component::literal("a"),
        render_type: ObjectiveRenderType::Integer,
        number_format: None,
    };
    operation_past_the_end(
        ClientboundSetObjective { objective_name: "kills".into(), method: ObjectiveMethod::Change(parameters) },
        1 + "kills".len(),
        2,
    );
    operation_past_the_end(
        ClientboundSetPlayerTeam { name: "red".into(), method: TeamMethod::Leave(vec!["Bob".into()]) },
        1 + "red".len(),
        4,
    );
    operation_past_the_end(
        ClientboundTrackedWaypoint {
            operation: WaypointOperation::Update,
            id: protocol::codec::byte_buf_codecs::Either::Left(Uuid(7)),
            icon: WaypointIcon { style: id("minecraft:default"), color: None },
            target: WaypointTarget::Empty,
            slot: None,
        },
        0,
        2,
    );
}

// ---------- 命令树 ----------

const EXECUTABLE: u8 = 4;
const REDIRECT: u8 = 8;
const SUGGESTIONS: u8 = 16;

/// 手工拼一个节点：标志、子节点、重定向，后面是这种节点自己的内容。种类照原版：0 根、1 字面量、2 参数。
fn node(flags: u8, children: &[i32], redirect: Option<i32>, stub: &[u8]) -> Vec<u8> {
    let mut out = vec![flags | if redirect.is_some() { REDIRECT } else { 0 }];
    out.extend(vi(children.len() as i32));
    children.iter().for_each(|c| out.extend(vi(*c)));
    redirect.iter().for_each(|r| out.extend(vi(*r)));
    out.extend(stub);
    out
}

fn root(children: &[i32]) -> Vec<u8> {
    node(0, children, None, &[])
}

fn literal(name: &str, children: &[i32], redirect: Option<i32>) -> Vec<u8> {
    node(1, children, redirect, &data(name.as_bytes()))
}

fn decode_tree(nodes: &[Vec<u8>], root_index: i32) -> Result<Received, protocol::CodecError> {
    let info = clientbound();
    let bytes = [head(&info, "commands"), vi(nodes.len() as i32), nodes.concat(), vi(root_index)].concat();
    info.decode(&bytes)
}

/// 规格里的那棵树：根下有 `tp`（重定向到 `teleport`）和 `teleport`，`teleport` 下有一个能执行、带补全来源的参数。
fn teleport_tree() -> ClientboundCommands {
    let node = |stub, redirect, children: &[u32]| CommandNode {
        stub,
        executable: false,
        restricted: false,
        redirect,
        children: children.to_vec(),
    };
    let target = CommandNodeStub::Argument {
        id: "targets".into(),
        argument_type: id("minecraft:entity"),
        properties: Bytes::from_static(&[2]),
        suggestion_id: Some(id("minecraft:ask_server")),
    };
    ClientboundCommands {
        entries: vec![
            node(CommandNodeStub::Root, None, &[1, 2]),
            node(CommandNodeStub::Literal { id: "tp".into() }, Some(2), &[]),
            node(CommandNodeStub::Literal { id: "teleport".into() }, None, &[3]),
            CommandNode { executable: true, ..node(target, None, &[]) },
        ],
        root_index: 0,
    }
}

/// 同一棵树手工拼的字节，三处下标可以换。
fn teleport_bytes(child: i32, redirect: i32) -> [Vec<u8>; 4] {
    let argument = [data(b"targets"), data(b"minecraft:entity"), data(&[2]), data(b"minecraft:ask_server")].concat();
    [
        root(&[1, 2]),
        literal("tp", &[], Some(redirect)),
        literal("teleport", &[child], None),
        node(2 | EXECUTABLE | SUGGESTIONS, &[], None, &argument),
    ]
}

/// 能力 net-protocol / 需求「其余的游戏包」 / 场景「命令树往返」
#[test]
fn command_tree_round_trips() {
    round_trip(&clientbound(), teleport_tree());

    // 手工拼的字节解出来也是这棵树：标志位和字段次序照原版，后面几条坏数据才算数。
    let got = decode_tree(&teleport_bytes(3, 2), 0).expect("手工拼的树应当解得出来");
    assert_eq!(got.get(), Some(&teleport_tree()));
}

/// 能力 net-protocol / 需求「其余的游戏包」 / 场景「命令树的下标越界」
#[test]
fn command_tree_index_out_of_range_fails() {
    assert!(decode_tree(&teleport_bytes(3, 2), 0).is_ok(), "下标都对的应当解得出来");
    // 一共 4 个节点，下标最大是 3。
    for bad in [4, 5, i32::MAX, -1] {
        assert!(decode_tree(&teleport_bytes(3, 2), bad).is_err(), "根是第 {bad} 个应当报错");
        assert!(decode_tree(&teleport_bytes(bad, 2), 0).is_err(), "子节点是第 {bad} 个应当报错");
        assert!(decode_tree(&teleport_bytes(3, bad), 0).is_err(), "重定向到第 {bad} 个应当报错");
    }
    assert!(decode_tree(&[], 0).is_err(), "一个节点都没有，根的下标 0 也越界");
}

/// 能力 net-protocol / 需求「其余的游戏包」 / 场景「命令树成环」
#[test]
fn command_tree_cycles_fail() {
    let children = |last: &[i32]| [root(&[1]), literal("a", &[2], None), literal("b", last, None)];
    assert!(decode_tree(&children(&[]), 0).is_ok(), "没有环的应当解得出来");
    assert!(decode_tree(&children(&[1]), 0).is_err(), "两个节点互为子节点应当报错");
    assert!(decode_tree(&children(&[2]), 0).is_err(), "自己是自己的子节点应当报错");

    let redirects = |last| [root(&[1, 2]), literal("a", &[], Some(2)), literal("b", &[], last)];
    assert!(decode_tree(&redirects(None), 0).is_ok(), "没有环的应当解得出来");
    assert!(decode_tree(&redirects(Some(1)), 0).is_err(), "两个节点互相重定向应当报错");
    assert!(decode_tree(&redirects(Some(2)), 0).is_err(), "重定向到自己应当报错");
}

/// 能力 net-protocol / 需求「其余的游戏包」 / 场景「命令树重定向回祖先」
#[test]
fn command_tree_redirect_to_ancestor_is_fine() {
    let run = [root(&[1]), literal("execute", &[2], None), literal("run", &[], Some(0))];
    assert!(decode_tree(&run, 0).is_ok(), "重定向回祖先应当解得出来");
}

/// 能力 net-protocol / 需求「其余的游戏包」 / 场景「命令树的根不是根节点」
///
/// 原版的 `getRoot` 强转成根节点，不是根就崩。顺带查没有意思的种类和标志位。
#[test]
fn command_tree_bad_kinds_fail() {
    assert!(decode_tree(&[root(&[1]), literal("a", &[], None)], 0).is_ok());
    assert!(decode_tree(&[root(&[1]), literal("a", &[], None)], 1).is_err(), "根是字面量应当报错");
    for (flags, what) in [(3, "种类 3"), (64, "没有定义的位"), (128, "没有定义的位"), (SUGGESTIONS, "根带补全来源")]
    {
        assert!(decode_tree(&[node(flags, &[], None, &[])], 0).is_err(), "{what}（{flags:#x}）应当报错");
    }
}

/// 能力 net-protocol / 需求「其余的游戏包」 / 场景「大命令树查得快」
#[test]
fn big_command_tree_is_checked_quickly() {
    // 原版的查法在父亲排在孩子前面时最慢：一遍只排得掉最后一个。
    let chain = |n: i32| -> Vec<Vec<u8>> {
        (0..n)
            .map(|i| {
                let next = [i + 1];
                let children = if i + 1 < n { &next[..] } else { &[] };
                if i == 0 { root(children) } else { literal("a", children, None) }
            })
            .collect()
    };
    let nodes = chain(65536);
    let start = Instant::now();
    let got = decode_tree(&nodes, 0);
    let took = start.elapsed();
    let got = got.expect("65536 层的树应当解得出来");
    assert_eq!(got.get::<ClientboundCommands>().map(|t| t.entries.len()), Some(65536));
    assert!(took < Duration::from_secs(1), "用了 {took:?}");

    assert!(decode_tree(&chain(65537), 0).is_err(), "多一个节点就超过上限");
}

/// design.md D3 的上限：子节点一共最多 1048576 个。同一个孩子写很多遍，原版也收。
#[test]
fn command_tree_edge_limit() {
    // 16 个节点各有 65536 个孩子，正好到上限；孩子都是最后一个节点。
    let tree = |extra: &[i32]| -> Vec<Vec<u8>> {
        let children = vec![17; 65536];
        let mut nodes = vec![root(&children)];
        nodes.extend((1..16).map(|_| literal("a", &children, None)));
        nodes.push(literal("b", extra, None));
        nodes.push(literal("c", &[], None));
        nodes
    };
    assert!(decode_tree(&tree(&[]), 0).is_ok(), "正好 1048576 个应当解得出来");
    assert!(decode_tree(&tree(&[17]), 0).is_err(), "多一个应当报错");
}

// ---------- 场景「命令补全的长度」和别的上限 ----------

/// 能力 net-protocol / 需求「其余的游戏包」 / 场景「命令补全的长度」
#[test]
fn command_suggestion_length_limit() {
    let info = serverbound();
    // 按字符算，不按字节算。
    for c in ["a", "好"] {
        round_trip(&info, ServerboundCommandSuggestion { id: 1, command: c.repeat(32500) });
        let long = ServerboundCommandSuggestion { id: 1, command: c.repeat(32501) };
        assert!(info.encode(&long).is_err(), "32501 个“{c}”应当编不出来");
    }
    // 收的那一侧也不收长的。
    let bytes = |n| [head(&info, "command_suggestion"), vi(1), data(&vec![b'a'; n])].concat();
    assert!(info.decode(&bytes(32500)).is_ok());
    assert!(info.decode(&bytes(32501)).is_err());
}

/// 原版写明了上限的几个包，刚好到上限的收，多一个的不收。
#[test]
fn vanilla_limits() {
    let (down, up) = (clientbound(), serverbound());

    // `ByteBufCodecs.lengthPrefixed(65536)`
    let click = |n| ServerboundCustomClickAction { id: id("rmc_test:click"), payload: Some(Bytes::from(vec![1; n])) };
    round_trip(&up, click(65536));
    assert!(up.encode(&click(65537)).is_err());

    // `ByteBufCodecs.list(128)`
    let attributes = |n| ClientboundUpdateAttributes {
        entity_id: 1,
        attributes: vec![AttributeSnapshot { attribute: 0, base: 1.0, modifiers: vec![] }; n],
    };
    round_trip(&down, attributes(128));
    assert!(down.encode(&attributes(129)).is_err());

    // `SignedMessageBody.Packed` 的 `stringUtf8(256)`
    let chat = |n| ClientboundPlayerChat {
        global_index: 0,
        sender: Uuid(1),
        index: 0,
        body: MessageBody { content: "好".repeat(n), time_stamp: 0 },
        unsigned_content: None,
        chat_type: ChatTypeBound { chat_type: 0, name: Component::literal("a"), target_name: None },
    };
    round_trip(&down, chat(256));
    assert!(down.encode(&chat(257)).is_err());

    // `ClientboundChunksBiomesPacket.TWO_MEGABYTES`
    let biomes = |n| ClientboundChunksBiomes {
        chunk_biome_data: vec![ChunkBiomeData { pos: [0, 0], buffer: Bytes::from(vec![1; n]) }],
    };
    round_trip(&down, biomes(2 << 20));
    assert!(down.encode(&biomes((2 << 20) + 1)).is_err());
}

// ---------- 场景「大包给出大小」 ----------

// `ProtocolInfo::size_hint` 是 `pub(crate)`，测试够不着，这里问 `GamePacket::size_hint`，包表登记时用的就是它。
/// 能力 net-protocol / 需求「其余的游戏包」 / 场景「大包给出大小」
#[test]
fn big_packets_give_their_size() {
    const SIZE: usize = 100 * 1024;
    let info = clientbound();

    let biomes = ClientboundChunksBiomes {
        chunk_biome_data: vec![ChunkBiomeData { pos: [3, -4], buffer: Bytes::from(vec![0x5a; SIZE]) }],
    };
    // 光照一层 2048 字节，50 层正好 100 KiB，天空和方块各一半。
    let layers = vec![Bytes::from(vec![0xff; 2048]); 25];
    let light = ClientboundLightUpdate {
        x: 3,
        z: -4,
        light_data: ClientboundLightUpdatePacketData {
            sky_y_mask: vec![(1 << 25) - 1],
            block_y_mask: vec![(1 << 25) - 1],
            sky_updates: layers.clone(),
            block_updates: layers,
            ..Default::default()
        },
    };

    // 先确认造出来的包确实有这么大。
    assert!(info.encode(&biomes).expect("群系包应当能编码").len() >= SIZE);
    assert!(info.encode(&light).expect("光照包应当能编码").len() >= SIZE);
    assert!(biomes.size_hint() >= SIZE, "chunks_biomes 给出的大小只有 {}", biomes.size_hint());
    assert!(light.size_hint() >= SIZE, "light_update 给出的大小只有 {}", light.size_hint());
}

// ---------- 通道 ----------

fn check_channel(info: &ProtocolInfo, names: &[&str], channel: PacketChannel) {
    for name in names {
        let full = format!("minecraft:{name}");
        let (.., spec) =
            info.list_packets().find(|(_, t, _)| t.id == full).unwrap_or_else(|| panic!("包表里没有 {full}"));
        assert_eq!(spec.channel, channel, "{full} 的通道不对");
    }
}

/// 能力 net-protocol / 需求「其余的游戏包」 / 场景「和实体有先后的走实体通道」
#[test]
fn packets_about_entities_use_the_entity_channel() {
    check_channel(
        &clientbound(),
        &["animate", "swing_animation", "update_attributes", "projectile_power", "set_camera", "sound_entity"],
        PacketChannel::Entity,
    );
}

/// 其余的通道照 design.md D4。
#[test]
fn other_packets_use_the_designed_channels() {
    let info = clientbound();
    check_channel(
        &info,
        &[
            "set_experience",
            "cooldown",
            "player_look_at",
            "player_rotation",
            "move_vehicle",
            "mount_screen_open",
            "place_ghost_recipe",
        ],
        PacketChannel::PlayerAction,
    );
    check_channel(&info, &["light_update", "chunks_biomes"], PacketChannel::Chunk);
    // 裂纹和方块改动一条，挖完以后才不会又画出裂纹。
    check_channel(&info, &["block_destruction", "block_update"], PacketChannel::World);
    check_channel(
        &info,
        &["command_suggestions", "custom_chat_completions", "disguised_chat", "player_chat"],
        PacketChannel::Chat,
    );
    // 命令树大，不能挡住聊天。
    check_channel(&info, &["commands", "change_difficulty", "ticking_state", "show_dialog"], PacketChannel::World);
    check_channel(&info, &["transfer"], PacketChannel::Control);
    check_channel(&serverbound(), &["command_suggestion"], PacketChannel::Chat);
}
