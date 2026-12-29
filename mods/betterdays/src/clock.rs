//! 躺在床上时屏幕角上的大钟。
//!
//! 照抄 BetterDays 3.3.6.3（提交 6e1cfc5）betterdays/client/gui/SleepGui.java、client/gui/ScreenAlignment.java、
//! event/ClientEventListener.java、config/ConfigHandler.java 的 `Client`
//! 改动：
//! - `preventClockWobble` 不写：这里的钟按时刻直接选图，本来就不晃。
//! - `blacklistDimensions` 不写：它管的是天空的插值，没做（见 better-days-mod 的 debt.md）。

use modapi::client::GuiGraphics;
use modapi::client::event::{ClientEvents, ScreenRenderPost};
use modapi::{ConfigEnum, ConfigSpec, ConfigType, ConfigValue, Prio, Registrar, Stack};

/// 原版 `InBedChatScreen`。
const BED_SCREEN: &str = "minecraft:in_bed_chat";

/// 钟放在屏幕哪里。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenAlignment {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    CenterCenter,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}
use ScreenAlignment::*;

impl ConfigEnum for ScreenAlignment {
    const VALUES: &'static [Self] = &[TopLeft, TopCenter, TopRight, CenterLeft, CenterCenter, CenterRight, BottomLeft, BottomCenter, BottomRight];
    fn name(self) -> &'static str {
        match self {
            TopLeft => "TOP_LEFT",
            TopCenter => "TOP_CENTER",
            TopRight => "TOP_RIGHT",
            CenterLeft => "CENTER_LEFT",
            CenterCenter => "CENTER_CENTER",
            CenterRight => "CENTER_RIGHT",
            BottomLeft => "BOTTOM_LEFT",
            BottomCenter => "BOTTOM_CENTER",
            BottomRight => "BOTTOM_RIGHT",
        }
    }
}

/// `enabled` 是 `clockEnabled()` 看的两项：`enableSleepFeature`、`displayBedClock`。
pub fn register(r: &mut Registrar, enabled: [ConfigValue<bool>; 2]) {
    let mut b = ConfigSpec::builder();
    // 原件先 push 再 comment，分类的说明落在第一项头上
    b.push("gui");
    b.comment("This section defines settings for visual elements in the client.");
    let alignment = b.comment("Sets the screen alignment of the bed clock.").define_enum("clockAlignment", TopRight);
    let scale = b.comment("Sets the scale of the bed clock.").define_in_range("clockScale", 64, 1, i32::MAX);
    let margin = b.comment("Sets the distance between the clock and the edge of the screen.\nUnused if clockAlignment is CENTER_CENTER.").define_in_range("clockMargin", 16, 0, i32::MAX);
    b.pop();
    r.register_config(ConfigType::Client, b);
    // `ClientEventListener.onGuiEvent`
    r.on_client::<ScreenRenderPost>(Prio::Normal, move |e| {
        if e.screen.id == BED_SCREEN && enabled.iter().all(|c| *c.get()) {
            let scale = *scale.get();
            let at = place([e.screen.width, e.screen.height], scale, *margin.get(), *alignment.get());
            render_clock(e.g, at, scale);
        }
    });
}

/// `SleepGui.renderSleepInterface`：钟的左上角。
fn place([width, height]: [i32; 2], scale: i32, margin: i32, at: ScreenAlignment) -> [f32; 2] {
    let x = match at {
        TopLeft | CenterLeft | BottomLeft => margin,
        TopCenter | CenterCenter | BottomCenter => width / 2 - scale / 2,
        TopRight | CenterRight | BottomRight => width.wrapping_sub(scale).wrapping_sub(margin),
    };
    let y = match at {
        TopLeft | TopCenter | TopRight => margin,
        CenterLeft | CenterCenter | CenterRight => height / 2 - scale / 2,
        BottomLeft | BottomCenter | BottomRight => height.wrapping_sub(scale).wrapping_sub(margin),
    };
    [x as f32, y as f32]
}

/// `SleepGui.renderClock`
fn render_clock(g: &mut dyn GuiGraphics, [x, y]: [f32; 2], scale: i32) {
    let Some(clock) = Stack::named("clock", 1) else { return };
    let scale = scale as f32 / 16.0;
    g.push_pose();
    g.pose_translate(x, y);
    g.pose_scale(scale, scale);
    g.item(&clock, 0, 0);
    g.pop_pose();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_places() {
        let at = |a| place([427, 240], 64, 16, a);
        assert_eq!([TopLeft, TopCenter, TopRight].map(at), [[16.0, 16.0], [181.0, 16.0], [347.0, 16.0]]);
        assert_eq!([CenterLeft, CenterCenter, CenterRight].map(at), [[16.0, 88.0], [181.0, 88.0], [347.0, 88.0]]);
        assert_eq!([BottomLeft, BottomCenter, BottomRight].map(at), [[16.0, 160.0], [181.0, 160.0], [347.0, 160.0]]);
    }
}
