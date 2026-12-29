//! 场景测试：能力 better-days（openspec 变更 better-days-mod，`specs/better-days/spec.md`）的全部场景。
//! 没装模组时照原版的睡觉在 `crates/game/tests/scenario/world_rules_damage.rs`。

use game::access::EditWorld;
use game::{Game, Out};
use glam::{DVec3, IVec3};
use modapi::Env;
use modtest::{ConfigDir, RulesDir};
use sim::gamerules::Rule;
use sim::player::{GameMode, Keys, Options};
use std::collections::HashMap;
use std::sync::Arc;
use world::{AIR, BlockId, STONE, reg};

const FILE: &str = "betterdays-common.toml";
const BED: IVec3 = IVec3::new(0, 64, 0);

/// y < 64 是石头，(0, 64, 0) 是朝北的红床的床头。
struct Bed(HashMap<[i32; 3], BlockId>);

impl sim::Blocks for Bed {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Bed {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 装着更好的日子的一局，时刻是 `now`，玩家站在床边；配置文件里照 `config` 换掉几行。
fn game(now: f64, config: &[(&str, &str)]) -> (Game, Bed) {
    modtest::install_test_mods_with(&[&betterdays::MOD]);
    let (rules, dir) = (RulesDir::new(), ConfigDir::new());
    let build = || {
        let h = modapi::build(&[&betterdays::MOD], &Env { rules_dir: rules.path().to_path_buf() }).expect("应能装上");
        h.load_configs(dir.path()).expect("应能读配置");
        h
    };
    let mut hooks = build();
    if !config.is_empty() {
        let mut text = dir.read(FILE);
        for (from, to) in config {
            assert_eq!(text.matches(from).count(), 1, "默认的配置文件里应正好有一处 {from}：{text}");
            text = text.replace(from, to);
        }
        dir.write(FILE, &text);
        hooks = build();
    }
    let r = reg();
    let head = r.with(r.with(r.default_of("red_bed").unwrap(), "facing", "north"), "part", "head");
    let w = Bed(HashMap::from([([0, 64, 0], head), ([0, 64, 1], r.with(head, "part", "foot"))]));
    let mut g = Game::new(DVec3::new(2.5, 64.0, 0.5), GameMode::Survival);
    (g.player.on_ground, g.spawned) = (true, true);
    g.lv.hooks = Arc::new(hooks);
    g.time.set(now);
    g.lv.day = now;
    (g, w)
}

/// 只有身体和时间的一刻：不跑世界，免得动物把人打醒。
fn tick(g: &mut Game, w: &mut Bed) {
    g.lv.tick.tick();
    g.body_tick(w, Keys::default(), &Options::default(), true, None);
    g.pass_time();
}

fn said(g: &Game) -> bool {
    g.out.iter().any(|o| matches!(o, Out::Say("Tempus fugit!", _)))
}

// better-days / 睡觉时时间飞快地过 / 睡到早上
#[test]
fn sleeps_through_the_night() {
    let (mut g, mut w) = game(15000.0, &[]);
    g.lv.weather.set(1, 100_000);
    g.lie_down(BED, &w);
    assert!(g.sleep.is_some(), "前提：躺下了");
    let mut list = Vec::new();
    while g.sleep.is_some() && list.len() < 200 {
        tick(&mut g, &mut w);
        list.push(g.time.now());
    }
    // (24000 − 15000) ÷ 110，不满一刻算一刻
    assert_eq!(list[..3], [15110.0, 15220.0, 15330.0]);
    assert_eq!(list.iter().position(|&t| t == 24000.0), Some(81), "{list:?}");
    assert_eq!(list.len(), 83, "到早上的下一刻醒来：{list:?}");
    assert!(said(&g));
    assert!(!g.lv.weather.raining);
}

// better-days / 睡觉时时间飞快地过 / 睡觉的比例凑不够
#[test]
fn not_enough_sleepers() {
    let (mut g, mut w) = game(15000.0, &[]);
    assert!(g.lv.game_rules.set(Rule::PLAYERS_SLEEPING_PERCENTAGE, 101));
    g.lie_down(BED, &w);
    for _ in 0..200 {
        tick(&mut g, &mut w);
    }
    assert!(g.sleep.is_some() && !said(&g));
    assert_eq!(g.time.now(), 15200.0);
}

// better-days / 白天夜晚各自的快慢 / 夜里慢一半
#[test]
fn slower_nights() {
    let (mut g, _) = game(12490.0, &[("nightSpeed = 1.0", "nightSpeed = 0.5")]);
    let mut list = vec![g.time.now()];
    for _ in 0..20 {
        g.pass_time();
        list.push(g.time.now());
    }
    let steps: Vec<f64> = list.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(steps, [[1.0; 10], [0.5; 10]].concat());
}

/// 照 `config` 改过几行的配置，画一次 `screen` 这个界面，画了哪些物品。
fn drawn(screen: &str, config: &[(&str, &str)]) -> Vec<String> {
    use modapi::client::event::{ClientBus, ScreenInfo, ScreenRender, ScreenRenderPost};
    let (g, _) = game(15000.0, config);
    let mut rec = modtest::client::Recorded::new(427, 240);
    let info = ScreenInfo { id: screen, width: 427, height: 240 };
    ClientBus::of(&g.lv.hooks).fire::<ScreenRenderPost>(&mut ScreenRender::new(info, &mut rec, 0, 0, 0.0));
    rec.calls.iter().map(|d| d.name.clone()).collect()
}

// better-days / 床上的钟 / 躺着时
#[test]
fn clock_in_bed() {
    assert_eq!(drawn("minecraft:in_bed_chat", &[]), ["clock"]);
}

// better-days / 床上的钟 / 别的界面和关掉以后
#[test]
fn no_clock_elsewhere() {
    assert!(drawn("minecraft:chat", &[]).is_empty(), "只有床上的界面有");
    assert!(drawn("minecraft:in_bed_chat", &[("displayBedClock = true", "displayBedClock = false")]).is_empty());
    assert!(drawn("minecraft:in_bed_chat", &[("enableSleepFeature = true", "enableSleepFeature = false")]).is_empty());
}

/// 关掉 `enableSleepFeature` 就是原版的睡觉。
#[test]
fn sleep_feature_off() {
    let (mut g, mut w) = game(15000.0, &[("enableSleepFeature = true", "enableSleepFeature = false")]);
    g.lie_down(BED, &w);
    for _ in 0..99 {
        tick(&mut g, &mut w);
    }
    assert_eq!(g.time.now(), 15099.0);
    tick(&mut g, &mut w);
    assert_eq!(g.time.now(), 24000.0);
    tick(&mut g, &mut w);
    assert!(g.sleep.is_none() && !said(&g));
}
