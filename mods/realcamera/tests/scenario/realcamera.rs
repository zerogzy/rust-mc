//! 场景测试：能力 realcamera 的按键和配置（openspec 变更 realcamera-mod）。

use modapi::client::ClientContent;
use modapi::client::camera::{CameraScene, Mat4};
use modapi::{DVec3, Env, Hooks};
use modtest::client::FakePlayer;
use std::path::Path;

fn load(dir: &Path) -> Hooks {
    let hooks = modapi::build(&[&realcamera::MOD], &Env::default()).unwrap_or_else(|e| panic!("{e}"));
    hooks.load_configs(dir).unwrap();
    hooks
}

fn is_on(hooks: &Hooks) -> bool {
    let scene = CameraScene {
        partial_tick: 1.0,
        tick_count: 0,
        feet: DVec3::ZERO,
        eye_height: 1.62,
        bb_height: 1.8,
        x_rot: 0.0,
        y_rot: 0.0,
        head: Mat4::IDENTITY,
        spectator: false,
        crouching: false,
        crawling: false,
        gliding: false,
        held: [const { None }; 2],
        fov: 70.0,
        clip: &|_, _| None,
    };
    ClientContent::of(hooks).camera().expect("登记了镜头").update(&scene).is_some()
}

#[test]
fn f6_is_saved() {
    let dir = std::env::temp_dir().join(format!("rmc-test-realcamera-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let hooks = load(&dir);
    assert!(!is_on(&hooks), "默认关着");
    let content = ClientContent::of(&hooks);
    let key = content.keys().iter().find(|k| k.name() == "key.xtracr_realcamera.togglePerspective").expect("有开关键");
    assert_eq!((key.default_key(), content.keys().len()), (63, 12), "F6");
    key.press();
    content.fire_client_tick(&modapi::client::ClientTick { player: &FakePlayer::default() });
    assert!(is_on(&hooks));
    assert!(is_on(&load(&dir)), "重开以后还开着");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn broken_file_falls_back() {
    let dir = std::env::temp_dir().join(format!("rmc-test-realcamera-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("realcamera.json"), "{").unwrap();
    assert!(!is_on(&load(&dir)));
    assert_eq!(std::fs::read_to_string(dir.join("realcamera.json")).unwrap(), "{", "不改写读不懂的文件");
    std::fs::remove_dir_all(&dir).unwrap();
}
