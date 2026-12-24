// 照抄 AppleSkin 3.0.10+mc26.3 squeek/appleskin/client/TooltipOverlayHandler.class 及内部类 FoodTooltip、FoodTooltipRenderer、
// FoodOutline（javap 反汇编）
// 改动：数据（FoodTooltip）和画法（FoodTooltipRenderer）合成一个组件（mod-client-ui D6 没有工厂注册）；
//       TooltipOverlayEvent.Pre / Render（给别的模组取消用）不发，当作没有被取消；
//       改过的食物属性和默认的一样（还没有改食物属性的事件），所以 FoodOutline 恒为 NORMAL、不画外框，"默认值"那层就是同一个数；
//       超过 10 个图标时的 "x<n>" 文字原件缩到 0.75 倍画，画图接口还没有缩放，按原大画在 (x + 1, y + 1)（记 debt）。

use crate::config::{SHOW_FOOD_VALUES_IN_TOOLTIP, SHOW_FOOD_VALUES_IN_TOOLTIP_ALWAYS};
use crate::food::{self, Queried};
use crate::hud::{FoodType, MOD_ICONS, food_texture};
use modapi::client::{ClientTooltipComponent, GatherTooltip, GuiGraphics, white};

/// 原件 `-5592406`（0xFFAAAAAA）。
const TEXT_COLOR: u32 = 0xFFAA_AAAA;

/// `TooltipOverlayHandler.gatherTooltips`：该显示、是食物、饥饿图标数大于 0 时追加组件。
pub fn gather(ev: &mut GatherTooltip) {
    if !should_show_tooltip(ev.shift) {
        return;
    }
    let Some(q) = food::query(Some(ev.stack)) else { return };
    let t = FoodTooltip::new(q);
    if t.hunger_bars > 0 {
        ev.add(Box::new(t));
    }
}

/// `shouldShowTooltip`（物品非空、`isFood` 由调用方的 query 判断）：按着 Shift 而且开了提示框显示，或者开了总是显示。
fn should_show_tooltip(shift: bool) -> bool {
    (SHOW_FOOD_VALUES_IN_TOOLTIP && shift) || SHOW_FOOD_VALUES_IN_TOOLTIP_ALWAYS
}

/// `FoodTooltip` + `FoodTooltipRenderer`。
pub struct FoodTooltip {
    q: Queried,
    hunger_bars: i32,
    hunger_bars_text: Option<String>,
    saturation_bars: i32,
    saturation_bars_text: Option<String>,
}

impl FoodTooltip {
    /// `FoodTooltip.<init>`：图标数 = ⌈|值| ÷ 2⌉；饥饿超过 10 个、饱和度超过 10 个或为 0 时只画一个、旁边写 "x<带符号的个数>"。
    fn new(q: Queried) -> Self {
        let hunger = q.nutrition;
        let sat = q.saturation;
        let mut hunger_bars = (hunger.abs() as f32 / 2.0).ceil() as i32;
        let mut hunger_bars_text = None;
        if hunger_bars > 10 {
            hunger_bars_text = Some(format!("x{}", if hunger < 0 { -1 } else { 1 } * hunger_bars));
            hunger_bars = 1;
        }
        let mut saturation_bars = (sat.abs() / 2.0).ceil() as i32;
        let mut saturation_bars_text = None;
        if saturation_bars > 10 || saturation_bars == 0 {
            saturation_bars_text = Some(format!("x{}", if sat < 0.0 { -1 } else { 1 } * saturation_bars));
            saturation_bars = 1;
        }
        Self { q, hunger_bars, hunger_bars_text, saturation_bars, saturation_bars_text }
    }
}

impl ClientTooltipComponent for FoodTooltip {
    fn height(&self) -> i32 {
        20
    }

    fn width(&self, g: &mut dyn GuiGraphics) -> i32 {
        let mut hunger = self.hunger_bars * 9;
        if let Some(t) = &self.hunger_bars_text {
            hunger += g.text_width(t);
        }
        let mut sat = self.saturation_bars * 7;
        if let Some(t) = &self.saturation_bars_text {
            sat += g.text_width(t);
        }
        hunger.max(sat) + 2
    }

    /// `FoodTooltipRenderer.extractImage`。
    fn render(&self, g: &mut dyn GuiGraphics, x: i32, y: i32) {
        // 原件画的时候再查一次 shouldShowTooltip（Shift 可能松开了）；画图接口拿不到 Shift，按没按着算
        // （默认配置"总是显示"为真，结果一样）
        if !should_show_tooltip(false) {
            return;
        }
        let (default_hunger, modified_hunger) = (self.q.nutrition, self.q.nutrition);
        let rotten = food::is_rotten(&self.q);
        // 第一行：饥饿，从右往左
        let mut ox = x + (self.hunger_bars - 1) * 9;
        let mut i = 0;
        while i < self.hunger_bars * 2 {
            g.blit_sprite("minecraft:hud/food_empty", ox, y, 9, 9, 0xFFFF_FFFF);
            // FoodOutline.get(modified, default, i) 恒为 NORMAL：不画外框
            let half = default_hunger - 1 == i;
            g.blit_sprite(food_texture(rotten, if half { FoodType::Half } else { FoodType::Full }), ox, y, 9, 9, white(0.25));
            if modified_hunger > i {
                let half = modified_hunger - 1 == i;
                g.blit_sprite(food_texture(rotten, if half { FoodType::Half } else { FoodType::Full }), ox, y, 9, 9, 0xFFFF_FFFF);
            }
            ox -= 9;
            i += 2;
        }
        if let Some(t) = &self.hunger_bars_text {
            ox += 18;
            g.text(t, ox + 1, y + 1, TEXT_COLOR, true);
        }
        // 第二行：饱和度，从右往左
        let y = y + 10;
        let sat = self.q.saturation;
        let abs = sat.abs();
        let mut ox = x + (self.saturation_bars - 1) * 7;
        let mut i = 0;
        while i < self.saturation_bars * 2 {
            let e = (abs - i as f32) / 2.0;
            let color = if abs <= i as f32 { white(0.5) } else { 0xFFFF_FFFF };
            let u = if e >= 1.0 {
                21.0
            } else if e as f64 > 0.5 {
                14.0
            } else if e as f64 > 0.25 {
                7.0
            } else if e > 0.0 {
                0.0
            } else {
                28.0
            };
            let v = if sat >= 0.0 { 27.0 } else { 34.0 };
            g.blit(MOD_ICONS, ox, y, u, v, 7, 7, 256, 256, color);
            ox -= 7;
            i += 2;
        }
        if let Some(t) = &self.saturation_bars_text {
            ox += 14;
            g.text(t, ox + 1, y, TEXT_COLOR, true);
        }
    }
}
