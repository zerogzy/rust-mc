//! 摆着的瓶子、杯子和酒（BottleBlock / DrinkBlock / GlasswareBlock / CocktailBlock），砸碎、扔出去、喝下去。
//!
//! 酿造等级（BREW_LEVEL 组件，0～6）存在物品的 damage 里：酒没有耐久，等级不同的也不叠在一起，和原版的组件一样。

use modapi::building::sim::level::Event;
use modapi::building::sim::place::Edits;
use modapi::alchemy::BASE_POTION_COLOR;
use modapi::{AIR, BlockCtx, BlockId, DVec3, IVec3, InteractionResult, MobEffectInstance, Slot, SplashEffect, Stack, ThrownHit, reg};

use crate::blocks::{K, kind, kind_named};
use crate::hand::*;
use crate::table::{Entry, block_name, drink_levels, effect, own, st};

/// 每刻往下加多少：药水、燃烧瓶。
pub const POTION: f64 = 0.05;
pub const MOLOTOV: f64 = 0.03;

/// 酒（DrinkBlockItem）。
pub fn is_drink(s: &Stack) -> bool {
    own(s).is_some_and(|n| kind_named(n) == K::Drink)
}

/// 鸡尾酒（CocktailBlockItem，不含特调）。
pub fn is_cocktail(s: &Stack) -> bool {
    own(s).is_some_and(|n| kind_named(n) == K::Glass && n != "empty_glassware")
}

/// 放得进酒架的（BottleBlockItem）：酒、空酒瓶、燃烧瓶。
pub fn is_bottle(s: &Stack) -> bool {
    is_drink(s) || matches!(own(s), Some("empty_bottle" | "molotov"))
}

pub fn brew_level(s: &Stack) -> u8 {
    if is_bottle(s) { s.damage.min(6) as u8 } else { 0 }
}

/// getFilledStack。
pub fn filled(id: BlockId, level: u8) -> Stack {
    Stack { damage: level.min(6) as u16, ..Stack::new(id, 1) }
}

/// 酿造等级的说法。
pub fn level_key(level: u8) -> &'static str {
    const K: [&str; 7] = [
        "message.kaleidoscope_tavern.barrel.brew_level.0",
        "message.kaleidoscope_tavern.barrel.brew_level.1",
        "message.kaleidoscope_tavern.barrel.brew_level.2",
        "message.kaleidoscope_tavern.barrel.brew_level.3",
        "message.kaleidoscope_tavern.barrel.brew_level.4",
        "message.kaleidoscope_tavern.barrel.brew_level.5",
        "message.kaleidoscope_tavern.barrel.brew_level.6",
    ];
    K[level.min(6) as usize]
}

/// 这一瓶喝下去的那组效果：酒按等级（0 级没有），鸡尾酒取第一组。
pub fn entries(s: &Stack) -> &'static [Entry] {
    let all = own(s).map_or(&[][..], drink_levels);
    match brew_level(s) as usize {
        _ if all.is_empty() => &[],
        _ if is_cocktail(s) => &all[0],
        0 => &[],
        l => &all[l.min(all.len()) - 1],
    }
}

// ---------------- 右键 ----------------

/// BottleBlock.useWithoutItem：整个拿起来；DrinkBlock.useItemOn：空手一瓶瓶拿（最后放的先拿）；GlasswareBlock：只有空手拿得起。
pub fn used(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    use InteractionResult::{Pass, Success};
    let (k, empty) = (kind(id), held(c).is_none());
    if k == K::Drink && empty {
        let items = &mut c.edits().entity(p).items;
        if let Some(s) = (0..4).rev().find_map(|i| items[i].take()) {
            c.give(s);
            c.edits().lv.sound(p, "block.glass.place", 1.0, 1.0);
        }
        let n = num(id, "count");
        c.set(p, if n > 1 { set_num(id, "count", n - 1) } else { gone(id) });
        return Success;
    }
    if matches!(k, K::Glass | K::Signature) && !empty || offhand(c) {
        return Pass;
    }
    let list = if k == K::Drink {
        c.edits().entity(p).items.iter_mut().filter_map(Option::take).collect()
    } else {
        contents(c, p, id)
    };
    list.into_iter().for_each(|s| c.give(s));
    c.set(p, gone(id));
    c.edits().lv.sound(p, "block.stone.place", 1.0, 1.0);
    Success
}

/// 拿走以后剩下什么：泡着水的剩水。
fn gone(id: BlockId) -> BlockId {
    if on(id, "waterlogged") { base_vanilla("water") } else { AIR }
}

