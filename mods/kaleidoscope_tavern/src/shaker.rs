//! 调酒：雪克杯（ShakerBlock / ShakerItem）放三样料摇一摇，倒进空鸡尾酒杯；特调鸡尾酒按放进去的料算效果和颜色。
//!
//! 雪克杯、特调里的东西是 [`Mix`]：摆着时是方块实体的数据，拿在手里时写在物品的 `custom_data` 里。

use modapi::building::sim::place::Edits;
use modapi::components::{Patch, Tag as Nbt, apply, patch};
use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockId, DVec3, IVec3, InteractionResult, Slot, Stack, item_tag, reg};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

use crate::bottles::{brew_level, filled, is_cocktail, is_drink, water_bottle};
use crate::hand::*;
use crate::table::{Entry, NS, base, drink_levels, matches, own, recipes, st};

/// ChatFormatting 的 16 色，§0..§f 的顺序（cocktail_ingredient_<色> 标签）。
pub const COLOR_NAMES: [&str; 16] = ["black", "dark_blue", "dark_green", "dark_aqua", "dark_red", "dark_purple", "gold", "gray", "dark_gray", "blue", "green", "aqua", "red", "light_purple", "yellow", "white"];
pub const COLOR_RGB: [u32; 16] = [0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555, 0x5555FF, 0x55FF55, 0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55, 0xFFFFFF];

/// 装几样（ShakerItem.STORAGE_SIZE）；后面那格放摇出来的。
pub const SLOTS: usize = 3;
/// 没存东西的特调：SignatureCocktailBlockItem 的默认蓝。
pub const PLAIN: u32 = 0x5555FF;

/// 三样料和摇出来的，每样写成 `名字*酿造等级`，空的是空串。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mix {
    pub items: [String; SLOTS + 1],
    /// 放料那一下晃一晃，从哪一刻开始；0 = 没晃过。
    pub start: u64,
}

saved!(Mix);

const DATA: &str = "minecraft:custom_data";
const KEY: &str = "kaleidoscope_tavern:mix";

impl Mix {
    pub fn slots(&self) -> [Slot; SLOTS + 1] {
        std::array::from_fn(|i| {
            let (n, l) = self.items[i].rsplit_once('*')?;
            let s = Stack::named(n, 1)?;
            Some(if is_drink(&s) { filled(s.id, l.parse().ok()?) } else { s })
        })
    }

    pub fn put(&mut self, i: usize, s: &Stack) {
        self.items[i] = format!("{}*{}", s.name(), brew_level(s));
    }

    pub fn is_empty(&self) -> bool {
        self.items.iter().all(String::is_empty)
    }

    /// 摇出来的。
    pub fn result(&self) -> Slot {
        self.slots()[SLOTS]
    }

    /// 写在物品上的；没有的是空的。
    pub fn of(s: &Stack) -> Mix {
        let list = || match patch(s.comps).get(DATA)?.as_ref()?.as_compound()?.get(KEY)? {
            Nbt::String(v) => Some(v.clone()),
            _ => None,
        };
        let mut m = Mix::default();
        for (to, x) in m.items.iter_mut().zip(list().unwrap_or_default().split(',')) {
            *to = x.to_owned();
        }
        m
    }

    /// 写到物品上，`custom_data` 里别人的不动。
    pub fn write(&self, mut s: Stack) -> Stack {
        let mut data = patch(s.comps).get(DATA).and_then(|t| t.as_ref()?.as_compound()).cloned().unwrap_or_default();
        if self.is_empty() {
            data.remove(KEY);
        } else {
            data.insert(KEY.into(), Nbt::String(self.items.join(",")));
        }
        let new = (!data.is_empty()).then_some(Nbt::Compound(data));
        let more: Patch = [(DATA.to_string(), new)].into();
        apply(&mut s, &more);
        s
    }
}

/// 在哪个 cocktail_ingredient_<色> 标签里（§ 码）。
pub fn color_of(s: &Stack) -> Option<u8> {
    static TAGS: LazyLock<[String; 16]> = LazyLock::new(|| COLOR_NAMES.map(|c| format!("{NS}cocktail_ingredient_{c}")));
    TAGS.iter().position(|t| item_tag(s, t)).map(|i| i as u8)
}

/// 装几样了。
pub fn filled_slots(m: &Mix) -> usize {
    m.items[..SLOTS].iter().filter(|s| !s.is_empty()).count()
}

/// ShakerItem.releaseUsing：按着摇了几刻 → 摇出什么（不到 19 刻不算）。
pub fn shake(m: &Mix, used: u32) -> Slot {
    match used {
        0..19 => None,
        69..89 => st("signature_cocktail", 1),
        // handRecipe：配方对上就是那杯，对不上是特调
        89..99 => {
            let have: Vec<BlockId> = m.slots()[..SLOTS].iter().flatten().map(|s| s.id).collect();
            recipes().shaker.iter().find(|r| matches(&r.ins, &have)).map(|r| r.out).or_else(|| st("signature_cocktail", 1))
        }
        _ => st("mystery_cocktail", 1),
    }
}

