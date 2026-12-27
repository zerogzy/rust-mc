//! 场景测试：能力 player-extension（openspec 变更 parcool-mod）。

use crate::inventory::Inventory;
use crate::modclient::ClientPlayer;
use crate::modworld::ModRender;
use crate::options::{Act, Bind, KEYS};
use crate::player_model;
use crate::testkit::Flat;
use glam::DVec3;
use modapi::client::animation::{AnimationCtx, PlayerAnimation};
use modapi::client::render::{HumanoidPose, RenderContent, RenderRegistrar};
use modapi::player::PlayerExt;
use modapi::{Env, Hooks, ModDef, Registrar};
use sim::player::{GameMode, Keys, Options, Player};
use std::any::Any;
use winit::keyboard::KeyCode;

/// 不让跳。
#[derive(Clone)]
struct Heavy;
impl PlayerExt for Heavy {
    fn clone_box(&self) -> Box<dyn PlayerExt> {
        Box::new(self.clone())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn cancel_jump(&self) -> bool {
        true
    }
}

/// 举着右臂，不走路。
struct Raise;
impl PlayerAnimation for Raise {
    fn pre(&self, _: &AnimationCtx, pose: &mut HumanoidPose) -> bool {
        pose.right_arm.x_rot = -3.0;
        true
    }
}

fn init(r: &mut Registrar) {
    r.player_extension(|| Box::new(Heavy));
    r.register_player_animation(Raise);
}
static A: ModDef = ModDef { id: "rmc_test_ext_a", deps: &[], init };
static B: ModDef = ModDef { id: "rmc_test_ext_b", deps: &[], init };

fn built(mods: &[&'static ModDef]) -> Hooks {
    modapi::build(mods, &Env::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn player(hooks: &Hooks) -> Player {
    let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    p.install_ext(hooks);
    for _ in 0..20 {
        p.tick(&Flat::default(), Keys::default(), &Options::default());
    }
    p
}

/// 默认键位里绑在 `b` 上的动作。
fn bound(b: Bind) -> Vec<Act> {
    KEYS.iter().filter(|k| k.default == b).map(|k| k.act).collect()
}

#[test]
fn vanilla_speed_and_sprint_key() {
    assert_eq!(bound(Bind::Key(KeyCode::ControlLeft)), [Act::Sprint]);
    let mut p = player(&built(&[]));
    assert!(p.ext.0.is_none());
    for _ in 0..60 {
        p.tick(&Flat::default(), Keys { forward: true, sprint: true, ..Default::default() }, &Options::default());
    }
    let speed = (p.pos - p.old_pos).length() * 20.0;
    assert!(p.sprinting && (speed - 5.612).abs() < 0.01, "原版疾跑每秒 5.612 格，这里 {speed}");
    assert!(!p.is_crawling_pose());
}

#[test]
fn cancelled_jump() {
    let jump = |hooks: &Hooks| {
        let mut p = player(hooks);
        p.tick(&Flat::default(), Keys { jump: true, ..Default::default() }, &Options::default());
        p.pos.y
    };
    assert!(jump(&built(&[])) > 64.4, "没有扩展时跳起来");
    assert_eq!(jump(&built(&[&A])), 64.0);
}

#[test]
fn registered_twice() {
    let e = modapi::build(&[&A, &B], &Env::default()).err().expect("启动失败");
    assert!(e.contains(A.id) && e.contains(B.id), "{e}");
}

#[test]
fn replaced_pose() {
    let hooks = built(&[&A]);
    let mut p = player(&hooks);
    for _ in 0..13 {
        p.tick(&Flat::default(), Keys { forward: true, ..Default::default() }, &Options::default());
    }
    let inv = Inventory::default();
    let cp = ClientPlayer::new(&p, &inv);
    let pose = |moves: bool, content: &RenderContent| player_model::pose(&p, 1.0, 0.0, false, moves, &ModRender { content, player: &cp, layers: false }).humanoid();
    let plain = player_model::pose(&p, 1.0, 0.0, false, true, &ModRender::none()).humanoid();
    assert_ne!(plain.right_leg.x_rot, 0.0, "对照：走路时腿在摆");
    let got = pose(true, RenderContent::of(&hooks));
    assert_eq!((got.right_arm.x_rot, got.right_leg.x_rot), (-3.0, 0.0));
    assert_eq!(pose(false, RenderContent::of(&hooks)), plain, "第一人称不做");
}
