//! 场景测试：开着暂停菜单时生成的村庄，箱子里的东西也要进存档（openspec 变更 vanilla-extra-villages，
//! specs/vanilla-extra-villages/spec.md「村庄箱子里的东西」）。箱子、世界种子和对照的内容用 `village_chests.rs` 的。
//!
//! - 是 `integrated_server` 的子模块，用它的临时目录和客户端：真的单人服务端，在自己的线程上。
//! - `set_for_thread` 管不到服务端的线程，所以用一个数据包启用村庄：里面只有官方 jar 自己的 `villages.json`，
//!   包里写了的结构集就是启用的，摆出来的和模组点名的一样（`前提` 里和 [`CHEST`] 对过）。
//! - 要本机的官方 26.3 jar，没有就失败。

use super::*;
use crate::village_chests::{CHEST, JAR, Rig as Direct, SEED};
use sim::item::Slot;
use world::reg;

/// 人离箱子那一列几列。加载到视距以外 2 列（圆形）：视距 [`NEAR`] 时没有箱子那一列，[`FAR`] 时正好有。
const AWAY: i32 = 5;
const NEAR: i32 = 2;
const FAR: i32 = 3;

/// 只有官方那份村庄结构集的数据包。
fn villages_pack() -> TempDir {
    const SET: &str = "data/minecraft/worldgen/structure_set/villages.json";
    let json = assets::Jar::open(&JAR).and_then(|mut j| j.read(SET)).unwrap_or_else(|e| panic!("官方 jar 里读不出 {SET}：{e}"));
    let dir = TempDir::new();
    let file = dir.0.join(SET);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, json).unwrap();
    dir
}

/// 开世界（没有就新建），人在 `at`，视距 [`NEAR`]，等他脚下那一列加载好。
fn open(dir: TempDir, pack: &TempDir, at: DVec3) -> Rig {
    let ears = UdpSocket::bind((HOME, 0)).unwrap();
    let base = opening(&dir, &ears);
    let o = Opening {
        setup: WorldSetup { jar: Some(JAR.clone()), ..WorldSetup::plain() },
        new: Create { seed: SEED, preset: "minecraft:normal".into(), ..base.new },
        extra_packs: vec![pack.0.clone()],
        place: Place::At([at.x, at.y, at.z, 0.0, 0.0]),
        view: NEAR,
        sim_radius: NEAR,
        far: 0,
        ..base
    };
    let Started { server, connection, extras, terrain, .. } = IntegratedServer::start(o).unwrap_or_else(|e| panic!("开不了：{e}"));
    assert_eq!(terrain.structure_sets(), ["minecraft:villages"], "前提：这个世界有村庄");
    let mut r = Rig { s: server, c: Client::new(connection), extras, lights: HashMap::new(), tops: Vec::new(), edits: HashMap::new(), payloads: Vec::new(), wires: Vec::new(), _ears: ears, dir };
    let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
    r.wait("脚下那一列加载好", |r| r.with(move |_, w| w.store.column_loaded(x, z)));
    r
}

/// 箱子那一列加载着、那一格是箱子。
fn chest_there(w: &StoreEdit) -> bool {
    let p = CHEST.pos;
    w.store.column_loaded(p.x, p.z) && reg().block_ident(w.block(p.x, p.y, p.z)).as_str() == "minecraft:chest"
}

// vanilla-extra-villages / 村庄箱子里的东西 / 存盘再开（单人的服务端，暂停时生成的）
#[test]
fn 暂停时生成的箱子存盘再开() {
    // 没停过、没关过的世界里打开时的样子
    let mut direct = Direct::create();
    let want = direct.open_chest();
    direct.close();
    assert!(want.iter().any(Option::is_some), "前提：没停过的世界里，箱子里有东西");

    let p = CHEST.pos;
    let col = (p.x >> 4, p.z >> 4);
    let stand = p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
    let pack = villages_pack();
    let mut r = open(TempDir::new(), &pack, DVec3::new(stand.x + (AWAY * 16) as f64, 200.0, stand.z));

    // 停住。箱子那一列在视距以外，还没生成过
    r.s.pause(true);
    let (stopped, me, loaded, marked) = r.with(move |g, w| (g.lv.time, g.player.pos, w.store.column_loaded(p.x, p.z), w.store.generated.index_of(col).is_some()));
    assert_eq!(((me.x.floor() as i32) >> 4, (me.z.floor() as i32) >> 4), (col.0 + AWAY, col.1), "前提：人在箱子那一列往东 {AWAY} 列");
    assert!(!loaded && !marked, "前提：停住的时候箱子那一列还没生成过");

    // 在暂停菜单里把视距调大：那一列现在才去生成
    r.s.set_view(FAR, FAR, 0);
    r.wait("停着的时候生成箱子那一列", |r| r.with(move |_, w| w.store.column_loaded(p.x, p.z)));
    let (time, there) = r.with(|g, w| (g.lv.time, chest_there(w)));
    assert!(there, "前提：停着的时候生成的那一列里，{p} 是箱子");
    assert_eq!(time, stopped, "前提：从停住到生成好，一刻都没走");

    // 还停着就退出
    let Rig { s, dir, .. } = r;
    s.close();
    let mut saved = save::open(&dir.0, "World").unwrap_or_else(|e| panic!("读不出存档：{e}"));
    saved.save.finish();
    assert!(saved.generated.index_of(col).is_some(), "前提：存档记着箱子那一列生成过，再打开时不会重新生成");
    drop(saved);
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.0.join("World").join("world.json")).unwrap()).unwrap();
    assert_eq!(json["level"]["time"].as_u64(), Some(stopped), "前提：到存盘也一刻都没走");

    // 再打开，走到箱子旁边
    let mut r = open(dir, &pack, stand);
    r.wait("再打开以后箱子那一列加载好", |r| r.with(|_, w| chest_there(w)));
    let (loot, before, got): (Option<(String, i64)>, Vec<Slot>, Vec<Slot>) = r.with(move |g, w| {
        let look = |g: &Game| g.lv.entities.get(&p).map(|b| (b.loot.clone(), b.items.clone())).unwrap_or_default();
        let (loot, before) = look(g);
        let state = w.block(p.x, p.y, p.z);
        g.open_menu(Menu::Chest(p, None), state, w);
        (loot, before, look(g).1)
    });
    assert_eq!(loot.as_ref(), Some(&CHEST.loot), "再打开以后，没开过的箱子该记着战利品表和种子");
    assert!(before.iter().all(Option::is_none), "没开过的箱子里不该有东西");
    assert_eq!(got, want, "暂停时生成、存过盘的箱子，里面的东西要和没停过、没关过的世界里一样");
}
