//! 森罗烧烤的画面：串在烤架上的熟度、咬到第几口换的模型（物品模型 overrides，tools\食物导出 写成 kg_overrides.json）。

use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(serde::Deserialize, Default)]
struct Ov {
    cook: Vec<String>,
    bite: Vec<String>,
}

static OV: LazyLock<HashMap<String, Ov>> = LazyLock::new(|| serde_json::from_str(include_str!("../data/kg_overrides.json")).unwrap_or_default());

/// 咬了 `n` 口（1..4）的样子；模型不够的就停在最后一张（overrides 取最后一个满足的）。
pub fn bite_model(name: &str, n: usize) -> Option<usize> {
    let o = OV.get(name)?;
    let m = o.bite.get(n.min(o.bite.len()).checked_sub(1)?)?;
    world::food::model_alt(m)
}

/// 烤架上烤到第几档（1..5：0.2 生一点 … 0.8 熟、1 糊）。
pub fn cook_model(name: &str, k: usize) -> Option<usize> {
    let o = OV.get(name)?;
    let m = o.cook.get(k.min(o.cook.len()).checked_sub(1)?)?;
    world::food::model_alt(m)
}

use crate::gui::Gui;
use crate::inventory::Stack;
use sim::food::kg;

const GRAY: u32 = 0xFFAA_AAAA;
const DARK: u32 = 0xFF55_5555;

/// 把 %s / %1$s 依次换成参数。
fn fill(t: String, args: &[String]) -> String {
    let mut t = t;
    for (i, a) in args.iter().enumerate() {
        let k = format!("%{}$s", i + 1);
        t = if t.contains(&k) { t.replace(&k, a) } else { t.replacen("%s", a, 1) };
    }
    t
}

