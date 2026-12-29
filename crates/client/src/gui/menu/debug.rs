//! F3 + F6 的界面（26.3 `DebugOptionsScreen`）：每一项关掉、按了 F3 才显示、常显。

use super::pages::B;
use super::*;
use crate::f3::{self, Entries, Profile, Status};

const WHITE: u32 = 0xFFFF_FFFF;
/// 一行多宽、多高。
const ROW: f32 = 350.0;
const HEIGHT: f32 = 20.0;

impl Menu {
    /// 在世界里直接打开这一页，Esc 回到游戏。
    pub fn debug_options() -> Menu {
        let mut m = Menu::pause();
        m.pages = vec![(Page::Debug, 0.0)];
        m.debug_search = Edit::new("", 32);
        m.focus = Some(Do::Field(Field::DebugSearch));
        m
    }

    pub(super) fn debug_page(&self, b: &mut B, e: &Entries) {
        let (tr, cx) = (b.tr, (b.w / 2.0).floor());
        // 页眉 61 高：标题和搜索框一行，下面隔 8 是一句提醒，整块居中
        let left = cx - ROW / 2.0;
        b.text(tr("debug.options.title"), cx, 18.0, WHITE, Align::Center);
        b.add(Do::Field(Field::DebugSearch), Kind::Edit(Field::DebugSearch), tr("debug.options.search"), left + ROW - 116.0, 12.0, 116.0, 20.0);
        b.text(tr("debug.options.warning"), cx, 40.0, 0xFFDF_5050, Align::Center);

        let (y, total) = (b.h - 27.0, 120.0 * 2.0 + 110.0 + 60.0 + 4.0 * 3.0);
        let mut x = (cx - total / 2.0).floor();
        for (p, k) in [(Profile::Default, "debug.options.profile.default"), (Profile::Performance, "debug.options.profile.performance")] {
            b.button(Do::DebugProfile(p), k, x, y, 120.0).active = !e.uses(p);
            x += 124.0;
        }
        b.opt(Opt::DebugGuiScale, x, y, 110.0);
        b.button(Do::Back, "gui.done", x + 114.0, y, 60.0);

        b.begin_list(61.0, 33.0, ROW, 10.0);
        let mut y = 63.0;
        let find = self.debug_search.text();
        for (render, title) in [(false, "debug.options.category.text"), (true, "debug.options.category.renderer")] {
            let mut rows = f3::ENTRIES.into_iter().filter(|id| f3::renders(id) == render && id.contains(&find)).peekable();
            if rows.peek().is_none() {
                continue;
            }
            b.text(format!("§l§n{}", tr(title)), cx, y + 4.0, WHITE, Align::Center);
            y += HEIGHT;
            for id in rows {
                b.text(id.into(), left + 2.0, y + 5.0, WHITE, Align::Left);
                let now = e.status(id);
                let mut x = left + ROW - 2.0 - 180.0;
                for (s, k, color) in [(Status::Never, "options.off", 0xFFFF_FFFF), (Status::Overlay, "debug.entry.overlay", 0xFFFF_FF55), (Status::Always, "debug.entry.always", 0xFFDF_5050)] {
                    let wd = b.add(Do::DebugEntry(id, s), Kind::Button, tr(k), x, y, 60.0, 16.0);
                    (wd.active, wd.ink) = (s != now, Some(if s == now { color } else { 0xFFBA_BABA }));
                    x += 60.0;
                }
                y += HEIGHT;
            }
        }
        b.end_list(y);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::setup;
    use super::*;

    // debug-overlay / 选哪些项 / 三个按钮
    // debug-overlay / 选哪些项 / 搜索
    #[test]
    fn picks_entries() {
        let (mut g, o, _) = setup();
        g.f3 = Entries::load(None);
        let mut m = Menu::debug_options();
        m.layout(&mut g, &o);
        let active = |m: &Menu, id: Do| m.widgets.iter().find(|w| w.id == id).map(|w| w.active);
        let biome = |s| Do::DebugEntry("biome", s);
        assert_eq!([Status::Never, Status::Overlay, Status::Always].map(|s| active(&m, biome(s))), [Some(false), Some(true), Some(true)], "群系一开始是关的");
        assert_eq!(active(&m, Do::DebugProfile(Profile::Default)), Some(false), "用着默认的一套");
        let inks: Vec<_> = m.widgets.iter().filter(|w| matches!(w.id, Do::DebugEntry("biome" | "fps", _))).map(|w| w.ink.unwrap()).collect();
        assert_eq!(inks, [0xFFFF_FFFF, 0xFFBA_BABA, 0xFFBA_BABA, 0xFFBA_BABA, 0xFFFF_FF55, 0xFFBA_BABA], "现在的那个有颜色，别的灰");
        assert!(m.widgets.iter().filter(|w| w.kind == Kind::Button).all(|w| !w.label.contains('§')), "按钮上的字不认 § 码");

        m.activate(&mut g, &mut Options::default(), biome(Status::Overlay), false);
        m.layout(&mut g, &o);
        assert_eq!(g.f3.status("biome"), Status::Overlay);
        assert_eq!(active(&m, biome(Status::Overlay)), Some(false));
        assert_eq!(active(&m, Do::DebugProfile(Profile::Default)), Some(true), "改过以后可以换回默认");

        m.activate(&mut g, &mut Options::default(), Do::DebugProfile(Profile::Performance), false);
        assert_eq!((g.f3.status("fps"), g.f3.status("biome")), (Status::Always, Status::Never));

        m.debug_search = Edit::new("looking", 32);
        m.layout(&mut g, &o);
        let mut shown: Vec<_> = m.widgets.iter().filter_map(|w| if let Do::DebugEntry(id, _) = w.id { Some(id) } else { None }).collect();
        shown.dedup();
        assert_eq!(shown, ["looking_at_block_state", "looking_at_fluid_state"]);
    }
}
