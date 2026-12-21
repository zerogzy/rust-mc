//! 森罗酒馆物品的提示（DrinkBlockItem / CocktailBlockItem / JuiceBucketItem / TooltipItem.appendHoverText）。

use crate::gui::Gui;
use sim::item::Stack;
use world::blocks::reg;

const GRAY: u32 = 0xFFAA_AAAA;


pub fn lines(gui: &Gui, s: &Stack, out: &mut Vec<(String, u32)>) {
    let n = s.name();
    match n {
        "trellis" => {
            out.extend([1, 2].map(|i| (gui.tr(&format!("tooltip.kaleidoscope_tavern.trellis.{i}")), GRAY)));
            return;
        }
        "grapevine" => {
            out.extend([1, 2, 3].map(|i| (gui.tr(&format!("tooltip.kaleidoscope_tavern.grapevine.{i}")), GRAY)));
            return;
        }
        "grape" | "ice_grape" | "gold_grape" | "green_grape" => {
            out.push((gui.tr(&format!("tooltip.kaleidoscope_tavern.{n}")), GRAY));
            return;
        }
        _ if sim::food::kt::bucket_fluid(n) > 2 => {
            out.push((gui.tr(&format!("tooltip.kaleidoscope_tavern.{n}")), GRAY));
            return;
        }
        _ => {}
    }
    // ShakerItem.appendHoverText：摇好了列摇出来的，没摇列三样料（有颜色的按颜色）
    if n == "shaker" {
        let items = sim::food::kt::shaker_items(&crate::gui::PACKS.read().unwrap(), s.tag);
        let list: Vec<_> = match items[sim::food::kt::SHAKER_SLOTS] {
            Some(r) => vec![(r, 7)],
            None => items[..sim::food::kt::SHAKER_SLOTS].iter().flatten().map(|t| (*t, sim::food::kt::ingredient_color(t.id).unwrap_or(7))).collect(),
        };
        for (t, c) in list {
            out.push((format!("▶ §{c:x}{}", gui.stack_name(&t)), GRAY));
        }
        return;
    }
    // SignatureCocktailBlockItem.appendHoverText：调出来的效果
    if n == "signature_cocktail" {
        let items = sim::food::kt::shaker_items(&crate::gui::PACKS.read().unwrap(), s.tag);
        let list: Vec<_> = sim::food::kt::signature(&items).0.into_iter().filter(|e| e.chance >= 1.0).collect();
        effect_lines(gui, &list, out);
        return;
    }
    let Some(b) = reg().default_of(n) else { return };
    let drink = sim::level::kind(b) == sim::level::Kind::KtDrink;
    let cocktail = reg().block(b).is("KtCocktailBlock");
    if drink {
        // 颜色说明：在哪个 cocktail_ingredient_<色> 标签里
        if let Some(code) = sim::food::kt::ingredient_color(s.id) {
            let t = format!("{}§{code:x}{}", gui.tr("color.kaleidoscope_tavern.prefix"), gui.tr(&format!("color.kaleidoscope_tavern.{}", sim::food::kt::COLOR_NAMES[code as usize])));
            out.push((t, GRAY));
        }
        let l = sim::food::kt::brew_level(s);
        if l == 0 {
            return;
        }
        let lv = gui.tr(sim::food::kt::level_key(l));
        out.push((gui.fill("tooltip.kaleidoscope_tavern.bottle_block.brew_level", &[&lv]), GRAY));
    } else if !cocktail {
        return;
    }
    let list: Vec<_> = sim::food::kt::shown_entries(s).into_iter().cloned().collect();
    effect_lines(gui, &list, out);
}

/// PotionContents.addPotionTooltip：空一行，每样效果 名字 [等级] (分:秒)，有益 / 中性蓝、有害红。
fn effect_lines(gui: &Gui, list: &[sim::food::kt::Entry], out: &mut Vec<(String, u32)>) {
    if list.is_empty() {
        return;
    }
    out.push((String::new(), GRAY));
    // PotionContents.addPotionTooltip：名字 [等级] (分:秒)，有益 / 中性蓝、有害红
    for e in list {
        let Some(f) = sim::vitals::Effect::parse(&e.effect) else { continue };
        let mut t = gui.tr(&f.key());
        if e.amp > 0 {
            t = format!("{t} {}", gui.tr(&format!("potion.potency.{}", e.amp)));
        }
        if e.seconds > 1 {
            t = gui.fill("potion.withDuration", &[&t, &format!("{:02}:{:02}", e.seconds / 60, e.seconds % 60)]);
        }
        out.push((t, if f.good() { 0xFF55_55FF } else { 0xFFFF_5555 }));
    }
}

/// ShakerOverlay：摇雪克杯时准星下的进度条（图标往右走，每刻 1.5 像素）；指着雪克杯方块时列出里面的料（有颜色的画成那色的菱形）。
pub fn hud(g: &mut Gui, cv: &mut crate::gui::canvas::Canvas, shaking: Option<f32>, aimed: Option<&[sim::item::Slot]>) {
    let (w, h) = g.size;
    let (cx, cy) = ((w / 2.0).floor(), (h / 2.0).floor());
    if let Some(t) = shaking
        && let Some(r) = g.tex("tavern/gui/shaker")
    {
        cv.blit_sub(r, cx - 91.0, cy + 32.0, 181.0, 17.0, 0.0, 0.0, 181.0, 17.0, 0xFFFF_FFFF);
        cv.blit_sub(r, cx - 91.0 + (t * 1.5).round(), cy + 26.0, 11.0, 13.0, 181.0, 0.0, 11.0, 13.0, 0xFFFF_FFFF);
    }
    let Some(items) = aimed else { return };
    let mut x = cx - 28.0;
    for s in items.iter().take(sim::food::kt::SHAKER_SLOTS).flatten() {
        match sim::food::kt::ingredient_color(s.id) {
            None => g.item(cv, *s, x, cy + 26.0, 0.0),
            Some(c) => {
                if let Some(r) = g.tex("tavern/gui/rhombus") {
                    cv.blit_c(r, x, cy + 32.0, 16.0, 16.0, 0xFF00_0000 | sim::food::kt::COLOR_RGB[c as usize]);
                }
            }
        }
        x += 20.0;
    }
}