/// 物品提示里烧烤的那几行（HotFoodHandler.onTooltip、SeasoningTooltip、各种串的 appendHoverText）。
pub fn lines(gui: &Gui, s: &Stack, out: &mut Vec<(String, u32)>) {
    let r = crate::gui::kg_rec(s.tag);
    let name = s.name();
    let ings = |out: &mut Vec<(String, u32)>| {
        for &i in &r.ings {
            out.push((format!(" - {}", gui.item_name(i)), GRAY));
        }
    };
    match name {
        // AdvancedRackBlockItem.appendHoverText：拆下来的架子里存着什么（空格子写过滤，数量 0）
        "advanced_rack" if s.tag != 0 => {
            let items = (s.tag as usize).checked_sub(1).and_then(|i| crate::gui::PACKS.read().unwrap().get(i).cloned()).unwrap_or_default();
            let at = |i: usize| items.get(i).copied().flatten();
            let shown: Vec<_> = (0..kg::RACK).filter_map(|i| at(i).map(|x| (x, x.count)).or_else(|| at(kg::RACK + i).map(|f| (f, 0)))).collect();
            if !shown.is_empty() {
                out.push((gui.tr("tooltip.kaleidoscope_grilling.advanced_rack.saved_contents"), GRAY));
                for (x, n) in shown {
                    out.push((format!("- {} x {n}", gui.stack_name(&x)), DARK));
                }
            }
        }
        // 油壶：装的什么油、多少（OilPotCompat.nameForDisplay 换名字）
        "oil_pot" => {
            let (n, t) = (kg::oil_count(s.tag), kg::oil_type(s.tag));
            if t == 0 {
                let k = if n > 0 { "tooltip.kaleidoscope_grilling.oil_pot.fat" } else { "tooltip.kaleidoscope_grilling.oil_pot.empty_tooltip" };
                out.push((fill(gui.tr(k), &[n.to_string()]), GRAY));
            } else {
                let o = kg::OILS[t as usize];
                if let Some(first) = out.first_mut() {
                    first.0 = gui.tr(&format!("item.kaleidoscope_grilling.oil_pot.{o}"));
                }
                out.push((fill(gui.tr(&format!("tooltip.kaleidoscope_grilling.oil_pot.{o}")), &[n.to_string()]), GRAY));
                out.push((gui.tr(&format!("tooltip.kaleidoscope_grilling.oil_pot.{o}.heat")), DARK));
            }
        }
        // SkewerRecipeBookItem：名字换成“串谱：xx串”，下面写怎么用
        "skewer_recipe_book" => {
            if let Some(r) = kg::book_record(s.tag) {
                let n = r.name();
                let what = if let Some(t) = n.strip_prefix("raw_").and_then(|t| t.strip_suffix("_skewer")).filter(|_| kg::is_raw(r.id)) {
                    gui.tr(&format!("item.kaleidoscope_grilling.skewer_recipe_name.{t}"))
                } else {
                    gui.item_name(r.id)
                };
                if let Some(first) = out.first_mut() {
                    first.0 = fill(gui.tr("item.kaleidoscope_grilling.skewer_recipe_book.recorded"), &[what]);
                }
                out.push((gui.tr("tooltip.kaleidoscope_grilling.recipe_book.usage"), GRAY));
                out.push((gui.tr("tooltip.kaleidoscope_grilling.recipe_book.wall_usage"), DARK));
            } else {
                out.push((gui.tr("tooltip.kaleidoscope_grilling.recipe_book_empty"), DARK));
                out.push((gui.tr("tooltip.kaleidoscope_grilling.recipe_book.recording"), GRAY));
            }
            return;
        }
        // SkewerPlateItem.appendHoverText：几串、怎么用、盘里有什么
        "skewer_plate" => {
            let items = kg::plate_items(&crate::gui::PACKS.read().unwrap(), s.tag);
            out.push((fill(gui.tr("tooltip.kaleidoscope_grilling.skewer_plate.count"), &[items.len().to_string(), "5".into()]), GRAY));
            out.push((gui.tr("tooltip.kaleidoscope_grilling.skewer_plate.use"), 0xFFFF_FF55));
            out.push((gui.tr("tooltip.kaleidoscope_grilling.skewer_plate.place"), DARK));
            if !items.is_empty() {
                out.push((gui.tr("tooltip.kaleidoscope_grilling.skewer_plate.contents"), DARK));
                for i in items {
                    out.push((format!("- {}", gui.item_name(i.id)), DARK));
                }
            }
            return;
        }
        // UnfinishedSkewerItem：穿了几块 / 一共几块
        "unfinished_skewer" => {
            out.push((fill(gui.tr("tooltip.kaleidoscope_grilling.skewer_progress"), &[r.ings.len().to_string(), kg::expected(&r.ings).to_string()]), 0xFFFF_FF55));
            ings(out);
        }
        "secret_skewer" => {
            ings(out);
            if !kg_hot(gui, &r) {
                let (k, c) = if r.cooked { ("tooltip.kaleidoscope_grilling.secret_skewer.cooked", 0xFFFF_AA00) } else { ("tooltip.kaleidoscope_grilling.secret_skewer.raw", DARK) };
                out.push((gui.tr(k), c));
            }
        }
        _ if kg::is_raw(s.id) => {
            out.push((String::new(), GRAY));
            out.push((gui.tr("tooltip.kaleidoscope_grilling.secret_skewer.raw"), DARK));
        }
        _ => {}
    }
    // SeasoningTooltip：调料瓶自己的说明
    match name {
        "empty_seasoning_bottle" | "pending_seasoning" => {
            out.push((fill(gui.tr("tooltip.kaleidoscope_grilling.seasoning.capacity"), &[r.season.len().to_string(), "8".into()]), GRAY));
            if r.season.is_empty() {
                out.push((gui.tr("tooltip.kaleidoscope_grilling.seasoning.place_and_shake"), DARK));
            } else {
                let missing: Vec<String> = kg::BASE.iter().filter(|b| !r.season.iter().any(|&s| sim::item::name(s) == **b)).filter_map(|b| world::blocks::reg().item(b)).map(|i| gui.item_name(i)).collect();
                if missing.is_empty() {
                    out.push((gui.tr("tooltip.kaleidoscope_grilling.seasoning.ready_to_shake"), 0xFFFF_FF55));
                } else {
                    out.push((fill(gui.tr("tooltip.kaleidoscope_grilling.seasoning.missing_required"), &[missing.join("、")]), 0xFFFF_5555));
                }
                spice_list(gui, &r, out);
            }
            return;
        }
        "special_seasoning" => {
            out.push((fill(gui.tr("tooltip.kaleidoscope_grilling.seasoning.uses_full"), &[(16 - r.uses.min(16) as i32).to_string(), "16".into()]), GRAY));
            out.push((gui.tr("tooltip.kaleidoscope_grilling.seasoning.shift_details"), 0xFFFF_AA00));
            if gui.shift {
                const AQUA: u32 = 0xFF55_FFFF;
                out.push((gui.tr("tooltip.kaleidoscope_grilling.seasoning.provided_effects"), AQUA));
                let fx = describe(gui, &r);
                if fx.is_empty() {
                    out.push((format!("- {}", gui.tr("hud.kaleidoscope_grilling.seasoning.no_effect")), AQUA));
                }
                out.extend(fx.into_iter().map(|t| (format!("- {t}"), AQUA)));
                spice_list(gui, &r, out);
            }
            return;
        }
        _ => {}
    }
    out.extend(describe(gui, &r).into_iter().map(|t| (t, GRAY)));
    // 热的：还能热几分几秒
    if kg_hot(gui, &r) {
        let left = ((r.hot - gui.time) / 20).max(1);
        out.push((String::new(), GRAY));
        out.push((fill(gui.tr("tooltip.kaleidoscope_grilling.hot_food"), &[(left / 60).to_string(), format!("{:02}", left % 60)]), 0xFFFF_5555));
    }
}

