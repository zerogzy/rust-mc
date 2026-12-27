//! 刚完成的进度（openspec 变更 net-scoreboard）。照 `PlayerAdvancements.flushDirty`，只发要弹提示的：
//! 客户端还没有进度界面，整棵树用不上。

use protocol::game::recipes::*;
use protocol::game::types::ItemStack;
use protocol::{CodecError, Component};
use sim::commands::{Frame, Toast};
use sim::item::Slot;
use sim::level::Level;
use std::time::{SystemTime, UNIX_EPOCH};
use world::id::Identifier;

/// 条件只告诉他一个：都完成了，是哪几个他用不上。
const DONE: &str = "done";
const FRAMES: [Frame; 3] = [Frame::Task, Frame::Challenge, Frame::Goal];

pub fn write(list: Vec<Toast>, lv: &Level) -> ClientboundUpdateAdvancements {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let named = |t: Toast| Some((Identifier::try_parse(&t.id)?, t));
    let (progress, added) = list
        .into_iter()
        .filter_map(named)
        .map(|(id, t)| {
            let display = AdvancementDisplay {
                title: Component::literal(t.title),
                description: Component::literal(""),
                icon: t.icon.map_or(ItemStack::EMPTY, |s| crate::stack::write(&s, lv)),
                ty: AdvancementType::ALL[t.frame as usize],
                background: None,
                show_toast: true,
                hidden: false,
            };
            let a = PositionedAdvancement { id, parent: None, display: Some(display), requirements: vec![vec![DONE.into()]], x: 0.0, y: 0.0 };
            ((id, vec![(DONE.to_string(), Some(now))]), a)
        })
        .unzip();
    ClientboundUpdateAdvancements { should_reset: false, added, removed: Vec::new(), progress, show_advancements: true }
}

/// 客户端：这一包要弹哪几条（`ClientAdvancements.update`）。物品交给 `icon` 读。
pub fn read(p: &ClientboundUpdateAdvancements, mut icon: impl FnMut(&ItemStack) -> Result<Slot, CodecError>) -> Result<Vec<Toast>, CodecError> {
    let mut out = Vec::new();
    for a in p.added.iter().filter(|_| p.show_advancements && !p.should_reset) {
        let Some(d) = a.display.as_ref().filter(|d| d.show_toast) else { continue };
        let Some((_, got)) = p.progress.iter().find(|(id, _)| *id == a.id) else { continue };
        let met = |name: &String| got.iter().any(|(n, at)| n == name && at.is_some());
        if a.requirements.iter().all(|any| any.iter().any(met)) {
            let title = super::scoreboard::line(&d.title).to_string();
            out.push(Toast { id: a.id.to_string(), icon: icon(&d.icon)?, title, frame: FRAMES[d.ty as usize] });
        }
    }
    Ok(out)
}
