//! 物品自己的样子跟着内容变：咬了几口的串、装了几样的调料瓶、三种辣油的油壶、端着的一盘串；图标上的热食角标和还能撒几次的一条。

use kaleidoscope_cookery::stove::oil_of;
use modapi::client::GuiGraphics;
use modapi::client::item_decoration::ItemDecorationRegistrar;
use modapi::client::item_model::{ItemLook, ItemModel, ItemModelRegistrar, ModelPart};
use modapi::{Identifier, ItemKey, Registrar, Stack, reg};

use super::draw::plate_slot;
use crate::rec::rec;
use crate::skewer::profile;
use crate::spice::{USES, left};
use crate::table::{LOOKS, NS};
use crate::{plate, table};

const WHITE: u32 = 0xFF_FFFF;
/// 没有调色的调料撒进瓶里的两种颜色。
const PLAIN: [i32; 2] = [12_086_085, 14_722_410];

fn only(model: usize) -> ItemLook {
    ItemLook { parts: vec![ModelPart::new(model, [WHITE; 2])], ..ItemLook::default() }
}

/// 一串：第 0 个模型是没咬过的，后面是咬了一口、两口……。
struct Skewer {
    name: &'static str,
}

impl ItemModel for Skewer {
    fn models(&self) -> Vec<String> {
        std::iter::once(format!("{NS}item/{}", self.name)).chain(LOOKS.skewers[self.name].bite.iter().cloned()).collect()
    }

    fn look(&self, _: &Stack, _: bool) -> ItemLook {
        only(0)
    }

    fn look_using(&self, _: &Stack, ticks: u32) -> Option<ItemLook> {
        Some(only(profile(self.name, false).bitten(ticks).min(LOOKS.skewers[self.name].bite.len())))
    }
}

/// SeasoningColorProvider：第 i 个 tintindex 是第 i/2 样调料的两种颜色之一。
fn spiced(s: &Stack, model: usize) -> ItemLook {
    let mut colors: Vec<u32> = rec(s).season.iter().take(8).flat_map(|n| spice(n)).map(|c| c as u32 & WHITE).collect();
    colors.resize(16, WHITE);
    ItemLook { parts: vec![ModelPart::new(model, [colors[0], colors[1]])], tints: colors.split_off(2), ..ItemLook::default() }
}

/// 表里原版的东西带着 `minecraft:`。
fn spice(name: &str) -> [i32; 2] {
    LOOKS.spice.get(name).or_else(|| LOOKS.spice.get(&format!("minecraft:{name}"))).copied().unwrap_or(PLAIN)
}