/// 拆这一格得到什么（除了酒：那几瓶在方块实体里）。
fn contents(c: &mut BlockCtx, p: IVec3, id: BlockId) -> Vec<Stack> {
    match block_name(id) {
        Some("water_bottle") => water_bottle().into_iter().collect(),
        _ if kind(id) == K::Signature => crate::shaker::taken(c.edits(), p, "signature_cocktail").into_iter().collect(),
        _ => c.drops(p, id, None),
    }
}

/// 水瓶：装着原版扩展模组时是原版的，没装时是农夫琐事2 的。
pub fn water_bottle() -> Slot {
    modapi::water_bottle()
}

/// DrinkBlockItem.useOn → tryIncreaseCount：点同一种酒、还没摆满就加一瓶。
pub fn add(c: &mut BlockCtx, p: IVec3, s: Stack) -> bool {
    let id = c.get(p);
    if kind(id) != K::Drink || block_name(id) != own(&s) {
        return false;
    }
    let max = reg().block(id).props.iter().find(|x| x.name == "count").map_or(1, |x| x.values.len() as u32);
    let n = num(id, "count");
    if n >= max {
        return false;
    }
    let items = &mut c.edits().entity(p).items;
    if let Some(i) = (0..4).find(|&i| items[i].is_none()) {
        items[i] = s.with(1);
    }
    c.set(p, set_num(id, "count", n + 1));
    c.edits().lv.sound(p, "block.glass.place", 1.0, 0.8);
    true
}

// ---------------- 砸碎 ----------------

/// 被扔过来的东西砸到（BottleBlock.onProjectileHit）：碎掉；摆着的酒顺带溅出里面等级最高的那瓶，燃烧瓶就地再着一次。
pub fn smashed(e: &mut Edits, p: IVec3, id: BlockId) {
    let best = if kind(id) == K::Drink {
        let list: Vec<Stack> = e.entity(p).items.iter_mut().filter_map(Option::take).collect();
        list.into_iter().max_by_key(brew_level).filter(|s| brew_level(s) > 0)
    } else {
        None
    };
    e.set(p, gone(id));
    e.lv.events.push(Event::Broke { pos: p, id: base_vanilla("glass") });
    if let Some(s) = best {
        e.lv.throw_item(p.as_dvec3(), DVec3::ZERO, s, POTION, 0);
    }
    if block_name(id) == Some("molotov")
        && let Some(s) = st("molotov", 1)
    {
        e.lv.throw_item(p.as_dvec3() + 0.5, DVec3::ZERO, s, MOLOTOV, 0);
    }
}

/// 扔出去的酒碎了（ThrownPotion.applySplash）：音波、倒转、天顶这几个瞬间效果溅到身上不起作用。
pub fn splash(e: &mut Edits, hit: &ThrownHit) {
    // 颜色照 `PotionContents.getColor`：瓶里所有效果的
    let all = entries(&hit.item).iter().filter_map(|e| Some(MobEffectInstance::new(effect(&e.0)?, e.1 * 20, e.2)));
    let color = modapi::alchemy::color_of(all).unwrap_or(BASE_POTION_COLOR);
    let list = entries(&hit.item).iter().filter(|e| !matches!(e.0.as_str(), "shriek_attack" | "upside_down" | "zenith"));
    let list = list.filter_map(|e| Some(SplashEffect { effect: effect(&e.0)?, duration: e.1 * 20, amplifier: e.2, chance: e.3 }));
    e.lv.splash(hit.pos, color, list.collect(), hit.entity);
}

/// 燃烧瓶碎了：半径 3 必着；外面 2 格里越远越不容易着；每列从下往上 3 格找第一格能着的。
pub fn burst(c: &mut BlockCtx, at: DVec3) {
    let o = at.floor().as_ivec3();
    let r: i32 = 3;
    for dx in -r..=r {
        for dz in -r..=r {
            let d2 = (dx * dx + dz * dz) as f64;
            if d2 > (r * r) as f64 {
                let over = d2.sqrt() - r as f64;
                if over > 2.0 || c.random_float() >= (1.0 - over as f32 / 2.0) * 0.6 {
                    continue;
                }
            }
            for dy in -1..=1 {
                let q = o + IVec3::new(dx, dy, dz);
                if c.get(q) == AIR && c.ignite(q) {
                    break;
                }
            }
        }
    }
    c.sound_at(at, "item.firecharge.use", 2.0, 1.0);
    c.sound_at(at, "block.glass.break", 2.0, 1.0);
    let at = at + DVec3::Y * 0.5;
    c.puff("flame", at, DVec3::new(3.0, 1.0, 3.0), 30);
    c.puff("smoke", at, DVec3::new(3.0, 1.0, 3.0), 20);
}

/// 放下一瓶酒：方块实体里记着是几级的。
pub fn store(c: &mut BlockCtx, p: IVec3, s: &Stack) {
    c.edits().entity(p).items[0] = s.with(1);
}
