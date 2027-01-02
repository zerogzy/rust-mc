//! mod-poi 能力里「随世界存档」的场景测试（openspec 变更 vanilla-extra-villagers，规格 `specs/mod-poi/spec.md`）。
//! 其余需求在 `crates/sim/tests/scenario/mod_poi.rs`。
//!
//! 约定：
//! - 测试本体用 `testkit::with_test_mods` 在子进程里跑，兴趣点方块来自 `rmc_test_a`（`modtest::testpoi`）；
//! - 保存走 `WorldData::capture` 加 `save::testkit::write`（和游戏里保存同一条路），读档走 `save::open` 加 `restore_mobs`，
//!   放进新建的一局；世界目录是系统临时目录下的 `rmc-test-*`，测完删掉（断言失败也删）；
//! - 读回来的那一局里的方块由测试直接写进 `game.world`，当作区块载入时就有的；
//! - 旧存档、认不得的类型：改存出来的 `level.json`；
//! - 期望值一律来自规格。

use crate::inventory::Inventory;
use crate::save::{self, LevelData, PlayerData, WorldData};
use crate::testkit::with_test_mods;
use glam::{DVec3, IVec3};
use modtest::testpoi::{BURROW, DESK};
use modtest::{Game, RulesDir, TEST_A, block};
use sim::mob::poi::PoiKey;
use sim::place::Edits;
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use std::path::PathBuf;
use world::STONE;

// ---------------- 辅助 ----------------

/// 世界目录名。
const NAME: &str = "rmc-test-world";
/// 被占的那个和另一个，在同一个区块里。
const P: IVec3 = IVec3::new(0, 64, 0);
const Q: IVec3 = IVec3::new(3, 64, 0);

/// 装着 `rmc_test_a` 建一局，玩家挪到旁边。规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_A], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    g.player.pos = DVec3::new(5.5, 64.0, 5.5);
    g.player.old_pos = g.player.pos;
    (g, rules)
}

fn key(g: &Game, name: &str) -> PoiKey {
    g.mobs.poi.types().expect("前提：装了登记兴趣点的模组").named(name).unwrap_or_else(|| panic!("前提：应有兴趣点类型 {name}"))
}

/// 临时存档根目录；丢掉时整个删掉。
struct TempWorld(PathBuf);

impl Drop for TempWorld {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl TempWorld {
    /// 新的一局里在 [`P`] 放 `desk`、在 [`Q`] 放 `other`，占掉 `P` 的位，存下来。
    fn saved(tag: &str, other: &str) -> Self {
        let (mut g, _r) = game();
        for (p, name) in [(P, DESK), (Q, other)] {
            let mut e = Edits::new(&g.world, &mut g.lv);
            e.set(p, block(name));
            e.flush();
            let l = e.finish();
            drop(e);
            for (q, b) in l {
                g.world.set(IVec3::from(q), b);
            }
        }
        g.mob_ticks(1);
        assert_eq!(g.mobs.poi.take(|_| true, |_, _| true, P, 0), Some(P), "前提：{P} 的位应占得到");
        assert_eq!(g.mobs.poi.free_tickets(P), 0, "前提：{P} 被占着");
        assert_eq!(g.mobs.poi.type_at(Q), Some(key(&g, other)), "前提：{Q} 应是 {other}");
        assert_eq!(g.mobs.poi.free_tickets(Q), 1, "前提：{Q} 有空位");

        let t = Self(save::testkit::temp_root(tag));
        let p = Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Survival);
        let w = WorldData::capture("rmc-test", 7, 0.0, PlayerData::capture(&p, &Inventory::default()), &crate::game::Drops::new(), LevelData::default(), &g.mobs);
        save::testkit::write(&t.0, NAME, &HashMap::new(), w).unwrap_or_else(|e| panic!("写存档失败：{e}"));
        t
    }

    fn json(&self) -> PathBuf {
        save::testkit::overworld_dir(&self.0, NAME).join("level.json")
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.json()).unwrap_or_else(|e| panic!("读不了 level.json：{e}"))
    }

    fn set_text(&self, s: &str) {
        std::fs::write(self.json(), s).unwrap_or_else(|e| panic!("写不了 level.json：{e}"));
    }

    /// 读档，放进新建的一局。这一局的世界是空的，还没有走刻。
    fn load(&self) -> (Game, RulesDir) {
        let (mut g, r) = game();
        let mut l = save::open(&self.0, NAME).unwrap_or_else(|e| panic!("读存档失败：{e}"));
        l.world.as_ref().expect("存档里应有 world.json").overworld.restore_mobs(&mut g.mobs);
        l.save.finish();
        (g, r)
    }
}

