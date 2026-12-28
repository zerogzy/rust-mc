//! 记分板、血条、进度提示的副本（openspec 变更 net-scoreboard）。照 `ClientPacketListener.handleAddObjective` 等、
//! `BossHealthOverlay.update`、`ClientAdvancements.update`。转换在 `server/src/sync/scoreboard.rs`、`advancement.rs`。

use super::items::Items;
use protocol::Received;
use protocol::game::recipes::ClientboundUpdateAdvancements;
use protocol::game::scoreboard::{BossBar as Wire, BossEventOperation, ClientboundBossEvent};
use server::sync::{advancement, scoreboard};
use sim::commands::Toast;
use sim::commands::display::BossBar;
use sim::commands::scoreboard::Scoreboard;

/// 包里的进度是 0～1 的小数，血条记的是几分之几。
const FULL: i32 = 1 << 20;

#[derive(Default)]
pub struct Hud {
    pub board: Scoreboard,
    /// 按出现的先后。
    pub bars: Vec<BossBar>,
    /// 哪几条血条让天空变暗（`BossHealthOverlay.shouldDarkenScreen`）。
    darken: Vec<String>,
    /// 变暗了多少，上一刻和这一刻（`GameRenderer.bossOverlayWorldDarkening`）。
    dark: [f32; 2],
    /// 收到还没弹的提示，由 `App` 取走。
    pub toasts: Vec<Toast>,
}

impl Hud {
    /// 走一刻（`GameRenderer.tick`）：20 刻暗下去，80 刻亮回来；世界停着（`runs` = false）时不动。
    pub fn tick(&mut self, runs: bool) {
        if runs {
            let now = self.dark[1];
            let next = if self.darken.is_empty() { now - 0.0125 } else { now + 0.05 };
            self.dark = [now, next.clamp(0.0, 1.0)];
        }
    }

    /// 血条让天空变暗了多少，0～1，帧内插值。
    pub fn darkening(&self, pt: f32) -> f32 {
        self.dark[0] + (self.dark[1] - self.dark[0]) * pt
    }

    fn properties(&mut self, id: &str, flags: u8) {
        self.darken.retain(|b| b != id);
        if flags & Wire::DARKEN != 0 {
            self.darken.push(id.into());
        }
    }

    /// 是这一类的包就收下。
    pub fn packet(&mut self, p: &Received, items: &mut Items) -> bool {
        if let Some(list) = scoreboard::read(p) {
            list.into_iter().for_each(|c| self.board.apply(c));
        } else if let Some(e) = p.get::<ClientboundBossEvent>() {
            self.bar(e);
        } else if let Some(a) = p.get::<ClientboundUpdateAdvancements>() {
            match advancement::read(a, |i| items.read(i)) {
                Ok(list) => self.toasts.extend(list),
                Err(e) => eprintln!("进度的图标读不出来：{e}"),
            }
        } else {
            return false;
        }
        true
    }

    fn bar(&mut self, e: &ClientboundBossEvent) {
        let id = e.id.to_string();
        let value = |p: f32| (p.clamp(0.0, 1.0) * FULL as f32) as i32;
        if let BossEventOperation::Add(b) = &e.operation {
            self.bars.retain(|b| b.id != id);
            self.properties(&id, b.properties);
            let name = server::chat::text(&b.name);
            self.bars.push(BossBar { id, name, color: b.color as usize, style: b.overlay as usize, value: value(b.progress), max: FULL, visible: true, players: Vec::new() });
            return;
        }
        let Some(k) = self.bars.iter().position(|b| b.id == id) else { return };
        let b = &mut self.bars[k];
        match &e.operation {
            BossEventOperation::Remove => {
                self.bars.remove(k);
                self.properties(&id, 0);
            }
            BossEventOperation::UpdateProgress(p) => b.value = value(*p),
            BossEventOperation::UpdateName(n) => b.name = server::chat::text(n),
            BossEventOperation::UpdateStyle(color, overlay) => (b.color, b.style) = (*color as usize, *overlay as usize),
            // 起雾没有画
            BossEventOperation::UpdateProperties(p) => self.properties(&id, *p),
            BossEventOperation::Add(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::game::scoreboard::{BossBarColor, BossBarOverlay};

    /// 有一条要天空变暗的血条：20 刻暗到底；都不要了以后 80 刻亮回来（`GameRenderer.tick`）。
    #[test]
    fn 血条让天空变暗() {
        let mut h = Hud::default();
        let send = |h: &mut Hud, operation| h.bar(&ClientboundBossEvent { id: protocol::Uuid(7), operation });
        let bar = |properties| BossEventOperation::Add(Wire { name: server::chat::component(&sim::text::Text::from("x")), progress: 1.0, color: BossBarColor::Pink, overlay: BossBarOverlay::Progress, properties });
        let run = |h: &mut Hud, n: u32| (0..n).for_each(|_| h.tick(true));
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-4, "变暗了 {a}，应该是 {b}");
        send(&mut h, bar(Wire::MUSIC | Wire::FOG));
        run(&mut h, 5);
        near(h.darkening(1.0), 0.0);
        send(&mut h, BossEventOperation::UpdateProperties(Wire::DARKEN));
        run(&mut h, 10);
        near(h.darkening(1.0), 0.5);
        near(h.darkening(0.5), 0.475);
        h.tick(false);
        near(h.darkening(1.0), 0.5);
        run(&mut h, 30);
        near(h.darkening(0.0), 1.0);
        send(&mut h, BossEventOperation::UpdateProperties(0));
        run(&mut h, 40);
        near(h.darkening(1.0), 0.5);
        send(&mut h, bar(Wire::DARKEN));
        run(&mut h, 2);
        near(h.darkening(1.0), 0.6);
        send(&mut h, BossEventOperation::Remove);
        run(&mut h, 60);
        near(h.darkening(1.0), 0.0);
    }
}
