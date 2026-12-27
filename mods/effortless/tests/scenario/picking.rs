//! 场景测试：能力 effortless 的客户端一侧（openspec 变更 effortless-mod，specs/effortless/spec.md）：接管点击、预览、轮盘、设置。

use crate::rig::Rig;
use effortless::client::shape::{MODES, Mode};
use effortless::client::{Config, pattern::Transformer};
use modapi::building::sim::player::GameMode;
use modapi::client::ClientContent;
use modapi::client::event::{ClientBus, ScreenOpening, Opening};
use modapi::client::key::{KeyInput, Mods};
use modapi::client::screen::{Screen, ScreenCmd};
use modapi::{AIR, IVec3};
use modtest::client::Recorded;
use std::time::Duration;

/// 玩家脚下南边一点的地面，低头 45 度看得到。
fn looking_down(mode: Mode) -> (Rig, effortless::client::app::Shared) {
    let (mut r, app) = Rig::client(GameMode::Survival);
    r.g.player.x_rot = 45.0;
    r.give(0, "stone", 10);
    r.give(1, "iron_pickaxe", 1);
    app.lock().eff.set_mode(mode);
    r.tick();
    (r, app)
}

/// 世界里 y = 64 那层有几格不是空气。
fn placed(r: &Rig) -> usize {
    (-8..8).flat_map(|x| (-8..8).map(move |z| IVec3::new(x, 64, z))).filter(|&p| r.at(p) != AIR).count()
}

// effortless / 轻松建造是可选的模组 / 装上以后没选模式
#[test]
fn no_mode_leaves_keys_alone() {
    let (mut r, _app) = looking_down(Mode::Disabled);
    assert!(!r.press(true) && !r.press(false), "没选模式不接管");
}

// effortless / 选点和预览 / 接管点击、手里换成放不了的
#[test]
fn first_click_previews_second_builds() {
    let (mut r, app) = looking_down(Mode::Line);
    // 低头 60 度，第一格就在身前（0, 64, 1）：离得再远一点，抬头以后选中的是竖着的那根轴
    r.g.player.x_rot = 60.0;
    r.tick();
    assert!(r.press(false), "选了模式就接管");
    r.tick();
    {
        let a = app.lock();
        assert!(a.eff.building(), "点了第一下，正在建造");
        assert!(!a.eff.preview.done.is_empty(), "预览里有格子");
    }
    assert_eq!((placed(&r), r.count("stone")), (0, 10), "第一下没有放");

    r.items.selected = 1;
    r.tick();
    {
        let a = app.lock();
        assert!(!a.eff.preview.done.is_empty(), "换成镐子以后还在算预览");
        assert!(a.eff.preview.done.iter().all(|d| !d.res.ok()), "拿着镐子放不出方块");
    }

    r.items.selected = 0;
    (0..3).for_each(|_| r.tick());
    // 抬头一点，看着第一格顶面往前第三格（0, 64, 4）
    r.g.player.x_rot = 8.8;
    assert!(r.press(false));
    r.tick();
    assert!(placed(&r) > 1 && placed(&r) + r.count("stone") as usize == 10, "换回石头，第二下照样放：{} 格", placed(&r));
    r.tick();
    assert!(app.lock().eff.tips.iter().any(|t| t.priority == 1024), "做完的结果回到了客户端");
}

// effortless / 选点和预览 / 被动模式
#[test]
fn passive_needs_its_key() {
    let (mut r, app) = looking_down(Mode::Line);
    app.lock().cfg.passive = true;
    assert!(!r.press(true), "没按着被动建造键不接管");
    let k = ClientContent::of(&r.g.hooks).keys().iter().find(|k| k.name() == "key.effortless.passive_build_modifier.desc").expect("应有按键");
    k.press();
    r.tick();
    assert!(r.press(true), "按着就接管");
}

/// 按 Esc 开暂停菜单：点了一半的不算了。
#[test]
fn pause_menu_cancels() {
    let (mut r, app) = looking_down(Mode::Line);
    r.press(false);
    r.tick();
    assert!(app.lock().eff.building());
    ClientBus::of(&r.g.hooks).fire::<ScreenOpening>(&mut Opening::new(None, "minecraft:menu/pause"));
    assert!(!app.lock().eff.building());
}

fn opened(r: &Rig) -> Box<dyn Screen> {
    let l = ClientBus::of(&r.g.hooks).take_screen_cmds();
    l.into_iter().find_map(|c| if let ScreenCmd::Open(s) = c { Some(s) } else { None }).expect("应打开一个界面")
}

// effortless / 轮盘和设置 / 换模式
#[test]
fn wheel_picks_a_mode() {
    let (mut r, app) = looking_down(Mode::Line);
    let k = ClientContent::of(&r.g.hooks).keys().iter().find(|k| k.name() == "key.effortless.build_mode_radial.desc").expect("应有按键").clone();
    k.press();
    r.tick();
    let mut s = opened(&r);
    assert_eq!(s.id(), "effortless:wheel");
    // “墙”那一瓣的正中
    let (w, h) = (427, 240);
    let a = MODES.iter().position(|&m| m == Mode::Wall).unwrap() as f64 / MODES.len() as f64 * std::f64::consts::TAU - std::f64::consts::FRAC_PI_2;
    let at = (w as f64 / 2.0 + a.cos() * 50.0, h as f64 / 2.0 + a.sin() * 50.0);
    let mut rec = Recorded::new(w, h);
    let mut frame = |s: &mut Box<dyn Screen>| s.render(&mut rec, at.0 as i32, at.1 as i32, 0.0);
    frame(&mut s);
    assert!(s.mouse_clicked(at.0, at.1, 1));
    assert_eq!(app.lock().eff.mode, Mode::Wall);
    let alt = KeyInput::new(226, Mods::default());
    s.key_released(&alt);
    let closed = (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(20));
        frame(&mut s);
        ClientBus::of(&r.g.hooks).take_screen_cmds().iter().any(|c| matches!(c, ScreenCmd::Close))
    });
    assert!(closed, "松开键以后应收起");
}

// effortless / 轮盘和设置 / 设置存下来
#[test]
fn settings_are_saved_and_survive_damage() {
    modtest::install_test_mods();
    let dir = std::env::temp_dir().join(format!("rmc-test-{}-effortless", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let c = Config { reserved: 5, presets: vec![Transformer::array()], ..Config::default() };
    assert_eq!(Config::load(&dir), Config::default(), "没有文件用默认的");
    c.save(&dir);
    assert_eq!(Config::load(&dir), c);
    std::fs::write(dir.join("effortless.json"), "{坏的").unwrap();
    assert_eq!(Config::load(&dir), Config::default());
    assert_eq!(std::fs::read_to_string(dir.join("effortless.json.damaged")).unwrap(), "{坏的", "原文件留着");
    let _ = std::fs::remove_dir_all(&dir);
}
