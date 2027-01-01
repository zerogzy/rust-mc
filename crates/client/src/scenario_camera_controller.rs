//! 场景测试：能力 camera-controller、realcamera 里要用到玩家模型和相机的（openspec 变更 realcamera-mod）。

use crate::camctl::{look, update};
use crate::camera::Controller;
use crate::testkit::Flat;
use glam::{DVec3, EulerRot, Mat4, Quat, Vec3};
use modapi::client::ClientRegistrar;
use modapi::client::camera::{CameraBody, CameraController, CameraScene, CameraView};
use modapi::{Env, Hooks, ModDef, Registrar};
use sim::player::{GameMode, Player};
use std::sync::Arc;

const UP: CameraView = CameraView { shift: Vec3::new(0.0, 0.5, 0.0), rotation: Quat::IDENTITY, aim_from_eye: false, aim_along_camera: false, body: CameraBody::Hands };

/// 往上挪半格。
struct Raise;
impl CameraController for Raise {
    fn update(&self, _: &CameraScene) -> Option<CameraView> {
        Some(UP)
    }
}

fn raise(r: &mut Registrar) {
    r.register_camera_controller(Raise);
}
static A: ModDef = ModDef { id: "rmc_test_cam_a", deps: &[], init: raise };
static B: ModDef = ModDef { id: "rmc_test_cam_b", deps: &[], init: raise };

fn built(mods: &[&'static ModDef]) -> Hooks {
    modapi::build(mods, &Env::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn ask(hooks: &Hooks, first: bool, p: &Player) -> Option<CameraView> {
    update(first, hooks, &Flat::default(), p, 1.0, 0.0, [const { None }; 2], 70.0)
}

#[test]
fn vanilla_without_mods() {
    let p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    assert_eq!(ask(&built(&[]), true, &p), None);
    let mut c = Controller::new(p.pos, GameMode::Survival);
    c.game.lv.hooks = Arc::new(built(&[]));
    assert!(!c.shows_body());
    let eye = c.game.player.pos + DVec3::Y * c.game.player.eye_height_at(0.0) as f64;
    assert!((c.camera(&Flat::default()).0 - eye).length() < 1e-6);
}

#[test]
fn moved_camera() {
    let hooks = built(&[&A]);
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let eye = c.camera(&Flat::default()).0;
    c.view = ask(&hooks, true, &c.game.player);
    assert!((c.camera(&Flat::default()).0 - eye - DVec3::Y * 0.5).length() < 1e-6, "相机高 0.5 格");
    let l = look(c.view.as_ref(), &c.game.player, 1.0).expect("准星从镜头出去");
    assert!((l.shift.y - 0.5).abs() < 1e-6);
    // 第三人称不归它管
    assert_eq!(ask(&hooks, false, &c.game.player), None);
    c.cycle_camera();
    let behind = c.camera(&Flat::default()).0;
    c.view = None;
    assert_eq!(c.camera(&Flat::default()).0, behind);
    // 准星照旧从眼睛出去
    assert!(look(Some(&CameraView { aim_from_eye: true, ..UP }), &c.game.player, 1.0).is_none());
}

#[test]
fn registered_twice() {
    let Err(e) = modapi::build(&[&A, &B], &Env::default()) else { panic!("该启动失败") };
    let e = e.to_string();
    assert!(e.contains(A.id) && e.contains(B.id), "{e}");
}

/// 装上真实相机、配置写成 `cfg`。
fn realcamera(test: &str, cfg: &str) -> Hooks {
    let dir = std::env::temp_dir().join(format!("rmc-test-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("realcamera.json"), cfg).unwrap();
    let hooks = built(&modlist::selected(Some(&["realcamera"])).unwrap());
    hooks.load_configs(&dir).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    hooks
}

#[test]
fn sits_on_the_head() {
    let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    // 默认只跟高度：水平位置和朝向还是原版的
    let v = ask(&realcamera("cam-height", r#"{"enabled":true}"#), true, &p).unwrap();
    assert!(v.shift.x.abs() < 1e-5 && v.shift.z.abs() < 1e-5 && v.shift.y.abs() < 0.2, "{}", v.shift);
    // 全跟随：站着时朝向和原版一样，位置在脸前面一点
    let hooks = realcamera("cam-follow", r#"{"enabled":true,"index":2}"#);
    for (yaw, pitch) in [(0.0f32, 0.0f32), (90.0, 0.0), (-135.0, 40.0)] {
        (p.y_rot, p.x_rot) = (yaw, pitch);
        (p.y_head_rot, p.y_head_rot_o, p.y_body_rot, p.y_body_rot_o) = (yaw, yaw, yaw, yaw);
        // 第三人称一帧，丢掉平滑的状态
        ask(&hooks, false, &p);
        let v = ask(&hooks, true, &p).unwrap();
        let facing = Quat::from_euler(EulerRot::YXZ, std::f32::consts::PI - yaw.to_radians(), -pitch.to_radians(), 0.0);
        assert!(v.rotation.dot(facing).abs() > 0.9999, "{yaw} {pitch}");
        let ahead = v.shift.dot(v.rotation * Vec3::NEG_Z);
        assert!((-0.1..0.4).contains(&ahead), "{ahead}");
        // 身体在镜头下面
        let CameraBody::Bound { place, .. } = v.body else { panic!() };
        let place: Mat4 = place;
        assert!((-1.8..-1.3).contains(&place.transform_point3(Vec3::ZERO).y));
    }
}
