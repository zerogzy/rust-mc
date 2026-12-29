//! mod-entity-brain 能力里「随生物存档」的场景测试（openspec 变更 vanilla-extra-villagers，规格 `specs/mod-entity-brain/spec.md`）。
//! 还有「隐身的玩家」经过一局游戏的那一半。其余需求在 `crates/sim/tests/scenario/mod_entity_brain.rs`、`mod_entity_brain_jar.rs`。
//!
//! 约定：
//! - 测试本体用 `testkit::with_test_mods` 在子进程里跑，生物是 `rmc_test_ai` 的 `actor`（`modtest::testbrain`）：记忆 `A` 随存档，
//!   `B` 不随；
//! - 保存走 `WorldData::capture` 加 `save::testkit::write`（和游戏里保存同一条路），读档走 `save::open` 加 `restore_mobs`，
//!   放进新建的一局；世界目录是系统临时目录下的 `rmc-test-*`，测完删掉（断言失败也删）；
//! - 旧存档：从存出来的 `world.json` 里去掉生物记录的 `Brain`；
//! - 期望值一律来自规格。

use crate::inventory::Inventory;
use crate::save::{self, LevelData, PlayerData, WorldData};
use crate::camera::Controller;
use crate::testkit::{Flat, with_mods, with_test_mods};
use ::game::someone::Someone;
use glam::DVec3;
use modtest::testbrain::{A, ACTOR, B, THINKER};
use modtest::{Game, RulesDir, testai};
use sim::commands::Me;
use sim::mob::ai::EntityRef;
use sim::mob::brain_ai::memory::{NEAREST_PLAYERS, NEAREST_VISIBLE_PLAYER};
use sim::mob::{Kind, Mob};
use sim::player::{GameMode, Player};
use sim::vitals::Effect;
use std::collections::HashMap;
use std::path::PathBuf;

// ---------------- 辅助 ----------------

/// 世界目录名。
const NAME: &str = "rmc-test-world";

/// 装着 `rmc_test_ai` 建一局，玩家挪到旁边。规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&testai::MOD], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    g.player.pos = DVec3::new(5.5, 64.0, 5.5);
    g.player.old_pos = g.player.pos;
    (g, rules)
}

/// 世界和生物各走一刻。
fn step(g: &mut Game) {
    g.tick(1);
    g.mob_ticks(1);
}

/// 世界里唯一的一只，应是活着的 `actor`。
fn only(g: &Game) -> &Mob {
    let names: Vec<_> = g.mobs.list.iter().map(|m| m.kind.spec().name).collect();
    assert_eq!(names, [ACTOR], "世界里应只有这一只");
    assert!(g.mobs.list[0].alive(), "它应是活着的");
    &g.mobs.list[0]
}

/// 临时存档根目录；丢掉时整个删掉。
struct TempWorld(PathBuf);

impl Drop for TempWorld {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl TempWorld {
    /// 新的一局里放一只 `actor`，记下 `A`（值 7，剩余 100 刻）和 `B`，存下来。
    fn saved(tag: &str) -> Self {
        let (mut g, _r) = game();
        let kind = Kind::named(ACTOR).unwrap_or_else(|| panic!("前提：应有生物 {ACTOR}"));
        g.mobs.spawn(kind, DVec3::new(0.5, 64.0, 0.5), false, false);
        // Brain 第一刻才建，建好才写得进记忆
        step(&mut g);
        only(&g);
        let b = g.mobs.list[0].brain_mut().expect("前提：走过一刻应有 Brain");
        b.set_memory_with_expiry(&A, 7, 100);
        b.set_memory(&B, 3);
        assert_eq!((b.memory(&A), b.time_until_expiry(&A), b.memory(&B)), (Some(&7), Some(100), Some(&3)), "前提：存之前两条都在");

        let t = Self(save::testkit::temp_root(tag));
        let p = Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Survival);
        let w = WorldData::capture("rmc-test", 7, 0.0, PlayerData::capture(&p, &Inventory::default()), &crate::game::Drops::new(), LevelData::default(), &g.mobs);
        save::testkit::write(&t.0, NAME, &HashMap::new(), w).unwrap_or_else(|e| panic!("写存档失败：{e}"));
        t
    }

    fn json(&self) -> PathBuf {
        self.0.join(NAME).join("world.json")
    }

    fn read_json(&self) -> serde_json::Value {
        let b = std::fs::read(self.json()).unwrap_or_else(|e| panic!("读不了 world.json：{e}"));
        serde_json::from_slice(&b).unwrap_or_else(|e| panic!("world.json 不是 JSON：{e}"))
    }

    /// 读档，放进新建的一局，还没有走刻。
    fn load(&self) -> (Game, RulesDir) {
        let (mut g, r) = game();
        let mut l = save::open(&self.0, NAME).unwrap_or_else(|e| panic!("读存档失败：{e}"));
        l.world.as_ref().expect("存档里应有 world.json").restore_mobs(&mut g.mobs);
        l.save.finish();
        (g, r)
    }
}

// ---------------- 随生物存档 ----------------