/// SeasoningTooltip.appendIngredients：加了哪些（深灰）。
fn spice_list(gui: &Gui, r: &kg::Rec, out: &mut Vec<(String, u32)>) {
    out.push((gui.tr("tooltip.kaleidoscope_grilling.seasoning.added_ingredients"), DARK));
    for &s in &r.season {
        out.push((format!("- {}", gui.item_name(s)), DARK));
    }
}

/// SeasoningEffects.describe：调料带的效果，一样一行。
fn describe(gui: &Gui, r: &kg::Rec) -> Vec<String> {
    let mut out = Vec::new();
    for kind in ["speed", "strength", "duration", "totem", "vitality"] {
        let n = kg::season_count(&r.season, kind);
        if n > 0 {
            out.push(fill(gui.tr(&format!("hud.kaleidoscope_grilling.seasoning.{kind}")), &[n.to_string()]));
        }
    }
    let pepper = kg::season_count(&r.season, "numbness");
    if pepper > 0 {
        let k = if pepper >= 4 { "numbness" } else { "numbness_pending" };
        out.push(fill(gui.tr(&format!("hud.kaleidoscope_grilling.seasoning.{k}")), &[pepper.to_string()]));
    }
    out
}

fn kg_hot(gui: &Gui, r: &kg::Rec) -> bool {
    r.hot > gui.time
}

/// SkewerPlateRenderer.LAYOUTS：一到五串在盘里怎么摆（x、y、z 像素，绕 y 转几度）。
pub const PLATE: [&[[f32; 4]]; 5] = [
    &[[8.0, 4.0, 6.3, 0.0]],
    &[[5.6, 4.15, 5.95, 0.0], [10.4, 4.2, 5.9, 0.0]],
    &[[5.6, 3.95, 6.35, 0.0], [10.4, 4.0, 6.3, 0.0], [8.0, 7.375, 7.65, -22.5]],
    &[[8.0, 3.95, 6.35, 0.0], [12.55, 4.0, 6.3, 0.0], [3.45, 4.0, 6.3, 0.0], [8.0, 7.325, 7.7, -45.0]],
    &[[8.0, 3.95, 6.35, 0.0], [12.55, 4.0, 6.3, 0.0], [3.45, 4.0, 6.3, 0.0], [10.4, 7.325, 7.4, -22.5], [5.7, 7.375, 7.35, -22.5]],
];

/// 盘里第 i 串（一共 n 串）在盘子模型里的摆法（block = 放在地上的多转 180°，SkewerPlateRenderer；物品是 SkewerPlateItemRenderer）。
pub fn plate_slot(n: usize, i: usize, block: bool) -> Option<glam::Mat4> {
    use glam::{Mat4, Vec3};
    let s = PLATE.get(n.checked_sub(1)?)?.get(i)?;
    let mut m = Mat4::from_translation(Vec3::new(s[0], s[1], s[2]) / 16.0) * Mat4::from_rotation_y(s[3].to_radians());
    if block {
        m *= Mat4::from_rotation_z(std::f32::consts::PI);
    }
    Some(m * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2) * Mat4::from_scale(Vec3::splat(0.8)))
}

