//! 场景测试：夜视仪、望远镜、电子战背包的按键和看出去的样子（openspec 变更 warbornrenewed-mod）。

use crate::stage::{Stage, on, own};
use modapi::client::actions::ClientAction;
use modapi::client::event::{ClientBus, ClientTickPost, TickInfo};
use modapi::client::viewport::{ComputeFov, Fov, ScreenEffects};
use modapi::client::{ClientContent, LocalPlayer};
use modapi::{Effect, Stack};
use sim::item::Slot;

#[derive(Default)]
struct Me {
    armor: [Slot; 4],
    hand: Slot,
    scoping: bool,
}

impl LocalPlayer for Me {
    fn food_level(&self) -> i32 {
        20
    }
    fn saturation(&self) -> f32 {
        5.0
    }
    fn exhaustion(&self) -> f32 {
        0.0
    }
    fn health(&self) -> f32 {
        20.0
    }
    fn max_health(&self) -> f32 {
        20.0
    }
    fn absorption(&self) -> f32 {
        0.0
    }
    fn main_hand(&self) -> Option<Stack> {
        self.hand.clone()
    }
    fn off_hand(&self) -> Option<Stack> {
        None
    }
    fn can_hurt(&self) -> bool {
        true
    }
    fn has_effect(&self, _: Effect) -> bool {
        false
    }
    fn can_eat(&self, _: bool) -> bool {
        false
    }
    fn peaceful(&self) -> bool {
        false
    }
    fn natural_regeneration(&self) -> bool {
        true
    }
    fn armor(&self) -> [Slot; 4] {
        self.armor.clone()
    }
    fn is_scoping(&self) -> bool {
        self.scoping
    }
}

impl Stage {
    /// 按一下这个键，走客户端的一刻，再走服务端的一刻。返回客户端当场放的声音。
    fn press(&mut self, key: &str) -> Vec<(String, f32)> {
        ClientContent::of(&self.hooks).keys().iter().find(|k| k.name() == key).expect("有这个键").press();
        let me = Me { armor: self.g.inv.armor.clone(), ..Default::default() };
        ClientBus::of(&self.hooks).fire::<ClientTickPost>(&mut TickInfo { in_world: true, player: Some(&me), ..Default::default() });
        self.run(1);
        let sound = |a| match a {
            ClientAction::Sound { name, pitch, .. } => Some((name, pitch)),
            _ => None,
        };
        ClientBus::of(&self.hooks).take_actions().into_iter().filter_map(sound).collect()
    }

    /// 屏幕效果是第几种，0 = 没有。
    fn effect(&self, scoping: bool) -> u32 {
        let me = Me { armor: self.g.inv.armor.clone(), hand: self.g.inv.selected_stack(), scoping };
        ScreenEffects::pick(&self.hooks, &me).map_or(0, |e| e.1)
    }
}

const NVG: &str = "key.warbornrenewed.nvg_toggle";
const REB: &str = "key.warbornrenewed.reb_backpack_toggle";

// warbornrenewed / 夜视仪 / 放下再翻起
#[test]
fn goggles_down_and_up() {
    let mut t = Stage::new();
    t.g.inv.armor[3] = own("gpngv_nato_wood");
    assert_eq!(t.effect(false), 0);
    assert_eq!(t.press(NVG), [("warbornrenewed:vision.nvg_enable".to_string(), 0.95)]);
    assert_eq!((t.g.inv.armor[3].clone(), t.effect(false)), (on(own("gpngv_nato_wood")), 1));
    assert_eq!(t.press(NVG), [("warbornrenewed:vision.nvg_disable".to_string(), 1.05)]);
    assert_eq!((t.g.inv.armor[3].clone(), t.effect(false)), (own("gpngv_nato_wood"), 0));
    // 另外两种
    for (n, kind) in [("ratnik_10t_wood", 2), ("6b47_fc_b2200_sso", 3)] {
        t.g.inv.armor[3] = on(own(n));
        assert_eq!(t.effect(false), kind, "{n}");
    }
    // 不是夜视仪的，什么都不做
    t.g.inv.armor[3] = own("6b47_emr");
    assert!(t.press(NVG).is_empty());
    assert_eq!((t.g.inv.armor[3].clone(), t.effect(false)), (own("6b47_emr"), 0));
}

// warbornrenewed / 望远镜 / 举起和放下
#[test]
fn binocular_zooms_in() {
    let mut t = Stage::new();
    t.g.inv.items[0] = own("binocular");
    assert!(own("binocular").and_then(|s| world::reg().item_of(s.id)).unwrap().spyglass, "按住右键一直举着");
    let fov = |t: &Stage, scoping| {
        let me = Me { hand: t.g.inv.selected_stack(), scoping, ..Default::default() };
        let mut ev = Fov { player: &me, partial_tick: 0.5, fov: 70.0 };
        ClientBus::of(&t.hooks).fire::<ComputeFov>(&mut ev);
        ev.fov
    };
    assert_eq!((fov(&t, false), t.effect(false)), (70.0, 0));
    (0..20).for_each(|_| drop(fov(&t, true)));
    assert!((fov(&t, true) - 7.0).abs() < 1e-3);
    assert_eq!(t.effect(true), 4);
    assert_eq!((fov(&t, false), t.effect(false)), (70.0, 0), "松开马上恢复");
    // 举着的是别的东西（别的模组的望远镜）
    t.g.inv.items[0] = Stack::named("stone", 1);
    assert_eq!((fov(&t, true), t.effect(true)), (70.0, 0));
    // 夜视仪放下时先看夜视仪的
    (t.g.inv.items[0], t.g.inv.armor[3]) = (own("binocular"), on(own("gpngv_nato_wood")));
    assert_eq!(t.effect(true), 1);
}

// warbornrenewed / 电子战背包 / 开关
#[test]
fn jammer_on_and_off() {
    let mut t = Stage::new();
    let back = |t: &Stage| t.g.inv.extra.get("curios:back");
    let words = |s: Slot| format!("{:?}", sim::item_use::hover_text(&s.unwrap(), false));
    *t.g.inv.extra.slot_mut("curios:back").unwrap() = own("reb_backpack_green");
    assert!(words(back(&t)).contains("reb.disabled"));
    assert!(t.press(REB).is_empty(), "没有声音");
    assert_eq!(back(&t), on(own("reb_backpack_green")));
    assert!(words(back(&t)).contains("reb.enabled"));
    t.press(REB);
    assert_eq!(back(&t), own("reb_backpack_green"));
    // 背着别的东西，什么都不变
    *t.g.inv.extra.slot_mut("curios:back").unwrap() = Stack::named("stone", 1);
    t.press(REB);
    assert_eq!(back(&t), Stack::named("stone", 1));
}

// 审查意见（vanilla-extra-potions）：望远镜也是「正在用的」，两只手各一个时换手也放下（LivingEntity.stopUsingItem）
#[test]
fn swapping_hands_lowers_the_binocular() {
    use game::{Action, PlayerAct};
    let mut t = Stage::new();
    t.g.inv.items[0] = own("binocular");
    t.g.inv.offhand = own("binocular");
    t.g.act(Action::UseItem, &mut t.w);
    t.run(3);
    assert!(t.g.hands_on.scoping.is_some(), "前提：正在看");
    t.g.act(Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, pos: glam::IVec3::ZERO, direction: glam::IVec3::ZERO }, &mut t.w);
    assert!(t.g.hands_on.scoping.is_none());
}
