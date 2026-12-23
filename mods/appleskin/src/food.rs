// 照抄 AppleSkin 3.0.10+mc26.3 squeek/appleskin/helpers/FoodHelper.class（javap 反汇编）
// 改动：ItemStack 的 FOOD / CONSUMABLE 组件换成 modapi::food(物品名)；FoodValuesEvent 不发（没有别的模组改食物数值）；
//       Consumable.onConsumeEffects 里的 ApplyStatusEffectsConsumeEffect 换成 Food::effects（效果、刻数、等级、概率）；
//       MobEffectCategory.HARMFUL 换成 Effect::good() 为假。

use modapi::client::LocalPlayer;
use modapi::{Effect, Stack};

/// `REGEN_EXHAUSTION_INCREMENT`。
pub const REGEN_EXHAUSTION_INCREMENT: f32 = 6.0;
/// `MAX_EXHAUSTION`（`HungerHelper.getMaxExhaustion` 也是这个）。
pub const MAX_EXHAUSTION: f32 = 4.0;

/// `FoodHelper.QueriedFoodResult`：一种食物的数值（默认值和修改后的一样）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Queried {
    pub stack: Stack,
    /// `FoodProperties.nutrition`。
    pub nutrition: i32,
    /// `FoodProperties.saturation`（营养 × 系数 × 2）。
    pub saturation: f32,
    /// `FoodProperties.canAlwaysEat`。
    pub always: bool,
    /// 吃了给的效果（效果、刻数、等级、概率）。
    pub effects: &'static [(Effect, i32, u8, f32)],
}

/// `FoodHelper.isFood` + `query`：物品是食物时给出它的数值，不是时 `None`。
pub fn query(stack: Option<Stack>) -> Option<Queried> {
    let stack = stack?;
    let f = modapi::food(stack.name())?;
    Some(Queried { stack, nutrition: f.nutrition, saturation: f.nutrition as f32 * f.modifier * 2.0, always: f.always, effects: f.effects })
}

/// `FoodHelper.canConsume`：`player.canEat(food.canAlwaysEat())`。
pub fn can_consume(p: &dyn LocalPlayer, f: &Queried) -> bool {
    p.can_eat(f.always)
}

/// `FoodHelper.isRotten`：吃了给的效果里有有害的。
pub fn is_rotten(f: &Queried) -> bool {
    f.effects.iter().any(|e| !e.0.good())
}

/// `FoodHelper.getEstimatedHealthIncrement(Player, ConsumableFood)`。
pub fn estimated_health_increment(p: &dyn LocalPlayer, f: &Queried) -> f32 {
    // Player.isHurt：血量 > 0 且没满
    if !(p.health() > 0.0 && p.health() < p.max_health()) {
        return 0.0;
    }
    let food = (p.food_level() + f.nutrition).min(20);
    let mut heal = 0.0;
    if food as f32 >= 18.0 && p.natural_regeneration() {
        let sat = (p.saturation() + f.saturation).min(food as f32);
        heal = estimated_health_increment_raw(food, sat, p.exhaustion());
    }
    for &(e, duration, amp, _) in f.effects {
        if e == Effect::Regeneration {
            heal += (duration / (50 >> amp).max(1)) as f32;
            // 字节码在找到第一个生命恢复后 break 内层循环
            break;
        }
    }
    heal
}

/// `FoodHelper.getEstimatedHealthIncrement(int, float, float)`：照原版 `FoodData.tick` 一步步算吃完以后能回多少血。
pub fn estimated_health_increment_raw(mut food: i32, mut sat: f32, mut exhaustion: f32) -> f32 {
    let mut heal = 0.0f32;
    if !exhaustion.is_finite() || !sat.is_finite() {
        return 0.0;
    }
    while food >= 18 {
        while exhaustion > MAX_EXHAUSTION {
            exhaustion -= MAX_EXHAUSTION;
            if sat > 0.0 {
                sat = (sat - 1.0).max(0.0);
            } else {
                food -= 1;
            }
        }
        // Float.compare(sat, Float.MIN_NORMAL) > 0
        if food >= 20 && sat > f32::MIN_POSITIVE {
            let limited = sat.min(REGEN_EXHAUSTION_INCREMENT);
            let till_next = next_up(MAX_EXHAUSTION) - exhaustion;
            let ticks = 1.max((till_next / limited).ceil() as i32);
            heal += limited / REGEN_EXHAUSTION_INCREMENT * ticks as f32;
            exhaustion += limited * ticks as f32;
        } else if food >= 18 {
            heal += 1.0;
            exhaustion += REGEN_EXHAUSTION_INCREMENT;
        }
    }
    heal
}

/// `Math.nextUp(float)`（正的有限数）。
fn next_up(x: f32) -> f32 {
    f32::from_bits(x.to_bits() + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_increment_examples() {
        // 饥饿 13 + 面包 5 = 18，饱和度 0+6 夹到 18 以内是 6，消耗度 0：在 18 时每回 1 点加 6 消耗度
        // 6 → 扣 1 饱和（5）……到饱和 0 后扣饥饿到 17 结束
        let h = estimated_health_increment_raw(18, 6.0, 0.0);
        assert_eq!(h, 5.0, "规格「饥饿值 13 拿着面包」估算回血 5");
        assert_eq!(estimated_health_increment_raw(17, 6.0, 0.0), 0.0);
        assert_eq!(estimated_health_increment_raw(18, f32::NAN, 0.0), 0.0);
    }

    #[test]
    fn next_up_is_one_ulp() {
        assert!(next_up(4.0) > 4.0 && next_up(4.0) - 4.0 < 1e-6);
    }
}