/// GrillBlockEntity.FlipAnimationData：看到翻面次数变了就记下时间，0.7 秒里把串抬起来转半圈。
struct Flip {
    seen: u16,
    at: Option<std::time::Instant>,
    heights: [f32; 3],
}

static FLIPS: LazyLock<std::sync::Mutex<HashMap<glam::IVec3, Flip>>> = LazyLock::new(Default::default);

/// 第 `i` 根串现在抬多高、转了多少度（GrillRenderer.render）。
pub fn flip_pose(p: glam::IVec3, flips: u16, i: usize) -> (f32, f32) {
    let mut all = FLIPS.lock().unwrap();
    let f = all.entry(p).or_insert(Flip { seen: flips, at: None, heights: [0.0; 3] });
    if f.seen != flips {
        f.seen = flips;
        f.at = Some(std::time::Instant::now());
        let mut h = (p.x as i64).wrapping_mul(0x9E37_79B9) ^ (p.z as i64).wrapping_mul(0x85EB_CA6B) ^ (p.y as i64) ^ flips as i64 * 341_873_128_712;
        for k in f.heights.iter_mut() {
            h = h.wrapping_mul(0x5DEE_CE66D).wrapping_add(11);
            *k = 0.28 + ((h >> 24) & 0xFFFFFF) as f32 / 16_777_216.0 * 0.1;
        }
    }
    let progress = f.at.map_or(1.0, |t| (t.elapsed().as_secs_f32() / 0.7).clamp(0.0, 1.0));
    let animating = flips > 0 && progress < 1.0;
    let lift = if animating { f.heights[i.min(2)] * (std::f32::consts::PI * progress).sin() } else { 0.0 };
    let turn = if animating { flips as f32 - 1.0 + progress } else { flips as f32 } * 180.0;
    (lift, turn)
}

/// 烤架上这根串画哪个模型：生串按阶段换 skewer_cooking_stage，烤好（阶段 2）换成熟串。
pub fn on_grill(id: world::BlockId, phase: u16, flips: u16) -> Option<&'static world::visual::ItemLook> {
    let v = world::visual::visuals();
    let name = sim::item::name(id);
    if name == "secret_skewer" || !sim::food::kg::is_raw(id) {
        return v.item(id);
    }
    if phase == 2 {
        if let Some(c) = sim::food::kg::cooked_of(id) {
            return v.item(c);
        }
    }
    let stage = match phase {
        0 => 0,
        1 => (1 + flips as usize).min(4),
        _ => 5,
    };
    if stage == 0 {
        return v.item(id);
    }
    cook_model(name, stage).and_then(|a| v.alts.get(a)).or_else(|| v.item(id))
}

static SPICE: LazyLock<HashMap<String, [u32; 2]>> = LazyLock::new(|| serde_json::from_str(include_str!("../data/kg_spice.json")).unwrap_or_default());

/// SeasoningColorProvider.color：调料瓶第 i 个 tintindex 的颜色（第 i/2 样调料取样出来的两种颜色，i&1 选哪个）。
/// 不是调料瓶、没装东西就是空的。
pub fn spice(id: world::BlockId, tag: u32) -> Vec<u32> {
    if !matches!(sim::item::name(id), "empty_seasoning_bottle" | "pending_seasoning" | "special_seasoning") || tag == 0 {
        return Vec::new();
    }
    let r = crate::gui::kg_rec(tag);
    r.season.iter().take(8).flat_map(|&s| SPICE.get(sim::item::name(s)).copied().unwrap_or([12086085, 14722410])).collect()
}

/// 把记号色换成调料的颜色；超出装的调料的层不染（-1 = 白）。
pub fn spice_quad(q: &world::visual::Quad, spice: &[u32]) -> world::visual::Quad {
    let mut q = *q;
    let t = q.tint & 0xFF_FFFF;
    let i = t.wrapping_sub(world::food::SPICE_MARK) / 0x010001;
    if t.wrapping_sub(world::food::SPICE_MARK) % 0x010001 == 0 && i < 16 {
        let c = spice.get(i as usize).copied().unwrap_or(0xFF_FFFF);
        q.tint = (c >> 16 & 255) | (c & 0xFF00) | (c & 255) << 16;
    }
    q
}
