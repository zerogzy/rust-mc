//! 提示框最后加的几行：热食还热多久，几样材料怎么来（HotFoodHandler.onTooltip、IngredientAcquisitionTooltip）；
//! 麻了以后准星转圈（NumbCrosshairMixin）。

use modapi::client::event::{ClientEvents, GuiLayerPost, GuiLayerPre};
use modapi::client::gui_layer::CROSSHAIR;
use modapi::client::{ClientRegistrar, ClientTooltipComponent, GuiGraphics};
use modapi::{Prio, Registrar};
use std::time::Instant;

use super::Shared;
use crate::rec::rec;
use crate::table::NS;

const RED: u32 = 0xFFFF_5555;
const DARK: u32 = 0xFF55_5555;

/// 一行字；键是空的就是空行。
struct Line {
    key: String,
    args: Vec<String>,
    color: u32,
}

impl Line {
    fn text(&self, g: &mut dyn GuiGraphics) -> String {
        if self.key.is_empty() {
            return String::new();
        }
        let args: Vec<&str> = self.args.iter().map(String::as_str).collect();
        g.translate(&self.key, &args)
    }
}

impl ClientTooltipComponent for Line {
    fn height(&self) -> i32 {
        10
    }

    fn width(&self, g: &mut dyn GuiGraphics) -> i32 {
        let s = self.text(g);
        g.text_width(&s)
    }

    fn render(&self, g: &mut dyn GuiGraphics, x: i32, y: i32) {
        let s = self.text(g);
        g.text(&s, x, y, self.color, true);
    }
}

/// 还剩几分几秒；凉了是 None。
fn left(hot: u64, now: u64) -> Option<[String; 2]> {
    let secs = hot.checked_sub(now).filter(|&t| t > 0)?.div_euclid(20).max(1);
    Some([(secs / 60).to_string(), format!("{:02}", secs % 60)])
}

/// 写着怎么来的几样。
fn source(name: &str) -> Option<&str> {
    if name == "kaleidoscope_cookery:raw_cow_offal" {
        return Some("raw_cow_offal");
    }
    name.strip_prefix(NS).filter(|n| matches!(*n, "chicken_skin" | "chicken_wing" | "squid_tentacle" | "houttuynia" | "onion" | "sweet_potato" | "canola_seeds"))
}

/// 准星离开中间多远、一秒转多少弧度。
const RADIUS: f64 = 24.0;
const SPIN: f64 = 2.2;

pub fn register(r: &mut Registrar, app: &Shared) {
    let me = app.clone();
    r.on_gather_tooltip(move |ev| {
        if let Some(args) = left(rec(&ev.stack).hot, me.lock().now) {
            ev.add(Box::new(Line { key: String::new(), args: Vec::new(), color: RED }));
            ev.add(Box::new(Line { key: "tooltip.kaleidoscope_grilling.hot_food".into(), args: args.into(), color: RED }));
        }
        if let Some(n) = source(ev.stack.name()) {
            ev.add(Box::new(Line { key: format!("tooltip.kaleidoscope_grilling.acquisition.{n}"), args: Vec::new(), color: DARK }));
        }
    });
    let (me, start) = (app.clone(), Instant::now());
    r.on_client::<GuiLayerPre>(Prio::Normal, move |ev| {
        if ev.layer != CROSSHAIR || !me.lock().numb {
            return;
        }
        let a = start.elapsed().as_secs_f64() * SPIN;
        ev.g.push_pose();
        ev.g.pose_translate((a.cos() * RADIUS) as f32, (a.sin() * RADIUS) as f32);
        me.lock().turned = true;
    });
    let me = app.clone();
    r.on_client::<GuiLayerPost>(Prio::Normal, move |ev| {
        if ev.layer == CROSSHAIR && std::mem::take(&mut me.lock().turned) {
            ev.g.pop_pose();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 热食剩多久() {
        assert_eq!(left(0, 0), None);
        assert_eq!(left(100, 100), None);
        assert_eq!(left(105, 100), Some(["0".into(), "01".into()]));
        assert_eq!(left(100 + 20 * 125, 100), Some(["2".into(), "05".into()]));
    }

    #[test]
    fn 只有这几样写怎么来() {
        assert_eq!(source("kaleidoscope_grilling:onion"), Some("onion"));
        assert_eq!(source("onion"), None);
        assert_eq!(source("kaleidoscope_grilling:grill"), None);
    }
}
