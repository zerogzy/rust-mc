//! 戴着的指南针、时钟、地图直接显示在屏幕左上角（本项目加的，Curios 没有）。

use crate::CHARM;
use modapi::Stack;
use modapi::client::{ClientLevel, GuiGraphics, LocalPlayer};

/// 地图的边长。
const MAP: i32 = 64;
/// 从这里往下排，让开第一行的帧率。
const TOP: i32 = 14;
const WHITE: u32 = u32::MAX;

pub fn draw(g: &mut dyn GuiGraphics, p: &dyn LocalPlayer) {
    let (Some(slots), Some(level)) = (p.extra_slots(), p.level()) else { return };
    if p.is_spectator() {
        return;
    }
    let charms = slots.table().slots().iter().zip(slots.slots.iter().zip(&slots.hidden)).filter(|(at, (_, hidden))| at.id.as_str() == CHARM && !**hidden);
    let mut y = TOP;
    for s in charms.filter_map(|(_, (s, _))| *s) {
        y += match s.name() {
            "filled_map" => map(g, p, level, &s, y),
            _ => line(g, p, level, &s, y),
        };
    }
}

/// 一张地图和自己的箭头，返回占多高；没有这张图不占。
fn map(g: &mut dyn GuiGraphics, p: &dyn LocalPlayer, level: &dyn ClientLevel, s: &Stack, y: i32) -> i32 {
    let Some(m) = level.map_data(s.tag) else { return 0 };
    g.fill(3, y, MAP + 7, y + MAP + 4, 0xFF5B_4632);
    g.fill(4, y + 1, MAP + 6, y + MAP + 3, 0xFFD6_BE96);
    g.map(s.tag, m, 5, y + 2, MAP, Some(p.position()));
    MAP + 7
}

/// 图标加一行字。
fn line(g: &mut dyn GuiGraphics, p: &dyn LocalPlayer, level: &dyn ClientLevel, s: &Stack, y: i32) -> i32 {
    let t = if s.name() == "compass" {
        let (pos, yaw) = p.position();
        let far = (pos - level.shared_spawn_pos()).with_y(0.0).length();
        let dirs = g.translate("curios.dirs", &[]);
        g.translate("curios.home", &[dirs.split(',').nth(facing(yaw)).unwrap_or(""), &format!("{far:.0}")])
    } else {
        let (day, h, m) = clock(level.day_time());
        g.translate("curios.day", &[&day.to_string(), &format!("{h:02}:{m:02}")])
    };
    let w = g.text_width(&t);
    g.fill(3, y, w + 27, y + 18, 0x6010_1010);
    g.item(s, 4, y + 1);
    g.text(&t, 23, y + 5, WHITE, true);
    20
}

/// 八个方向里的第几个，从南开始顺时针。
fn facing(yaw: f32) -> usize {
    ((yaw + 22.5).rem_euclid(360.0) / 45.0) as usize % 8
}

/// 第几天、几点、几分。第 0 刻是早上 6 点，一天从半夜算起。
fn clock(time: f64) -> (i64, u32, u32) {
    let t = time + 6000.0;
    let m = (t.rem_euclid(24000.0) * 0.06) as u32;
    ((t / 24000.0).floor() as i64 + 1, m / 60, m % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_starts_at_midnight() {
        assert_eq!(clock(0.0), (1, 6, 0));
        assert_eq!(clock(17999.0), (1, 23, 59));
        assert_eq!(clock(18000.0), (2, 0, 0));
        assert_eq!(clock(12500.0), (1, 18, 30));
    }

    #[test]
    fn eight_directions() {
        assert_eq!([0.0, 45.0, 90.0, 180.0, -90.0, -20.0, 337.4].map(facing), [0, 1, 2, 4, 6, 0, 7]);
    }
}
