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
