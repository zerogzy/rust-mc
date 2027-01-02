//! 多世界命令场景经过服务端收发包的部分。

use crate::level_set::{CAVE, OVERWORLD, With, add_flat_cave};
use crate::level_storage::Root;
use protocol::game::commands::{ClientboundCommandSuggestions, ServerboundCommandSuggestion};
use protocol::{ClientEvent, GameProfile, Received};
use server::{EmbeddedHooks, Server};
use sim::commands::Me;
use world::Identifier;

// 能力 level-commands / 命令在哪个世界执行 / 维度补全
#[test]
fn suggestions_list_open_dimensions() {
    let root = Root::new("level-commands-suggestions");
    add_flat_cave(&root);
    let mut rig = With::default().open(&root);
    assert_eq!(rig.g.lv.dimension.as_str(), OVERWORLD);
    assert_eq!(rig.g.other_levels(), [Identifier::parse(CAVE).unwrap()]);
    rig.g.allow_commands = true;

    let player = GameProfile::offline("Alice");
    rig.g.set_me(Me::new(&player.name, player.id.0));
    for (prefix, expected) in [("over", OVERWORLD), ("CAV", CAVE), ("test", CAVE), ("rmc_test:ca", CAVE)] {
        assert_eq!(rig.g.completions(&format!("execute in {prefix}")), [expected]);
    }
    let (mut server, mut client) = Server::embedded(player).expect("前提：玩家已连入服务端");
    for (id, command) in [(1, "/execute in "), (2, "/clone from ")] {
        client.send(ServerboundCommandSuggestion { id, command: command.into() }).unwrap();
        rig.in_level(OVERWORLD, |g, w| {
            server.receive(g, &mut EmbeddedHooks);
            server.requests(g, w);
        });
        let mut packets = Vec::new();
        client.tick(&mut ());
        client.process(&mut packets, |packets: &mut Vec<Received>, event| match event {
            ClientEvent::Packet(packet) => packets.push(packet),
            ClientEvent::Bundle(bundle) => packets.extend(bundle),
            ClientEvent::Disconnected { reason, .. } => panic!("玩家断开连接：{reason}"),
            _ => {}
        });
        let answers: Vec<_> = packets.iter().filter_map(|p| p.get::<ClientboundCommandSuggestions>()).collect();
        let [answer] = answers.as_slice() else { panic!("{command:?} 应收到一个补全回答：{answers:?}") };
        assert_eq!((answer.id, answer.start, answer.length), (id, command.len() as i32, 0));
        let mut dimensions: Vec<_> = answer.suggestions.iter().map(|entry| entry.text.as_str()).collect();
        dimensions.sort_unstable();
        assert_eq!(dimensions, [OVERWORLD, CAVE], "{command:?} 应只补全打开的维度");
    }
}

// 能力 level-commands / 各世界的管理命令 / 强制加载和边界分开保存
#[test]
fn force_loads_and_border_persist_per_dimension() {
    use crate::level_storage::Rig;
    use sim::hooks::command::{Feedback, PermissionLevel, Text};

    let root = Root::new("level-commands-management");
    add_flat_cave(&root);
    let worlds = With::default();
    let mut rig = worlds.open(&root);
    let execute = |rig: &mut Rig, line: &str| {
        let out = rig.in_level(OVERWORLD, |g, w| g.execute(line, PermissionLevel::Owners, w));
        assert!(out.error.is_none(), "{line}：{out:?}");
        out
    };
    let border = |rig: &mut Rig, dimension| {
        rig.in_level(dimension, |g, _| (g.lv.border.size(), g.lv.border.center()))
    };
    let main_border = border(&mut rig, OVERWORLD);
    let cave_border = border(&mut rig, CAVE);
    assert_ne!(cave_border.0, 80.0, "前提：洞穴边界直径尚未设置");
    assert_ne!(cave_border.1, (2.0, 3.0), "前提：洞穴边界中心尚未设置");

    assert_eq!(execute(&mut rig, "forceload add 16 0").results, [(true, 1)]);
    assert_eq!(execute(&mut rig, "execute in rmc_test:cave run forceload add 0 32").results, [(true, 1)]);
    assert_eq!(
        execute(&mut rig, "execute in rmc_test:cave run worldborder set 80").results,
        [(true, (80.0 - cave_border.0) as i32)],
    );
    // 小数写法取准确坐标，避免整数坐标自动加半格。
    assert_eq!(execute(&mut rig, "execute in rmc_test:cave run worldborder center 2.0 3.0").results, [(true, 0)]);
    rig.close();

    let mut rig = worlds.open(&root);
    // 列表既要只含自己的区块，也要在成功反馈里写出自己的维度名。
    for (line, dimension, chunk) in [
        ("forceload query", OVERWORLD, "[1, 0]"),
        ("execute in rmc_test:cave run forceload query", CAVE, "[0, 2]"),
    ] {
        let out = execute(&mut rig, line);
        assert_eq!(out.results, [(true, 1)], "{dimension}");
        assert_eq!(
            out.feedback,
            [Feedback::Success(Text::translatable("commands.forceload.list.single", &[dimension, chunk]))],
        );
    }
    assert_eq!(border(&mut rig, OVERWORLD), main_border);
    assert_eq!(border(&mut rig, CAVE), (80.0, (2.0, 3.0)));
    assert_eq!(execute(&mut rig, "worldborder get").results, [(true, main_border.0.round() as i32)]);
    assert_eq!(execute(&mut rig, "execute in rmc_test:cave run worldborder get").results, [(true, 80)]);

    assert_eq!(execute(&mut rig, "execute in rmc_test:cave run forceload remove all").results, [(true, 0)]);
    rig.in_level(OVERWORLD, |g, _| assert_eq!(g.lv.forceloads.iter().copied().collect::<Vec<_>>(), [(1, 0)]));
    rig.in_level(CAVE, |g, _| assert!(g.lv.forceloads.is_empty()));
    rig.close();
}
