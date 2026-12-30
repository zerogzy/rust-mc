//! 测试用的瞬时效果和药水（openspec 变更 vanilla-extra-potions，规格 potion-contents）。
//!
//! 瞬时效果由 [`crate::TEST_A`] 登记，每个测试程序都有：
//! - `rmc_test_a:mend`：有益，颜色 `0xF82423`，作用照 26.3 `HealOrHarmMobEffect` 的瞬间治疗；
//! - `rmc_test_a:smite`：有害，颜色 `0xA9656A`，照瞬间伤害。
//!
//! 每作用一次，按先后记进本线程的 [`instant_calls`]。
//!
//! 药水和物品由单独的模组 [`MOD`] 登记，不在 [`crate::OWN_MODS`] 里：登记过药水以后战利品函数 `set_potion` 就认真查药水了，
//! 而 `scenario_mod_loot`、`integration_mods/jar_loot_tables` 查的是没有药水时的行为。要药水的测试在子进程里用
//! [`crate::install_test_mods_with`] 装它。名字都挂在 `rmc_test_a` 下：
//!
//! | 药水 | 名字 | 效果（刻数、等级） |
//! |---|---|---|
//! | `rush` | `rush` | 速度 3600、0 |
//! | `long_rush` | `rush` | 速度 9600、0 |
//! | `shell` | `shell` | 缓慢 400、3，抗性提升 400、2 |
//! | `still` | `still` | 没有 |
//!
//! 物品 `rmc_test_a:flask`：有药水内容时名字是 `item.rmc_test_a.flask.effect.<药水名字>`，没有时是物品本来的名字。

use sim::alchemy::PotionContents;
use sim::effect::{EffectCtx, EffectTarget, MobEffect, MobEffectCategory, MobEffectInstance, MobEffectProps};
use sim::hooks::{ModDef, Registrar};
use sim::item::Stack;
use sim::item_behavior::ItemBehaviour;
use sim::vitals::Effect;
use std::cell::RefCell;
use world::blocks::ItemProps;

/// 登记药水和 `flask` 的测试模组。
pub static MOD: ModDef = ModDef { id: "rmc_test_potion", deps: &[], init };

/// [`MOD`] 登记的全部药水。
pub const POTIONS: [&str; 4] = ["rmc_test_a:rush", "rmc_test_a:long_rush", "rmc_test_a:shell", "rmc_test_a:still"];

/// 瞬时效果作用了一次。
#[derive(Clone, Debug, PartialEq)]
pub struct InstantCall {
    /// 效果的路径，例如 `mend`。
    pub effect: &'static str,
    pub amplifier: u8,
    /// 强度，0 到 1。
    pub scale: f64,
    /// 目标是不是治疗和伤害反过来的。
    pub inverted: bool,
    /// 目标：玩家是 None，生物是它的编号。
    pub mob: Option<u32>,
}

thread_local! {
    static CALLS: RefCell<Vec<InstantCall>> = const { RefCell::new(Vec::new()) };
}

/// 本线程里瞬时效果作用的记录，按先后。
pub fn instant_calls() -> Vec<InstantCall> {
    CALLS.with(|c| c.borrow().clone())
}

/// 清空本线程的记录。
pub fn clear_instant_calls() {
    CALLS.with(|c| c.borrow_mut().clear());
}

// 照抄 26.3 net/minecraft/world/effect/HealOrHarmMobEffect.java（applyInstantaneousEffect）
// 改动：伤害都算普通的魔法伤害；多记一笔调用
struct HealOrHarm {
    name: &'static str,
    harm: bool,
}

impl MobEffect for HealOrHarm {
    fn is_instantaneous(&self) -> bool {
        true
    }
    fn apply_instantaneous_effect(&self, c: &mut EffectCtx, amplifier: u8, scale: f64) {
        let inverted = c.inverted_heal_and_harm();
        let mob = match c.target() {
            EffectTarget::Player(_) => None,
            EffectTarget::Mob(m) => Some(m.id),
        };
        CALLS.with(|l| l.borrow_mut().push(InstantCall { effect: self.name, amplifier, scale, inverted, mob }));
        let amount = |base: i32| (scale * (base.wrapping_shl(amplifier as u32)) as f64 + 0.5) as i32 as f32;
        if self.harm == inverted { c.heal(amount(4)) } else { c.hurt(amount(6)) }
    }
}

/// `flask`：按药水内容起名（`PotionItem.getName` 的写法）。
struct Flask;

impl ItemBehaviour for Flask {
    fn name(&self, stack: &Stack) -> Option<String> {
        PotionContents::of(stack).map(|c| c.name_key("item.rmc_test_a.flask.effect."))
    }
}

/// [`crate::TEST_A`] 的那一份：只有瞬时效果。
pub(crate) fn register(r: &mut Registrar) {
    r.mob_effect("mend", MobEffectProps::of(MobEffectCategory::Beneficial, 0xF82423), HealOrHarm { name: "mend", harm: false });
    r.mob_effect("smite", MobEffectProps::of(MobEffectCategory::Harmful, 0xA9656A), HealOrHarm { name: "smite", harm: true });
}

fn init(r: &mut Registrar) {
    r.in_namespace("rmc_test_a", |r| {
        let fx = MobEffectInstance::new;
        r.potion("rush", "rush", &[fx(Effect::Speed, 3600, 0)]);
        r.potion("long_rush", "rush", &[fx(Effect::Speed, 9600, 0)]);
        r.potion("shell", "shell", &[fx(Effect::Slowness, 400, 3), fx(Effect::Resistance, 400, 2)]);
        r.potion("still", "still", &[]);
        r.item_with("flask", ItemProps::of(), Flask);
    });
}
