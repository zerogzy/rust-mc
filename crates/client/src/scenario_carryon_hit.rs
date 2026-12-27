//! 场景测试：Carry On 受伤时放下（openspec 变更 mod-entity-ai，`specs/mod-damage-events/spec.md`
//! 「Carry On 受伤时放下」，design.md D9、D11）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 事件总线用 `modlist` 里的 `carryon` 建，配置从临时目录加载（[`ConfigDir`]，测完删掉），做法同 `scenario_carryon_config.rs`；
//! - "游戏走 1 刻"是真的 `Controller::frame`，一次正好走一刻；箱子用潜行空手右键真的搬起来；
//! - 受伤直接调 `Player::hurt_in`，之前至少走过 1 刻（受伤事件要的总线每刻同步一次）；
//! - "旁边"按 3 格以内算（以玩家脚所在的格子为中心，7×7×7），并且不在玩家身上，同 `scenario_carryon_command.rs`。

use crate::camera::Controller;
use crate::interact::{EditWorld, Sight};
use crate::options::Act;
use crate::testkit::Flat;
use glam::{DVec3, IVec3};
use modtest::ConfigDir;
use carryon::Carry;
use sim::Blocks;
use sim::hooks::{Env, Hooks, build};
use sim::level::{BlockEntity, Kind as BeKind};
use sim::player::GameMode;
use sim::vitals::Cause;
use std::sync::Arc;
use world::blocks::reg;

// ---------------- 配置 ----------------

const COMMON: &str = "carryon-common.toml";
const OFF: &str = "dropCarriedWhenHit = false";
const ON: &str = "dropCarriedWhenHit = true";

/// 新建一份模组列表 `[carryon]` 的事件总线，从 `dir` 加载配置。
fn load(dir: &ConfigDir) -> Hooks {
    let mods = modlist::selected(Some(&["carryon"])).unwrap_or_else(|e| panic!("模组列表里应有 carryon：{e}"));
    let h = build(&mods, &Env::default()).unwrap_or_else(|e| panic!("carryon 应通过启动检查：{e}"));
    h.load_configs(dir.path()).unwrap_or_else(|e| panic!("加载配置应成功：{e}"));
    h
}

/// 加载过配置的事件总线。`drop_when_hit` 为假时是默认配置，为真时只把 `dropCarriedWhenHit` 那一行改成 true。
fn hooks_with(drop_when_hit: bool) -> Arc<Hooks> {
    let dir = ConfigDir::new();
    let first = load(&dir);
    let text = dir.read(COMMON);
    assert_eq!(text.matches(OFF).count(), 1, "前提：默认的 {COMMON} 里应正好有一处 {OFF}：\n{text}");
    if !drop_when_hit {
        return Arc::new(first);
    }
    let changed = text.replace(OFF, ON);
    dir.write(COMMON, &changed);
    let h = load(&dir);
    assert_eq!(dir.read(COMMON), changed, "前提：{ON} 是合法的值，加载时不应改写文件");
    Arc::new(h)
}

// ---------------- 测试环境 ----------------

/// 玩家脚所在的格子。
const FEET: IVec3 = IVec3::new(0, 64, 0);
/// 箱子原来的位置：玩家正前方 2 格。
const CHEST: IVec3 = IVec3::new(0, 64, 2);

/// 一局游戏：生存玩家站在 (0.5, 64, 0.5)，朝 +Z，y < 64 是石头，中午。
struct Play {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Play {
    /// 玩家已经搬着一个空箱子，满血，世界里没有箱子；没按着任何键。
    fn carrying_chest(drop_when_hit: bool) -> Self {
        let mut g = Self::new(drop_when_hit);
        let chest = reg().default_of("chest").expect("应有箱子");
        g.w.apply(&[(CHEST.to_array(), chest)]);
        let items = vec![sim::item::Stack::named("cobblestone", 3)];
        g.c.game.lv.restore(CHEST, BeKind::Chest, BlockEntity { items, ..Default::default() });
        assert_eq!(g.chests(), vec![CHEST], "前提：箱子放好了");

        g.sneak_click(CHEST.as_dvec3() + 0.5);

        assert!(g.carries_chest(), "前提：玩家正搬着箱子，实际：{}", g.carry_desc());
        assert!(g.chests().is_empty(), "前提：搬起以后世界里没有箱子：{:?}", g.chests());
        assert_eq!(g.c.game.player.vitals.health, 20.0, "前提：血量 20");
        g
    }

