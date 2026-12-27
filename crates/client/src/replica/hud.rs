//! 记分板、血条、进度提示的副本（openspec 变更 net-scoreboard）。照 `ClientPacketListener.handleAddObjective` 等、
//! `BossHealthOverlay.update`、`ClientAdvancements.update`。转换在 `server/src/sync/scoreboard.rs`、`advancement.rs`。

use super::items::Items;
use protocol::Received;
use protocol::game::recipes::ClientboundUpdateAdvancements;
use protocol::game::scoreboard::{BossEventOperation, ClientboundBossEvent};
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
    /// 收到还没弹的提示，由 `App` 取走。
    pub toasts: Vec<Toast>,
}

impl Hud {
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
            let name = server::chat::text(&b.name);
            self.bars.push(BossBar { id, name, color: b.color as usize, style: b.overlay as usize, value: value(b.progress), max: FULL, visible: true, players: Vec::new() });
            return;
        }
        let Some(k) = self.bars.iter().position(|b| b.id == id) else { return };
        let b = &mut self.bars[k];
        match &e.operation {
            BossEventOperation::Remove => _ = self.bars.remove(k),
            BossEventOperation::UpdateProgress(p) => b.value = value(*p),
            BossEventOperation::UpdateName(n) => b.name = server::chat::text(n),
            BossEventOperation::UpdateStyle(color, overlay) => (b.color, b.style) = (*color as usize, *overlay as usize),
            // 变暗、起雾这些没有画
            BossEventOperation::Add(_) | BossEventOperation::UpdateProperties(_) => {}
        }
    }
}