/// 空瓶、没摇匀的：装了几样画到几样。
struct Filling(&'static str);

impl ItemModel for Filling {
    fn models(&self) -> Vec<String> {
        std::iter::once(format!("{NS}item/{}", self.0)).chain((1..9).map(|k| format!("{NS}item/seasoning_states/pending_{k}"))).collect()
    }

    fn look(&self, s: &Stack, _: bool) -> ItemLook {
        spiced(s, rec(s).season.len().min(8))
    }
}

/// 摇匀的：还剩几格（两次一格），八种瓶子。
struct Shaken;

impl Shaken {
    fn state(s: &Stack) -> usize {
        match left(s).div_ceil(2).min(8) {
            0 => 0,
            k => 1 + (k - 1) * 8 + rec(s).look.min(7) as usize,
        }
    }
}

impl ItemModel for Shaken {
    fn models(&self) -> Vec<String> {
        let at = |n: String| format!("{NS}item/seasoning_special_states/{n}");
        std::iter::once(at("remaining_0".into())).chain((1..9).flat_map(|k| (0..8).map(move |v| (k, v))).map(|(k, v)| at(format!("remaining_{k}_variant_{v}")))).collect()
    }

    fn look(&self, s: &Stack, _: bool) -> ItemLook {
        spiced(s, Self::state(s))
    }
}

/// 厨房的油壶：装着哪种油换哪张。
struct OilPot;

impl ItemModel for OilPot {
    fn models(&self) -> Vec<String> {
        ["kaleidoscope_cookery:item/pot_no_oil", "kaleidoscope_cookery:item/pot_has_oil"]
            .into_iter()
            .map(String::from)
            .chain(["canola", "secret_chili", "premium_chili"].map(|o| format!("{NS}item/oil_pot_{o}")))
            .collect()
    }

    fn look(&self, s: &Stack, _: bool) -> ItemLook {
        only(match oil_of(s) {
            (0, _) => 0,
            (_, ty) => 1 + ty.min(3) as usize,
        })
    }
}

/// SkewerPlateItemRenderer：盘子上摆着里面的串。
struct Plate;

impl ItemModel for Plate {
    fn models(&self) -> Vec<String> {
        vec![format!("{NS}item/skewer_plate_base")]
    }

    fn look(&self, s: &Stack, _: bool) -> ItemLook {
        let list = plate::items(s);
        let shown = list.iter().enumerate().filter_map(|(i, s)| Some((s.clone(), plate_slot(list.len(), i, false)?))).collect();
        ItemLook { shown, ..only(0) }
    }
}

/// `is_hot`：这一叠现在热不热（画图标时不知道几点，由每刻记下的时间定）。
pub fn register(r: &mut Registrar, items: &[(&'static str, ItemKey)], is_hot: impl Fn(&Stack) -> bool + Clone + Send + Sync + 'static) {
    let key = |n: &str| items.iter().find(|i| i.0 == n).unwrap_or_else(|| panic!("没有物品 {n}")).1;
    for (name, _) in items.iter().filter(|i| LOOKS.skewers.contains_key(i.0)) {
        r.register_item_model(key(name), Skewer { name });
    }
    for name in ["empty_seasoning_bottle", "pending_seasoning"] {
        r.register_item_model(key(name), Filling(name));
    }
    r.register_item_model(key("special_seasoning"), Shaken);
    r.register_item_model(key("skewer_plate"), Plate);
    if let Some(pot) = reg().item("kaleidoscope_cookery:oil_pot") {
        r.register_item_model(ItemKey { id: Identifier::parse("kaleidoscope_cookery:oil_pot").expect("写死的名字"), item: pot }, OilPot);
    }
    r.register_item_decoration(key("special_seasoning").item, |g: &mut dyn GuiGraphics, s, x, y| {
        let n = left(s) as i32;
        if (1..USES as i32).contains(&n) {
            let w = (13 * n + USES as i32 / 2) / USES as i32;
            g.fill(x + 2, y + 13, x + 15, y + 15, 0xFF00_0000);
            g.fill(x + 2, y + 13, x + 2 + w, y + 14, 0xFFE0_9A3E);
        }
    });
    // 热食角标：自己的吃的，和厨房做得出来的菜
    let hot = items.iter().filter(|i| table::item(i.0).is_some_and(|t| t.food.is_some())).map(|i| i.1.item);
    let cooked = kaleidoscope_cookery::table::TABLE.items.iter().filter(|i| i.food.is_some()).filter_map(|i| reg().item(&format!("kaleidoscope_cookery:{}", i.name)));
    for id in hot.chain(cooked).collect::<Vec<_>>() {
        let is_hot = is_hot.clone();
        r.register_item_decoration(id, move |g: &mut dyn GuiGraphics, s, x, y| {
            if is_hot(s) {
                g.blit("kaleidoscope_grilling:textures/gui/hot_food_badge.png", x, y, 0.0, 0.0, 16, 16, 16, 16, 0xFFFF_FFFF);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用到的模型都在自带的资源里。
    #[test]
    fn 换的样子都有模型() {
        let all: Vec<String> = LOOKS
            .skewers
            .keys()
            .flat_map(|n| Skewer { name: Box::leak(n.clone().into_boxed_str()) }.models())
            .chain(LOOKS.skewers.values().flat_map(|l| l.cook.iter().cloned()))
            .chain(Filling("empty_seasoning_bottle").models())
            .chain(Filling("pending_seasoning").models())
            .chain(Shaken.models())
            .chain(OilPot.models())
            .chain(Plate.models())
            .collect();
        for m in all {
            let (ns, path) = m.split_once(':').unwrap();
            let file = format!("assets/{ns}/models/{path}.json");
            assert!(crate::RESOURCES.iter().chain(kaleidoscope_cookery::RESOURCES).any(|f| f.0 == file), "模型 {m} 没有");
        }
        assert_eq!(spice("redstone"), [11_144_961, 4_261_120]);
    }
}