    /// 走过 3 刻，两手空着。
    fn new(drop_when_hit: bool) -> Self {
        let hooks = hooks_with(drop_when_hit);
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.game.lv.set_hooks(hooks.clone());
        c.game.mobs.set_hooks(hooks);
        c.game.place(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
        // 中午
        c.game.time.set(6000.0);
        c.game.time.paused = true;
        // 没有资源索引，也不开声卡
        let fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
        let mut g = Self { c, w: Flat::default(), fx };
        g.ticks(3);
        g
    }

    /// 俯仰对准 `to`（偏航不变），右键一下，走 1 刻。
    fn click(&mut self, to: DVec3) {
        let d = to - (self.c.game.player.pos + DVec3::Y * self.c.game.player.eye_height_target() as f64);
        self.c.game.player.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
        assert!(self.c.act(Act::Use, true), "前提：使用键归 Controller 管");
        self.tick();
        self.c.act(Act::Use, false);
    }

    /// 按住左 Shift（潜行键和搬运键都是它），两手空着右键 `to`，再松开。
    fn sneak_click(&mut self, to: DVec3) {
        assert!(self.c.game.inv.items[self.c.game.inv.selected].is_none() && self.c.game.inv.offhand.is_none(), "前提：两手空着");
        let key = modapi::client::ClientContent::of(&self.c.game.lv.hooks).keys().iter().find(|k| k.name() == "key.carry.desc").cloned().expect("应注册了搬运键");
        self.c.keys.shift = true;
        key.press();
        // 按键下一刻才送到
        self.ticks(2);
        self.click(to);
        self.c.keys.shift = false;
        key.release();
        // 松开键再走 5 刻：受伤前总线同步过，能再右键了，也确认搬着的东西没有自己放下
        self.ticks(5);
    }

    /// 走一刻。
    fn tick(&mut self) {
        let n = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, n + 1, "前提：一次正好走一刻");
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.tick();
        }
    }

    /// 玩家受 1 点 `cause` 的伤害（要真的受了伤），再走 2 刻。
    fn hurt_then_two_ticks(&mut self, cause: Cause) {
        assert!(self.c.game.player.hurt_in(&Sight(&self.w), cause, 1.0), "前提：玩家真的受了伤");
        self.ticks(2);
    }

    fn carries_chest(&self) -> bool {
        matches!(self.carried(), Some(Carry::Block(b)) if reg().block(b.state).name == "chest")
    }

    fn carried(&self) -> Option<&Carry> {
        crate::testkit::carried(&self.c.game.player, &self.c.game.lv.hooks)
    }

    fn carry_desc(&self) -> String {
        crate::testkit::carry_desc(self.carried())
    }

    /// 世界里所有的箱子。
    fn chests(&self) -> Vec<IVec3> {
        self.w.0.iter().filter(|(_, b)| reg().block(**b).name == "chest").map(|(p, _)| IVec3::from_array(*p)).collect()
    }
}

// ---------------- 场景 ----------------

// mod-damage-events / Carry On 受伤时放下 / 开着配置挨打就放下
#[test]
fn drops_chest_when_hit_if_enabled() {
    let mut g = Play::carrying_chest(true);
    g.hurt_then_two_ticks(Cause::Cactus);

    assert!(g.carried().is_none(), "手上不应再搬着东西，实际：{}", g.carry_desc());
    let at = g.chests();
    assert_eq!(at.len(), 1, "世界里应正好有 1 个箱子：{at:?}");
    assert!((at[0] - FEET).abs().max_element() <= 3, "箱子应在玩家旁边（3 格以内），实际在 {}", at[0]);
    assert!(at[0] != FEET && at[0] != FEET + IVec3::Y, "箱子不应放在玩家身上，实际在 {}", at[0]);
    assert_eq!(g.c.game.player.vitals.health, 19.0, "伤害照常：血量应是 19");
}