// ---------------- 随世界存档 ----------------

/// 能力 mod-poi / 需求「随世界存档」 / 场景「占位存了再读」
#[test]
fn 占位存了再读() {
    with_test_mods(concat!(module_path!(), "::占位存了再读"), || {
        let t = TempWorld::saved("poi-tickets", DESK);
        let (mut g, _r) = t.load();
        let desk = key(&g, DESK);
        g.world.set(P, block(DESK));
        g.world.set(Q, block(DESK));
        // 刚读回来，和区块载入、同方块对过一遍以后，都一样
        for when in ["刚读回来", "区块载入以后"] {
            assert_eq!([P, Q].map(|p| g.mobs.poi.type_at(p)), [Some(desk); 2], "{when}：两条记录都应在");
            assert_eq!(g.mobs.poi.free_tickets(P), 0, "{when}：被占的应还是被占着");
            assert_eq!(g.mobs.poi.free_tickets(Q), 1, "{when}：另一个应有空位");
            g.mob_ticks(100);
        }
    });
}

/// 能力 mod-poi / 需求「随世界存档」 / 场景「存档时方块已经不在」
#[test]
fn 存档时方块已经不在() {
    with_test_mods(concat!(module_path!(), "::存档时方块已经不在"), || {
        let t = TempWorld::saved("poi-gone-block", DESK);
        assert!(t.text().contains(DESK), "前提：存档里应有 {DESK} 的记录");
        let (mut g, _r) = t.load();
        g.world.set(P, STONE);
        g.world.set(Q, block(DESK));
        g.mob_ticks(100);
        assert_eq!(g.mobs.poi.type_at(P), None, "那一格是石头，区块载入以后应查不到兴趣点");
        assert_eq!(g.mobs.poi.type_at(Q), Some(key(&g, DESK)), "同一个区块里方块还在的那条应还在");
    });
}

/// 能力 mod-poi / 需求「随世界存档」 / 场景「旧存档」
#[test]
fn 旧存档() {
    with_test_mods(concat!(module_path!(), "::旧存档"), || {
        let t = TempWorld::saved("poi-old", DESK);
        let mut v: serde_json::Value = serde_json::from_str(&t.text()).expect("level.json 应是 JSON");
        assert!(v.as_object_mut().expect("level.json 应是对象").remove("poi").is_some(), "前提：新存档里有兴趣点这一项");
        t.set_text(&v.to_string());
        assert!(!t.text().contains(DESK), "前提：去掉以后存档里没有兴趣点了");
        let (mut g, _r) = t.load();
        g.world.set(P, block(DESK));
        assert_eq!(g.mobs.poi.type_at(P), None, "前提：旧存档读回来没有记录");
        g.mob_ticks(100);
        assert_eq!(g.mobs.poi.type_at(P), Some(key(&g, DESK)), "区块载入以后应查得到工作方块");
        assert_eq!(g.mobs.poi.free_tickets(P), 1, "应没有被占");
    });
}

/// 能力 mod-poi / 需求「随世界存档」 / 场景「认不得的类型」
#[test]
fn 认不得的类型() {
    with_test_mods(concat!(module_path!(), "::认不得的类型"), || {
        let t = TempWorld::saved("poi-unknown", BURROW);
        let text = t.text();
        assert_eq!(text.matches(BURROW).count(), 1, "前提：存档里 {BURROW} 只出现在它那条记录里");
        t.set_text(&text.replace(BURROW, "gone_mod:thing"));
        let log = world::log::Capture::start();
        let (g, _r) = t.load();
        assert!(log.has("gone_mod:thing"), "应有一条警告含有 gone_mod:thing，实际：{:?}", log.lines());
        assert_eq!(g.mobs.poi.type_at(Q), None, "认不得的那条应跳过");
        assert_eq!(g.mobs.poi.type_at(P), Some(key(&g, DESK)), "认得的那条应还在");
        assert_eq!(g.mobs.poi.free_tickets(P), 0, "认得的那条应还是被占着");
    });
}
