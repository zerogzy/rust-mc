//! 准星指着厨具时的提示（PotOverlay、TeapotOverlay、TrashCanOverlay），坐在垃圾桶里时盖住画面的那张图。

use modapi::client::{GuiGraphics, LocalPlayer};
use modapi::{BlockEntity, BlockId, Slot, Stack};

use crate::blocks::{K, kind};
use crate::hand::on;

const WHITE: u32 = 0xFFFF_FFFF;
const RED: u32 = 0xFFFF_5555;

/// 这一帧准星下要写什么。
#[derive(Clone, Default)]
pub enum Tip {
    #[default]
    None,
    Pot(&'static str, u32),
    /// 上面一行，下面一行的键，和它要填的两样。
    Teapot { line: &'static str, water: u16, tea: Slot, done: bool },
    Trash(Vec<Stack>),
}

/// `hot` 是底下有没有火。
pub fn tip(id: BlockId, b: &BlockEntity, hot: bool) -> Tip {
    match kind(id) {
        K::Pot if hot && on(id, "has_oil") => match b.data[0] {
            0 => Tip::Pot("tip.kaleidoscope_cookery.pot.add_ingredient", WHITE),
            1 => Tip::Pot("tip.kaleidoscope_cookery.pot.need_stir_fry", WHITE),
            2 => Tip::Pot("tip.kaleidoscope_cookery.pot.done", RED),
            _ => Tip::None,
        },
        K::Teapot => {
            let (done, water) = (b.data[0] == 2, b.data[1]);
            let tea = b.items.get(usize::from(done)).cloned().flatten();
            let line = match () {
                _ if done => "finished",
                _ if !hot => "no_heat",
                _ if water == 0 => "no_fluid",
                _ if tea.is_none() => "no_tea_base",
                _ => "processing",
            };
            Tip::Teapot { line, water, tea, done }
        }
        K::Trash => Tip::Trash(b.items.iter().flatten().cloned().collect()),
        _ => Tip::None,
    }
}

fn centered(g: &mut dyn GuiGraphics, s: &str, y: i32, color: u32) {
    let x = g.gui_width() / 2 - g.text_width(s) / 2;
    g.text(s, x, y, color, true);
}

/// `inside`：自己坐在垃圾桶里。
pub fn draw(g: &mut dyn GuiGraphics, p: &dyn LocalPlayer, tip: &Tip, inside: bool, first_person: bool) {
    if p.is_spectator() {
        return;
    }
    if inside {
        if first_person {
            let (w, h) = (g.gui_width(), g.gui_height());
            g.blit("kaleidoscope_cookery:textures/gui/trash_can_overlay.png", 0, 0, 0.0, 0.0, w, h, w, h, WHITE);
        }
        return;
    }
    let y = g.gui_height() - 72;
    match tip {
        Tip::None => {}
        Tip::Pot(key, color) => {
            let s = g.translate(key, &[]);
            for (i, line) in g.split(&s, 100).iter().enumerate() {
                centered(g, line, y + 9 * i as i32, *color);
            }
        }
        Tip::Teapot { line, water, tea, done } => {
            let s = g.translate(&format!("tooltip.kaleidoscope_cookery.teapot.progress.{line}"), &[]);
            centered(g, &s, y, WHITE);
            let empty = g.translate("mco.configure.world.slot.empty", &[]);
            let tea = tea.clone().map_or_else(|| empty.clone(), |s| g.item_name(&s));
            let s = if *done {
                g.translate("tooltip.kaleidoscope_cookery.teapot.statue.result", &[&tea])
            } else {
                let water = match water {
                    1 => g.translate("block.minecraft.water", &[]),
                    2 => g.translate("block.minecraft.lava", &[]),
                    3 => g.translate("fluid_type.minecraft.milk", &[]),
                    _ => empty,
                };
                g.translate("tooltip.kaleidoscope_cookery.teapot.statue.fluid_ingredient", &[&water, &tea])
            };
            centered(g, &s, y + 11, WHITE);
        }
        Tip::Trash(list) => {
            let (x, y) = (g.gui_width() / 2 - 28, g.gui_height() / 2 + 4);
            for (i, s) in list.iter().enumerate() {
                g.item(s, x + 20 * i as i32, y);
            }
        }
    }
}