/// CocktailEffectHelper.collectFromStorage + mergeEffects、ColorUtils.mixColors：特调的效果（同种效果时长相加 ×1.2，等级、概率取大）和颜色。
pub fn signature(m: &Mix) -> (Vec<Entry>, u32) {
    if m.is_empty() {
        return (Vec::new(), PLAIN);
    }
    let water = water_bottle().map(|s| s.id);
    let (mut merged, mut colors): (Vec<Entry>, Vec<u8>) = (Vec::new(), Vec::new());
    for s in m.slots()[..SLOTS].iter().flatten() {
        // 药水：白色，效果取药水自带的（水瓶没有）
        if Some(s.id) == water {
            colors.push(15);
            continue;
        }
        colors.extend(color_of(s));
        let all = own(s).map_or(&[][..], drink_levels);
        let l = brew_level(s) as usize;
        if l == 0 || all.is_empty() {
            continue;
        }
        for e in &all[l.min(all.len()) - 1] {
            match merged.iter_mut().find(|m| m.0 == e.0) {
                Some(m) => {
                    m.1 += e.1;
                    m.2 = m.2.max(e.2);
                    m.3 = m.3.max(e.3);
                }
                None => merged.push(e.clone()),
            }
        }
    }
    for m in &mut merged {
        m.1 = (m.1 as f32 * 1.2) as i32;
    }
    let color = if colors.is_empty() {
        0xFFFFFF
    } else {
        let n = colors.len() as u32;
        let sum = |sh: u32| colors.iter().map(|&c| COLOR_RGB[c as usize] >> sh & 255).sum::<u32>() / n;
        sum(16) << 16 | sum(8) << 8 | sum(0)
    };
    (merged, color)
}

/// 拿走这一格的雪克杯、特调：里面的东西写在物品上。
pub fn taken(e: &mut Edits, p: IVec3, item: &str) -> Slot {
    let m = data::<Mix>(e, p).clone();
    st(item, 1).map(|s| m.write(s))
}

/// ShakerBlock.useItemOn：空手整个拿走（连里面的东西）；拿着 cocktail_ingredient 就往里加。只认主手。
pub fn used(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    use InteractionResult::{Pass, Success};
    if offhand(c) {
        return Pass;
    }
    let Some(s) = held(c) else {
        if let Some(s) = taken(c.edits(), p, "shaker") {
            c.give(s);
        }
        c.set(p, AIR);
        c.edits().lv.sound(p, "block.lantern.break", 1.0, 1.0);
        return Success;
    };
    if !item_tag(&s, &format!("{NS}cocktail_ingredient")) {
        return Pass;
    }
    add(c, p, s);
    Success
}

/// ShakerBlockEntity.addIngredient：三格各放一个；酒要酿到 4 级以上；倒出来的瓶子、杯子还给人。
fn add(c: &mut BlockCtx, p: IVec3, s: Stack) {
    let now = c.game_time();
    let m = data::<Mix>(c.edits(), p);
    let Some(slot) = m.items[..SLOTS].iter().position(String::is_empty) else { return };
    if is_drink(&s) && brew_level(&s) < 4 {
        return say(c, "message.kaleidoscope_tavern.shaker.brew_level_too_low");
    }
    m.put(slot, &s);
    // putState.start：放料时晃一下
    m.start = now.max(1);
    let left = if is_drink(&s) {
        st("empty_bottle", 1)
    } else if is_cocktail(&s) {
        st("empty_glassware", 1)
    } else if water_bottle().is_some_and(|w| w.id == s.id) {
        Stack::named("glass_bottle", 1)
    } else {
        None
    };
    c.edits().lv.sound(p, if left.is_some() { "item.bottle.empty" } else { "entity.item_frame.add_item" }, 0.75, 1.0);
    spend(c);
    if let Some(s) = left {
        c.give(s);
    }
    c.puff("bubble_pop", p.as_dvec3() + DVec3::new(0.5, 0.75, 0.5), DVec3::new(0.2, 0.3, 0.2), 8);
}

/// ShakerItem.useOn → pourResult：摇好了的雪克杯点空鸡尾酒杯，倒成那杯（特调记下三样料）。返回倒空了的雪克杯。
pub fn pour(c: &mut BlockCtx, p: IVec3, s: Stack) -> Slot {
    let id = c.get(p);
    if crate::table::block_name(id) != Some("empty_glassware") {
        return None;
    }
    let mut m = Mix::of(&s);
    let out = m.result()?;
    let b = withb(face(base(own(&out)?), facing_of(id)), "waterlogged", on(id, "waterlogged"));
    c.set(p, b);
    if own(&out) == Some("signature_cocktail") {
        m.items[SLOTS].clear();
        m.start = 0;
        *data::<Mix>(c.edits(), p) = m;
    }
    c.puff("effect", p.as_dvec3() + 0.5, DVec3::splat(0.1), 20);
    c.edits().lv.sound(p, "item.bottle.fill", 1.0, 1.0);
    Some(Mix::default().write(s))
}

/// 放下来：物品上写着的带到方块实体里。
pub fn store(c: &mut BlockCtx, p: IVec3, s: &Stack) {
    let m = Mix::of(s);
    if reg().block(c.get(p)).name.starts_with(NS) {
        *data::<Mix>(c.edits(), p) = m;
    }
}
