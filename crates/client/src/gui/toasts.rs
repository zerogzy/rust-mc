//! 右上角弹出的提示：完成了进度（openspec 变更 advancements design.md D8），照原版 26.3
//! `client/gui/components/toasts/{ToastManager,Toast,AdvancementToast}`。弹什么由命令引擎算好（`sim::commands::Toast`）。

use super::Gui;
use super::canvas::Canvas;
use sim::commands::{Frame, Toast};
use std::collections::VecDeque;
use std::time::Instant;

/// `ToastManager.SLOT_COUNT`、`Toast.DEFAULT_WIDTH`、`Toast.SLOT_HEIGHT`
const SLOTS: usize = 5;
const SIZE: [f32; 2] = [160.0, 32.0];
/// 滑进来、滑出去各多少毫秒；完全露出来以后停多久。
const SLIDE: i64 = 600;
const STAY: i64 = 5000;
/// 标题折行的宽；几行时先显示类型多久、淡入淡出多久。
const WRAP: f32 = 125.0;
const KIND_FOR: i64 = 1500;
const FADE: f32 = 300.0;

/// `ToastManager.ToastInstance`
struct Shown {
    toast: Toast,
    slot: usize,
    /// 正在滑进来或停着；false 是在滑出去。
    show: bool,
    /// 这一段滑动从什么时候算起。
    since: i64,
    /// 完全露出来的时刻。
    full_at: i64,
    /// 完全露出来多久了。
    full: i64,
    /// 露出来几成。
    portion: f32,
}

pub struct Toasts {
    start: Option<Instant>,
    shown: Vec<Shown>,
    queued: VecDeque<Toast>,
    /// 设置里的通知显示时间（几倍 [`STAY`]）。
    time: f32,
}

impl Default for Toasts {
    fn default() -> Self {
        Self { start: None, shown: Vec::new(), queued: VecDeque::new(), time: 1.0 }
    }
}

impl Toasts {
    pub fn add(&mut self, list: Vec<Toast>) {
        self.queued.extend(list);
    }

    pub fn clear(&mut self) {
        (self.shown, self.queued) = Default::default();
    }

    /// 每帧一次；返回要响的声音。`time` = 设置里的通知显示时间。
    pub fn update(&mut self, time: f32) -> Vec<&'static str> {
        self.time = time;
        if self.shown.is_empty() && self.queued.is_empty() {
            return Vec::new();
        }
        let now = self.start.get_or_insert_with(Instant::now).elapsed().as_millis() as i64;
        self.step(now)
    }

    /// `ToastManager.update`
    fn step(&mut self, now: i64) -> Vec<&'static str> {
        let mut sounds = Vec::new();
        self.shown.retain_mut(|s| {
            let was = s.show;
            let first = s.since < 0;
            if first {
                (s.since, s.show) = (now, true);
            }
            if s.show && now - s.since <= SLIDE {
                s.full_at = now;
            }
            s.full = now - s.full_at;
            let k = ((now - s.since) as f32 / SLIDE as f32).clamp(0.0, 1.0);
            s.portion = if s.show { k * k } else { 1.0 - k * k };
            let want = (s.full as f64) < STAY as f64 * self.time as f64;
            if want != s.show {
                s.since = now - ((1.0 - s.portion) * SLIDE as f32) as i64;
                s.show = want;
            }
            if (first || s.show != was) && sounds.is_empty() {
                sounds.push(if s.show { "ui.toast.in" } else { "ui.toast.out" });
            }
            s.show || now - s.since <= SLIDE
        });
        let mut challenge = false;
        while let Some(slot) = (0..SLOTS).find(|i| self.shown.iter().all(|s| s.slot != *i)) {
            let Some(toast) = self.queued.pop_front() else { break };
            challenge |= toast.frame == Frame::Challenge;
            self.shown.push(Shown { toast, slot, show: false, since: -1, full_at: -1, full: 0, portion: 0.0 });
        }
        if challenge {
            sounds.push("ui.toast.challenge_complete");
        }
        sounds
    }
}

impl Gui {
    pub fn draw_toasts(&mut self, cv: &mut Canvas) {
        let toasts = std::mem::take(&mut self.toasts);
        for s in &toasts.shown {
            let (x, y) = (self.size.0 - SIZE[0] * s.portion, s.slot as f32 * SIZE[1]);
            self.toast(cv, s, x, y);
        }
        self.toasts = toasts;
    }

