//! 场景测试：攻击键、使用键的事件和每刻事件里读世界（openspec 变更 effortless-mod，`specs/mod-client-events/spec.md`）。
//! 走整帧入口（`Controller`）。

use crate::camera::Controller;
use crate::interact::EditWorld;
use crate::options::Act;
use crate::testkit::Flat;
use glam::{DVec3, IVec3};
use modapi::client::event::{ClientEvents, ClientTickPost};
use modapi::client::input::InteractionKeyMappingTriggered;
use modapi::{Env, ModDef, Prio, build};
use sim::Blocks;
use sim::player::GameMode;
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use world::{AIR, STONE};

const WALL: IVec3 = IVec3::new(0, 65, 2);

thread_local! {
    static KEYS: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
    static HELD: Cell<[bool; 2]> = const { Cell::new([false; 2]) };
}

static CANCEL: ModDef = ModDef {
    id: "rmc_test_cancel_keys",
    deps: &[],
    init: |r| {
        r.on_client::<InteractionKeyMappingTriggered>(Prio::Normal, |ev| ev.cancel());
        r.on_client::<ClientTickPost>(Prio::Normal, |ev| HELD.set(ev.keys_down));
    },
};
static WATCH: ModDef = ModDef { id: "rmc_test_watch_keys", deps: &[], init: |r| r.on_client::<InteractionKeyMappingTriggered>(Prio::Normal, |ev| KEYS.with_borrow_mut(|k| k.push(ev.attack))) };
static REHEARSE: ModDef = ModDef {
    id: "rmc_test_rehearse",
    deps: &[],
    init: |r| {
        r.on_client::<ClientTickPost>(Prio::Normal, |ev| {
            let level = ev.level.as_deref_mut().expect("世界走着时应有世界");
            level.rehearse(&mut |e, _, _| {
                assert_eq!(e.get(WALL), STONE, "看得到世界");
                e.set(WALL, AIR);
                assert_eq!(e.get(WALL), AIR, "试着改的自己看得到");
                KEYS.with_borrow_mut(|k| k.push(true));
            });
        });
    },
};

/// 站在原点朝 +Z，两格外眼睛高度有一块石头。
fn rig(m: &'static ModDef, mode: GameMode) -> (Controller, Flat, crate::fx::Fx) {
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), mode);
    c.game.lv.hooks = Arc::new(build(&[m], &Env::default()).expect("测试模组应通过启动检查"));
    let mut w = Flat::default();
    w.apply(&[(WALL.to_array(), STONE)]);
    (c, w, crate::fx::Fx::new(crate::sound::Sounds::without_device(None)))
}

/// mod-client-events / 按下攻击键和使用键的事件 / 取消攻击
#[test]
fn cancelled_attack_does_not_dig() {
    let (mut c, mut w, mut fx) = rig(&CANCEL, GameMode::Creative);
    c.act(Act::Attack, true);
    (0..20).for_each(|_| c.frame(0.05, &mut w, &mut fx));
    assert_eq!(w.block(WALL.x, WALL.y, WALL.z), STONE, "取消了的攻击不该挖方块");
    assert_eq!(HELD.get(), [true, false], "模组仍看得到键按着");
    c.act(Act::Attack, false);
    c.frame(0.05, &mut w, &mut fx);
    assert_eq!(HELD.get(), [false; 2]);
}

/// mod-client-events / 按下攻击键和使用键的事件 / 不取消照常
#[test]
fn uncancelled_attack_digs() {
    let (mut c, mut w, mut fx) = rig(&WATCH, GameMode::Creative);
    c.act(Act::Attack, true);
    c.act(Act::Attack, false);
    (0..3).for_each(|_| c.frame(0.05, &mut w, &mut fx));
    assert_eq!(KEYS.take(), [true], "事件应恰好一次，是攻击键");
    assert_eq!(w.block(WALL.x, WALL.y, WALL.z), AIR, "没取消的攻击照常挖");
}

/// mod-client-events / 每刻事件里读世界 / 预演不改世界
#[test]
fn rehearsal_leaves_the_world_alone() {
    let (mut c, mut w, mut fx) = rig(&REHEARSE, GameMode::Survival);
    (0..3).for_each(|_| c.frame(0.05, &mut w, &mut fx));
    assert!(!KEYS.take().is_empty(), "前提：预演跑过");
    assert_eq!(w.block(WALL.x, WALL.y, WALL.z), STONE);
}