// mod-damage-events / Carry On 受伤时放下 / 默认不放下
#[test]
fn keeps_chest_when_hit_by_default() {
    let mut g = Play::carrying_chest(false);
    g.hurt_then_two_ticks(Cause::Cactus);

    assert!(g.carries_chest(), "默认配置下手上应还搬着箱子，实际：{}", g.carry_desc());
}

// mod-damage-events / Carry On 受伤时放下 / 卡在墙里总是放下
#[test]
fn always_drops_chest_when_in_wall() {
    let mut g = Play::carrying_chest(false);
    g.hurt_then_two_ticks(Cause::InWall);

    assert!(g.carried().is_none(), "卡在墙里受伤，手上不应再搬着东西，实际：{}", g.carry_desc());
}

// ---------------- 搬起和放下、搬着东西时的限制（carryon-logic） ----------------

/// 里面的东西总共几个圆石。
fn cobble(b: &BlockEntity) -> u32 {
    b.items.iter().flatten().filter(|s| s.name() == "cobblestone").map(|s| s.count as u32).sum()
}

// carryon / 搬着东西时的限制 / 死了放在旁边
#[test]
fn drops_chest_nearby_on_death() {
    let mut g = Play::carrying_chest(false);
    assert!(g.c.game.player.hurt_in(&Sight(&g.w), Cause::Cactus, 100.0), "前提：玩家真的受了伤");
    assert!(!g.c.game.player.alive(), "前提：玩家死了");
    g.tick();

    assert!(g.carried().is_none(), "手上不应再搬着东西，实际：{}", g.carry_desc());
    let at = g.chests();
    assert_eq!(at.len(), 1, "世界里应正好有 1 个箱子：{at:?}");
    assert!((at[0] - FEET).abs().max_element() <= 3, "箱子应在 3 格以内，实际在 {}", at[0]);
    assert_eq!(cobble(&g.c.game.lv.entities[&at[0]]), 3, "箱子里应是 3 个圆石");
}

// carryon / 搬起和放下 / 搬蜂箱
#[test]
fn hive_keeps_its_bees() {
    let mut g = Play::new(false);
    let hive = reg().default_of("beehive").expect("应有蜂箱");
    g.w.apply(&[(CHEST.to_array(), hive)]);
    let mut home = sim::mob::bee::Hive::default();
    home.bees = vec![sim::mob::bee::Guest { min: 100_000, ..Default::default() }; 2];
    g.c.game.mobs.hives.insert(CHEST, home);
    let bees = |g: &Play| g.c.game.mobs.list.iter().filter(|m| m.kind == sim::mob::Kind::Bee).count();

    g.sneak_click(CHEST.as_dvec3() + 0.5);
    match g.carried() {
        Some(Carry::Block(b)) => assert_eq!(b.entity.as_ref().and_then(|e| e.hive.as_ref()).map(|h| h.bees.len()), Some(2), "手上的蜂箱里应有 2 只蜜蜂"),
        _ => panic!("应搬起了蜂箱，实际：{}", g.carry_desc()),
    }
    assert_eq!((g.c.game.mobs.hives.len(), bees(&g)), (0, 0), "原来那一格没有蜂巢了，也没有蜜蜂飞出来");

    // 对着 (0,63,2) 的顶面放回去
    g.click(CHEST.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    g.tick();
    assert!(g.carried().is_none(), "应放下了，实际：{}", g.carry_desc());
    assert_eq!(reg().block(g.w.block(CHEST.x, CHEST.y, CHEST.z)).name, "beehive");
    assert_eq!(g.c.game.mobs.hives.get(&CHEST).map(|h| h.bees.len()), Some(2), "新位置的蜂箱里应还是 2 只");
    assert_eq!(bees(&g), 0, "不应有蜜蜂飞出来");
}