    /// `AdvancementToast.extractRenderState`
    fn toast(&mut self, cv: &mut Canvas, s: &Shown, x: f32, y: f32) {
        if let Some(r) = self.sprite("toast/advancement") {
            cv.blit(r, x, y, SIZE[0], SIZE[1]);
        }
        let color = if s.toast.frame == Frame::Challenge { 0xFF_88FF } else { 0xFF_FF00 };
        let kind = self.tr(&format!("advancements.toast.{}", s.toast.frame.name()));
        let (title, base) = self.shown(&s.toast.title);
        let lines = self.wrap_coded(&title, WRAP);
        let x0 = x + 30.0;
        if let [line] = lines.as_slice() {
            self.text(cv, &kind, x0, y + 7.0, 0xFF00_0000 | color, false);
            self.coded(cv, line, x0, y + 18.0, base, false);
        } else if s.full < KIND_FOR {
            let a = (((KIND_FOR - s.full) as f32 / FADE).clamp(0.0, 1.0) * 255.0) as u32;
            self.text(cv, &kind, x0, y + 11.0, a << 24 | color, false);
        } else {
            let a = (((s.full - KIND_FOR) as f32 / FADE).clamp(0.0, 1.0) * 252.0) as u32;
            let top = y + SIZE[1] / 2.0 - (lines.len() * 9 / 2) as f32;
            for (i, line) in lines.iter().enumerate() {
                self.coded(cv, line, x0, top + i as f32 * 9.0, a << 24 | (base & 0xFF_FFFF), false);
            }
        }
        if let Some(icon) = s.toast.icon.clone() {
            // fakeItem 不画数量
            self.item(cv, sim::item::Stack { count: 1, ..icon }, x + 8.0, y + 8.0, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toast(frame: Frame) -> Toast {
        Toast { id: String::new(), icon: None, title: "x".into(), frame }
    }

    /// 能力 advancements / 完成时 / 右上角的提示：600 毫秒滑出来（进度取平方），停 5 秒，再 600 毫秒收回去
    #[test]
    fn slides_in_stays_and_slides_out() {
        let mut t = Toasts::default();
        t.add(vec![toast(Frame::Task)]);
        assert!(t.step(0).is_empty(), "排队的这一帧刚放上来，还没动");
        assert_eq!(t.step(1000), ["ui.toast.in"]);
        assert_eq!(t.shown[0].portion, 0.0);
        t.step(1300);
        assert_eq!(t.shown[0].portion, 0.25);
        t.step(1600);
        assert_eq!((t.shown[0].portion, t.shown[0].full), (1.0, 0));
        assert!(t.step(6599).is_empty());
        assert_eq!(t.step(6600), ["ui.toast.out"]);
        t.step(6900);
        assert_eq!(t.shown[0].portion, 0.75);
        t.step(7201);
        assert!(t.shown.is_empty(), "收回去以后没了");
    }

    /// 设置里的显示时间（`notificationDisplayTime`）：停留按倍数变，滑进滑出还是 600 毫秒
    #[test]
    fn display_time_stretches_the_stay() {
        for (time, stay) in [(0.5, 2500), (2.0, 10000)] {
            let mut t = Toasts { time, ..Toasts::default() };
            t.add(vec![toast(Frame::Task)]);
            t.step(0);
            t.step(1000);
            t.step(1600);
            assert!(t.step(1600 + stay - 1).is_empty(), "{time} 倍：还停着");
            assert_eq!(t.step(1600 + stay), ["ui.toast.out"], "{time} 倍");
        }
    }

    /// 一次最多 5 条，多的等前面的收回去；挑战完成多响一声，几条一起来也只响一次
    #[test]
    fn five_at_a_time() {
        let mut t = Toasts::default();
        t.add((0..7).map(|_| toast(Frame::Challenge)).collect());
        assert_eq!(t.step(0), ["ui.toast.challenge_complete"]);
        assert_eq!(t.shown.iter().map(|s| s.slot).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        assert_eq!(t.queued.len(), 2);
        assert_eq!(t.step(10), ["ui.toast.in"]);
        t.step(610);
        t.step(5610);
        assert_eq!(t.step(6211), ["ui.toast.challenge_complete"]);
        assert_eq!((t.shown.len(), t.queued.len()), (2, 0));
    }
}