/// 能力 mod-entity-brain / 需求「随生物存档」 / 场景「存了再读」
#[test]
fn 存了再读() {
    with_test_mods(concat!(module_path!(), "::存了再读"), || {
        let t = TempWorld::saved("brain-memories");
        // 写法照原版：{"memories": {全名: {"value": …, "ttl": …}}}
        let want = serde_json::json!({ "memories": { A.key().id: { "value": 7, "ttl": 100 } } });
        assert_eq!(t.read_json()["mobs"][0]["Brain"], want, "存档里应只有能存的那条，剩余刻数一起存");

        let (mut g, _r) = t.load();
        // 还没走刻：读回来的原样是剩余 100 刻
        assert_eq!(only(&g).save_ext().brain, Some(want), "读回来应还是剩余 100 刻");
        // Brain 第一刻才建，这一刻已经过去 1 刻
        step(&mut g);
        let b = only(&g).brain().expect("走过一刻应有 Brain");
        assert_eq!(b.memory(&A), Some(&7), "能存的那条应还在");
        assert_eq!(b.time_until_expiry(&A), Some(99), "剩余 100 刻，走了 1 刻应剩 99");
        assert_eq!(b.memory(&B), None, "不能存的那条应没有了");
    });
}

/// 能力 mod-entity-brain / 需求「随生物存档」 / 场景「认不得的记忆」
#[test]
fn 认不得的记忆() {
    with_test_mods(concat!(module_path!(), "::认不得的记忆"), || {
        let t = TempWorld::saved("brain-unknown");
        let mut v = t.read_json();
        let l = v["mobs"][0]["Brain"]["memories"].as_object_mut().expect("前提：存档里应有记忆");
        assert!(l.contains_key(A.key().id), "前提：能存的那条在存档里");
        l.insert("rmc_test_ai:gone".into(), serde_json::json!({ "value": { "x": 1 } }));
        std::fs::write(t.json(), v.to_string()).unwrap_or_else(|e| panic!("写不了 world.json：{e}"));

        let (mut g, _r) = t.load();
        step(&mut g);
        let b = only(&g).brain().expect("走过一刻应有 Brain");
        assert_eq!(b.memory(&A), Some(&7), "认得的那条应还在");
    });
}

/// 能力 mod-entity-brain / 需求「随生物存档」 / 场景「旧存档的生物」
#[test]
fn 旧存档的生物() {
    with_test_mods(concat!(module_path!(), "::旧存档的生物"), || {
        let t = TempWorld::saved("brain-old");
        let mut v = t.read_json();
        let m = v["mobs"][0].as_object_mut().expect("前提：存档里应有这只生物的记录");
        assert!(m.remove("Brain").is_some(), "前提：新存档的生物记录里有 Brain");
        std::fs::write(t.json(), v.to_string()).unwrap_or_else(|e| panic!("写不了 world.json：{e}"));

        let (mut g, _r) = t.load();
        assert_eq!(only(&g).save_ext().brain, None, "读回来应没有记忆");
        step(&mut g);
        let b = only(&g).brain().expect("走过一刻应有 Brain");
        assert_eq!((b.memory(&A), b.memory(&B)), (None, None), "记忆应是空的");
    });
}

// ---------------- 感应器 ----------------

/// 能力 mod-entity-brain / 需求「感应器」 / 场景「隐身的玩家」：谁隐身了由一局游戏告诉生物，不止它自己的那个玩家。
/// （只走生物的那一半在 `crates/sim/tests/scenario/mod_entity_brain.rs`。）
#[test]
fn 隐身效果管用() {
    with_mods(concat!(module_path!(), "::隐身效果管用"), &[&testai::MOD], || {
        let hooks = crate::hooks::shared();
        let at = DVec3::new(0.5, 64.0, 0.5);
        let mut c = Controller::new(at, GameMode::Survival);
        c.game.lv.set_hooks(hooks.clone());
        c.game.mobs.set_hooks(hooks);
        c.game.place(at, 0.0, 0.0);
        c.game.time.set(6000.0);
        let first = c.game.ids()[0];
        let second = c.game.join(Someone::new(Me::new("乙", 2), GameMode::Survival));
        let there = at + DVec3::new(2.0, 0.0, 0.0);
        c.game.as_player(second, |g| g.place(there, 0.0, 0.0)).expect("前提：第二个玩家在");
        let mob = c.game.mobs.spawn(Kind::named(THINKER).expect("前提：有 thinker"), DVec3::new(1.5, 64.0, 12.5), false, false);
        let (mut w, mut fx) = (Flat::default(), crate::fx::Fx::new(crate::sound::Sounds::without_device(None)));
        let mut seen = |c: &mut Controller| {
            // 感应器 20 刻一次
            for _ in 0..25 {
                c.frame(0.05, &mut w, &mut fx);
            }
            let b = c.game.mobs.get(mob).and_then(|m| m.brain()).expect("前提：它在，有 Brain");
            assert_eq!(b.memory(&NEAREST_PLAYERS).map(Vec::len), Some(2), "前提：两个玩家都在附近");
            b.memory(&NEAREST_VISIBLE_PLAYER).copied()
        };
        let hide = |c: &mut Controller, who: u32| {
            c.game.as_player(who, |g| g.player.vitals.effects.push((Effect::Invisibility, 6000, 0))).expect("前提：玩家在");
        };
        assert!(seen(&mut c).is_some(), "前提：都没隐身时看得见");
        hide(&mut c, first);
        assert_eq!(seen(&mut c), Some(EntityRef::Human(second)), "第一个隐身了，应只看得见第二个");
        hide(&mut c, second);
        assert_eq!(seen(&mut c), None, "都隐身了，应谁也看不见");
    });
}
