//! 背包、创造物品栏右边的状态效果：图标、名字、还剩多久（26.3 `EffectsInInventory`）。

use super::Gui;
use super::canvas::Canvas;
use sim::effect::color;
use sim::vitals::Effect;

/// 一格多大；窄得放不下字时只有这么宽。
const SQUARE: f32 = 32.0;
const TEXT_X: f32 = 32.0;
const PAD: f32 = 7.0;
/// 命令能写的最长时间（100 万秒）。`/effect give … infinite` 给的是 i32::MAX 刻，照样往下数，比这个长的都写成 ∞。
const LONGEST: i32 = 20_000_000;

pub struct Row {
    effect: Effect,
    /// 全名和时间，提示框里写。
    name: String,
    time: String,
    /// 画出来的名字；窄的时候没有。
    shown: Option<String>,
    r: [f32; 4],
    /// 鼠标停在上面要不要提示。
    compact: bool,
}

/// 窗口右边放不放得下（`canSeeEffects`）；`x` 是窗口右边再过 2 像素。
pub fn fits(x: f32, width: f32) -> bool {
    width - x >= SQUARE
}

/// 时:分:秒，不到一小时没有时（`StringUtil.formatTickDuration`）。
fn duration(ticks: i32, rate: f32) -> String {
    if ticks > LONGEST {
        return "∞".into();
    }
    let s = (ticks as f32 / rate).floor() as i32;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h:02}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

/// 一行放不下的砍掉后面，接「...」（`ComponentRenderUtils.clipText`）。
fn clip(gui: &mut Gui, s: &str, width: f32) -> String {
    let mut s = s.to_owned();
    while !s.is_empty() && gui.text_width(&format!("{s}...")) > width {
        s.pop();
    }
    s + "..."
}

/// 摆好每一格。`top` 是窗口的上边，`rate` 是每秒几刻。
pub fn rows(gui: &mut Gui, effects: &[(Effect, i32, u8)], x: f32, top: f32, rate: f32) -> Vec<Row> {
    let room = gui.size.0 - x;
    if effects.is_empty() || !fits(x, gui.size.0) {
        return Vec::new();
    }
    let most = if room >= 120.0 { room - PAD } else { SQUARE };
    let step = if effects.len() > 5 { (132 / (effects.len() - 1)) as f32 } else { 33.0 };
    // 快没的在前；都超过 32147 刻的不比时间，按颜色（MobEffectInstance.compareTo）
    let mut sorted = effects.to_vec();
    sorted.sort_by_key(|&(e, left, _)| (left.min(32148), color(e).unwrap_or(0)));
    let mut out = Vec::new();
    for (i, (effect, left, level)) in sorted.into_iter().enumerate() {
        let mut name = gui.tr(&effect.key());
        if (1..=9).contains(&level) {
            name = format!("{name} {}", gui.tr(&format!("enchantment.level.{}", level + 1)));
        }
        let time = duration(left, rate);
        let wide = TEXT_X + gui.text_width(&name).max(gui.text_width(&time)) + PAD;
        let w = most.min(wide);
        let text = w - TEXT_X - PAD;
        let (shown, compact) = match text > 0.0 {
            false => (None, true),
            true if gui.text_width(&name) > text => (Some(clip(gui, &name, text)), true),
            true => (Some(name.clone()), false),
        };
        out.push(Row { effect, name, time, shown, r: [x, top + step * i as f32, w, step], compact });
    }
    out
}

/// 最右边到哪。
pub fn right(rows: &[Row]) -> Option<f32> {
    rows.iter().map(|r| r.r[0] + r.r[2]).reduce(f32::max)
}

pub fn draw(gui: &mut Gui, cv: &mut Canvas, rows: &[Row]) {
    for row in rows {
        let [x, y, w, _] = row.r;
        if let Some(r) = gui.sprite("container/inventory/effect_background") {
            cv.nine_slice(r, x, y, w, 32.0, [4.0; 4], 0xFFFF_FFFF, false);
        }
        if let Some(t) = &row.shown {
            gui.text(cv, t, x + TEXT_X, y + 7.0, 0xFFFF_FFFF, true);
            gui.text(cv, &row.time, x + TEXT_X, y + 16.0, 0xFF80_8080, true);
        }
        if let Some(r) = gui.tex(&row.effect.icon()) {
            cv.blit(r, x + 7.0, y + 7.0, 18.0, 18.0);
        }
    }
}

/// 名字没写全的，鼠标停在上面时的提示。
pub fn tip(rows: &[Row], (mx, my): (f32, f32)) -> Option<[(String, u32); 2]> {
    let hit = |r: &&Row| r.compact && mx >= r.r[0] && mx <= r.r[0] + r.r[2] && my >= r.r[1] && my <= r.r[1] + r.r[3];
    rows.iter().rfind(hit).map(|r| [(r.name.clone(), 0xFFFF_FFFF), (r.time.clone(), 0xFFFF_FFFF)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gui(width: f32) -> Gui {
        let mut g = Gui::new(None, None, "en_us");
        g.size = (width, 240.0);
        g
    }

    // player-state / 物品栏旁边的效果 / 时间
    #[test]
    fn durations() {
        for (ticks, want) in [(0, "00:00"), (20 * 59, "00:59"), (20 * 60 * 8, "08:00"), (20 * 3600 * 2 + 20 * 65, "02:01:05"), (LONGEST, "277:46:40"), (i32::MAX, "∞"), (i32::MAX - 72_000, "∞")] {
            assert_eq!(duration(ticks, 20.0), want);
        }
        assert_eq!(duration(400, 40.0), "00:10", "时间跟着刻速");
    }

    // player-state / 物品栏旁边的效果 / 摆法
    #[test]
    fn layout() {
        let list = [(Effect::Speed, 2000, 1), (Effect::Poison, 100, 0)];
        let mut g = gui(1000.0);
        let r = rows(&mut g, &list, 300.0, 50.0, 20.0);
        assert_eq!(r.iter().map(|r| r.effect).collect::<Vec<_>>(), [Effect::Poison, Effect::Speed], "快没的在前");
        assert_eq!((r[0].r[1], r[1].r[1]), (50.0, 83.0));
        assert!(r.iter().all(|r| !r.compact && r.shown.as_deref() == Some(r.name.as_str())));
        assert_eq!(r[0].r[2], 32.0 + g.text_width(&r[0].name) + 7.0, "宽度照字");
        assert!(r[1].name.ends_with(" enchantment.level.2"), "二级写出来：{}", r[1].name);
        assert!(tip(&r, (310.0, 60.0)).is_none());

        // 窄的只有图标，停上去才有字
        let r = rows(&mut gui(400.0), &list, 300.0, 50.0, 20.0);
        assert!(r.iter().all(|r| r.r[2] == 32.0 && r.shown.is_none()));
        assert_eq!(tip(&r, (310.0, 60.0)).unwrap()[1].0, "00:05");
        assert!(tip(&r, (340.0, 60.0)).is_none());

        assert!(rows(&mut gui(331.0), &list, 300.0, 50.0, 20.0).is_empty(), "连图标都放不下就不画");

        // 多于 5 个时挤在一起，最后一个不超过第 5 个的位置
        let many: Vec<_> = Effect::ALL[..12].iter().map(|e| (e.0, 100, 0)).collect();
        let r = rows(&mut gui(1000.0), &many, 300.0, 0.0, 20.0);
        assert_eq!(r[11].r[1], 132.0);
    }
}
