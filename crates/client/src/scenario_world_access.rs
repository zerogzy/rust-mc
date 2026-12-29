//! 场景测试：world-access 里要走 client 的（挥手）。openspec 变更 mod-interaction-events，
//! specs/world-access/spec.md 的需求「挥手」。
//!
//! 用 `testkit::Rig`：玩家在 (0.5, 64, 0.5) 朝 +Z，正前方眼睛高度放一块石头，右键走真实的交互路径
//! （`Interact::tick` → 右键方块事件 `UseItemOn` → 交出的命令在 `hooks::drain` 里执行）。
//! 挥手动画在 camera 那边：camera 每刻在取走世界事件之前调 `hooks::swing_cmds`，这里照样调一次。
//!
//! cargo 的测试多线程并行跑：处理器要记东西就写进 `thread_local!`，每个测试开头清空。

use crate::interact::EditWorld;
use crate::testkit::Rig;
use sim::hooks::{Cmd, Env, Hooks, ModDef, Prio, Registrar, UseItemOn, build};
use sim::player::GameMode;
use std::cell::RefCell;
use std::sync::Arc;

thread_local! {
    /// 右键方块事件触发的次数。
    static USE_ON: RefCell<u32> = const { RefCell::new(0) };
}

fn use_on() -> u32 {
    USE_ON.with(|n| *n.borrow())
}

/// 右键方块事件里交出"主手挥手"的命令，不取消。
const SWING_MAIN: ModDef = ModDef { id: "rmc_test_wa_swing_main", deps: &[], init: init_swing_main };
fn init_swing_main(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |_, ctx| {
        USE_ON.with(|n| *n.borrow_mut() += 1);
        ctx.cmd(Cmd::Swing { offhand: false });
    });
}

fn hooks_of(mods: &[&ModDef]) -> Arc<Hooks> {
    Arc::new(build(mods, &Env::default()).expect("测试模组应通过启动检查"))
}

/// 玩家正前方眼睛高度（方块 (0, 65, 2)）放一块石头，双手空着，准星水平对着它。
fn stone_ahead(r: &mut Rig) -> glam::IVec3 {
    let pos = glam::IVec3::new(0, 65, 2);
    let stone = world::blocks::reg().default_of("stone").expect("应有石头");
    r.w.apply(&[(pos.to_array(), stone)]);
    assert_eq!(r.w.0.get(&pos.to_array()), Some(&stone), "前提：正前方应放上了石头");
    r.p.x_rot = 0.0;
    (r.inv.items[r.inv.selected], r.inv.offhand) = (None, None);
    assert!(r.inv.selected_stack().is_none() && r.inv.offhand.is_none(), "前提：双手应空着");
    pos
}

fn swing_events(r: &Rig) -> Vec<bool> {
    r.lv.events.iter().filter_map(|e| if let sim::level::Event::Swing { offhand, .. } = e { Some(*offhand) } else { None }).collect()
}

// world-access / 挥手 / 原本不挥手的操作
#[test]
fn 原本不挥手的操作() {
    // 对照：没有处理器时，空手右键石头原本不挥手
    {
        let mut r = Rig::new(hooks_of(&[]), GameMode::Survival);
        stone_ahead(&mut r);
        r.it.hands.events.clear();
        r.right_click();
        assert!(swing_events(&r).is_empty(), "没有处理器时空手右键石头，世界事件里不应有挥手：{:?}", swing_events(&r));
        assert!(
            !r.it.hands.events.iter().any(|e| matches!(e, crate::interact::Event::Swing | crate::interact::Event::SwingOff)),
            "没有处理器时空手右键石头原本不挥手，交互事件里不应有挥手：{:?}",
            r.it.hands.events
        );
    }

    // 处理器在右键方块事件里交出"主手挥手"
    USE_ON.with(|n| *n.borrow_mut() = 0);
    let mut r = Rig::new(hooks_of(&[&SWING_MAIN]), GameMode::Survival);
    stone_ahead(&mut r);
    let before = crate::hand::Hands::default();
    assert!(!before.swing.active, "前提：手默认不在挥手");
    r.right_click();
    assert_eq!(use_on(), 1, "右键石头应触发一次右键方块事件");

    // camera 这一刻处理世界事件：主手的挥手动画从头开始
    let mut hands = crate::hand::Hands::default();
    crate::hooks::swing_cmds(&r.lv, &mut hands);
    assert!(hands.swing.active, "处理器交出主手挥手后，主手应开始挥手");
    assert_eq!(hands.swing.ticks, 0, "挥手动画应从头开始（ticks 为 0）");
    assert_eq!(hands.swing.animation, 0.0, "挥手动画应从头开始（进度为 0）");
    assert_eq!(swing_events(&r), vec![false], "世界事件里应有且只有一条主手挥手（swing_cmds 不取走事件）");
}
