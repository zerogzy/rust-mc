//! 场景测试：专用服务器上村庄箱子里的东西，和单人一样（openspec 变更 vanilla-extra-villages，
//! specs/vanilla-extra-villages/spec.md「村庄箱子里的东西」）。单人的在 `village_chests.rs`，箱子和世界种子用那里的。
//!
//! 是 `dedicated_world` 的子模块，用它的临时目录、客户端和推进的办法：真的服务器、真的 QUIC 客户端右键打开箱子。
//! 要本机的官方 26.3 jar，没有就失败。

use super::server_limits::{go, place_on};
use super::*;
use crate::village_chests::{CHEST, JAR, Rig, SEED, Villages};
use sim::item::Slot;

fn start(dir: &TempDir) -> DedicatedServer {
    let _villages = Villages::on();
    let setup = WorldSetup { jar: Some(JAR.clone()), ..WorldSetup::plain() };
    DedicatedServer::start(&dir.0, Tuning { log: false, ..Tuning::default() }, setup).unwrap_or_else(|e| panic!("服务器起不来：{e}"))
}

/// 服务端那个箱子里的东西，和还没掷的战利品表。
fn chest(server: &DedicatedServer) -> (Vec<Slot>, Option<(String, i64)>) {
    server.game().lv.entities.get(&CHEST.pos).map(|b| (b.items.clone(), b.loot.clone())).unwrap_or_default()
}

/// Bob 进来，走到箱子上面，等那一列加载好。
fn visit(server: &mut DedicatedServer) -> Client {
    let mut bob = join(server, &mut [], "Bob", 2);
    let p = CHEST.pos;
    go(server, &mut [&mut bob], 0, [p.x as f64 + 0.5, p.y as f64 + 1.0, p.z as f64 + 0.5]);
    loaded(server, &mut [&mut bob], p.to_array());
    let id = server.block(p.x, p.y, p.z).unwrap();
    assert_eq!(reg().block_ident(id).as_str(), "minecraft:chest", "前提：{p} 是箱子");
    bob
}

fn untouched(server: &DedicatedServer, what: &str) {
    let (items, loot) = chest(server);
    assert_eq!(loot.as_ref(), Some(&CHEST.loot), "{what}：箱子该记着战利品表和种子");
    assert!(items.iter().all(Option::is_none), "{what}：没开过的箱子里不该有东西");
}

// vanilla-extra-villages / 村庄箱子里的东西 / 第一次打开、存盘再开（专用服务器）
#[test]
fn 村庄的箱子和单人一样() {
    let mut single = Rig::create();
    let want = single.open_chest();
    single.close();
    assert!(want.iter().any(Option::is_some), "前提：单人打开时里面有东西");

    let dir = TempDir::new(&format!("level-seed={SEED}\nlevel-type=minecraft:normal\nview-distance=2\nspawn-protection=0"));
    let mut server = start(&dir);
    let bob = visit(&mut server);
    untouched(&server, "刚生成");
    leave(&mut server, &mut [], bob);
    server.halt();
    drop(server);

    // 没开过就关服，再开服打开它
    let mut server = start(&dir);
    let mut bob = visit(&mut server);
    untouched(&server, "重开以后");
    place_on(&mut bob, CHEST.pos.to_array(), 1);
    wait(&mut server, &mut [&mut bob], "箱子打开", |s, _| chest(s).1.is_none());
    assert_eq!(chest(&server).0, want, "专用服务器上打开的东西和单人的不一样");
}
