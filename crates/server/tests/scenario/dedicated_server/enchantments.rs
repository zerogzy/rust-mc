//! 能力 enchantments「同步给客户端」：重读数据包以后发几个包（openspec 变更 vanilla-extra-enchantments）。
//! 客户端收下以后怎样在 client 的 `scenario_net_enchantments.rs`。

use protocol::game::commands::ClientboundEnchantments;
use sim::enchantment::{CURSE, Enchantments};

use super::*;

/// 一种能附在铁剑上的附魔。
fn json(max: i32) -> String {
    format!(
        r#"{{"description":"x","supported_items":"minecraft:iron_sword","weight":1,"max_level":{max},"anvil_cost":1,"slots":["mainhand"],
            "min_cost":{{"base":1,"per_level_above_first":1}},"max_cost":{{"base":10,"per_level_above_first":1}}}}"#
    )
}

/// 进游戏以后收到的附魔的包，按次序，读成注册表。
fn sent(c: &Client) -> Vec<Enchantments> {
    c.packets.iter().filter_map(|p| p.get::<ClientboundEnchantments>()).map(server::sync::enchantment::replaced).collect()
}

fn curses(all: &Enchantments) -> Vec<String> {
    all.tagged(CURSE).map(|e| e.id.clone()).collect()
}

/// 世界再走 5 刻。
fn five_ticks(server: &mut DedicatedServer, clients: &mut [&mut Client]) {
    let from = server.game().ticks;
    wait(server, clients, "又走了 5 刻", |s, _| s.game().ticks >= from + 5);
}

/// 能力 enchantments / 需求「同步给客户端」 / 场景「重新读数据包」：标签变了每人正好一个包，没变时一个也没有；附魔本身不变
#[test]
fn reload_sends_only_when_changed() {
    const ZAP: &str = "data/t/enchantment/zap.json";
    const TAG: &str = "data/minecraft/tags/enchantment/curse.json";
    let dir = TempDir::with("");
    write_pack(
        &dir,
        &[
            ("data/minecraft/enchantment/sharpness.json", json(5).as_str()),
            ("data/minecraft/enchantment/binding_curse.json", json(1).as_str()),
            (TAG, r#"{"values":["minecraft:binding_curse"]}"#),
        ],
    );
    let mut server = dir.start();
    let mut alice = Client::connect(&server, Line::Quic, "Alice");
    let mut bob = Client::connect(&server, Line::Ws, "Bob");
    let mut both = [&mut alice, &mut bob];
    join(&mut server, &mut both);
    five_ticks(&mut server, &mut both);
    assert!(both.iter().all(|c| sent(c).is_empty()), "配置阶段给过了，进来以后不再发");

    write_pack(&dir, &[(ZAP, json(2).as_str()), (TAG, r#"{"values":["minecraft:sharpness"]}"#)]);
    server.execute_console("reload");
    wait(&mut server, &mut both, "两个人都收到了", |_, c| c.iter().all(|c| !sent(c).is_empty()));
    for c in &both {
        let got = sent(c);
        assert_eq!(got.len(), 1, "第一次重读：正好一个包");
        let ids: Vec<_> = got[0].iter().map(|e| (e.id.as_str(), e.max_level)).collect();
        assert_eq!(ids, [("minecraft:binding_curse", 1), ("minecraft:sharpness", 5)], "加的 t:zap 要重开世界才有");
        assert_eq!(curses(&got[0]), ["minecraft:sharpness"]);
    }

    // 只改附魔，标签没变
    write_pack(&dir, &[(ZAP, json(3).as_str()), ("data/minecraft/enchantment/sharpness.json", json(9).as_str())]);
    let before = server.game().cmd.engine.enchantments().clone();
    server.execute_console("reload");
    let after = server.game().cmd.engine.enchantments().clone();
    assert!(!Arc::ptr_eq(&before, &after), "前提：真的重读过");
    assert_eq!(before, after, "前提：内容没变");
    five_ticks(&mut server, &mut both);
    assert!(both.iter().all(|c| sent(c).len() == 1), "第二次重读：不发");

    // 同一条连接上的同一类包按次序到：第二次要是发了，这里会先到，一共就是三个
    write_pack(&dir, &[(TAG, r#"{"values":["minecraft:binding_curse"]}"#)]);
    server.execute_console("reload");
    wait(&mut server, &mut both, "两个人都收到了改过的", |_, c| c.iter().all(|c| sent(c).last().is_some_and(|all| curses(all) == ["minecraft:binding_curse"])));
    for c in &both {
        let tags: Vec<_> = sent(c).iter().map(curses).collect();
        assert_eq!(tags, [["minecraft:sharpness"], ["minecraft:binding_curse"]], "三次重读一共两个包");
        assert_eq!(c.reason, None, "连接不断");
    }

    // 重读以后才进来的：配置阶段给的就是新的，不用进来以后再补一个包
    let mut carol = Client::connect(&server, Line::Quic, "Carol");
    let mut late = [&mut carol];
    join(&mut server, &mut late);
    five_ticks(&mut server, &mut late);
    assert!(sent(late[0]).is_empty(), "后来的人进来以后不再发");
}
