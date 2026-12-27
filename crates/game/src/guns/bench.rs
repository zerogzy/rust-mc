//! 枪的工作台、打印机，投影仪、夜视仪、电子战背包：界面发来的动作由权威一侧查了再做（openspec 变更 game-mods D5）。

use glam::{DVec3, IVec3};
use sim::tech::projector::{Settings, by_name};
use world::BlockId;

use super::data::{data, def};
use super::stack::{self, Build};
use crate::access::EditWorld;
use crate::inventory::{Inventory, Stack};
use crate::still_valid::REACH;
use crate::{Game, extra, wear};

/// 能不能放上工作台改。
pub fn stands(s: &Stack) -> bool {
    def(s.id).is_some_and(|d| d.gun.is_some() || d.part.is_some()) && stack::build(s).hosts()
}

/// 把东西变成配件的样子再变回来。
pub fn item_of(b: &Build) -> Stack {
    Stack { tag: stack::tag(b), ..Stack::new(b.id, 1) }
}

pub fn find<'a>(b: &'a Build, path: &str) -> Option<&'a Build> {
    path.split('/').filter(|n| !n.is_empty()).try_fold(b, |b, n| b.parts.iter().find(|p| p.name() == n))
}

pub fn category(id: BlockId) -> Option<&'static str> {
    Some(&def(id)?.part.as_ref()?.category)
}

/// 材料写的名字是不是这件东西。
pub fn matches(need: &str, s: &Stack) -> bool {
    match need.strip_prefix('#') {
        Some("forge:ingots/copper") => s.name() == "copper_ingot",
        Some(t) => sim::rules::rules().tag(t).contains(&s.id),
        None => s.name() == need,
    }
}

/// 材料够不够。
pub fn enough(inv: &Inventory, need: &(String, u32)) -> bool {
    inv.items.iter().flatten().filter(|s| matches(&need.0, s)).map(|s| s.count as u32).sum::<u32>() >= need.1
}

/// 这件东西上现在能不能再装一个 `id`：装得上，而且同类的还没装。
pub fn takes(host: &Build, id: BlockId) -> bool {
    def(id).is_some_and(|d| host.fits(d)) && !host.parts.iter().any(|p| category(p.id) == category(id))
}

fn push(held: &mut Stack, path: &str, s: &Stack) {
    let b = (*stack::build(s)).clone();
    stack::change(held, |g| {
        if let Some(h) = g.at_mut(path) {
            h.parts.push(b);
        }
    });
}

impl Game {
    /// 点了一格配件，`at` = 那格里现在装着哪一类：空手是拆下来（`shift` 直接进背包），手上有东西是装上去，或者和装着的对换。
    pub(crate) fn gun_part(&mut self, path: &str, at: Option<&str>, shift: bool) {
        let inv = &mut self.inv;
        let Some(mut held) = inv.selected_stack().filter(stands) else { return };
        let root = stack::build(&held);
        let Some(host) = find(&root, path) else { return };
        let old = at.and_then(|k| host.parts.iter().find(|p| category(p.id) == Some(k))).map(item_of);
        if at.is_some() != old.is_some() {
            return;
        }
        match inv.carried {
            None if old.is_none() => return,
            Some(s) if !takes(host, s.id) || old.is_some() && s.count > 1 => return,
            _ => {}
        }
        if old.is_some() {
            stack::change(&mut held, |g| {
                if let Some(h) = g.at_mut(path) {
                    h.parts.retain(|p| category(p.id) != at);
                }
            });
        }
        let bare = inv.carried.is_none();
        inv.carried = match inv.carried {
            Some(s) => {
                push(&mut held, path, &s);
                s.with(s.count - 1).or(old)
            }
            None => old,
        };
        inv.items[inv.selected] = Some(held);
        if shift && bare && let Some(s) = old {
            inv.carried = None;
            let left = inv.add(s, false);
            inv.carried = s.with(left);
        }
    }

    /// Shift 点背包里的配件：直接装到 `path` 那件东西上。
    pub(crate) fn gun_part_quick(&mut self, from: usize, path: &str) {
        let inv = &mut self.inv;
        let Some(mut held) = inv.selected_stack().filter(stands) else { return };
        let Some(s) = inv.items.get(from).copied().flatten().filter(|_| from != inv.selected) else { return };
        if find(&stack::build(&held), path).is_some_and(|h| takes(h, s.id)) {
            push(&mut held, path, &s);
            inv.items[inv.selected] = Some(held);
            sim::item::take(&mut inv.items[from], 1);
        }
    }

    /// 打印机做好一样：扣材料，给成品，放不下的掉在打印机上面。按住多久由本地算。
    pub(crate) fn gun_print(&mut self, pos: IVec3, recipe: usize, w: &mut impl EditWorld) {
        let Some(p) = data().prints.get(recipe) else { return };
        let near = (pos.as_dvec3() + 0.5).distance(self.player.pos) <= REACH;
        let there = near && world::blocks::reg().block(w.block(pos.x, pos.y, pos.z)).name == "printer";
        if !there || !self.player.alive() || !p.need.iter().all(|n| enough(&self.inv, n)) {
            return;
        }
        for (n, c) in &p.need {
            let mut left = *c;
            for s in &mut self.inv.items {
                if left > 0 && s.is_some_and(|s| matches(n, &s)) {
                    left -= sim::item::take(s, left.min(255) as u8).map_or(0, |s| s.count as u32);
                }
            }
        }
        let mut left = p.count;
        while left > 0 {
            let one = Stack::new(p.id, left.min(Stack::new(p.id, 1).max() as u32) as u8);
            left -= one.count as u32;
            let over = self.inv.add(one, false);
            if let Some(s) = one.with(over) {
                self.drops.spawn_item(pos.as_dvec3() + DVec3::new(0.5, 1.25, 0.5), DVec3::ZERO, s, 10);
            }
        }
    }

    /// 投影仪的设置。投在哪由用投影仪时定，不听界面的。
    pub(crate) fn set_projector(&mut self, off: bool, mut set: Settings) {
        let Some(s) = self.inv.hand(off).as_mut().filter(|s| s.name() == "projector") else { return };
        if set.mb.as_deref().is_some_and(|m| by_name(m).is_none()) {
            return;
        }
        (set.pos, set.mode, set.rot) = (Settings::of(s.tag).pos, set.mode.min(1), set.rot % 4);
        s.tag = set.tag();
    }

    /// NVGToggleHandler：头上的夜视仪放下 / 翻起。
    pub(crate) fn toggle_nvg(&mut self) {
        if let Some(h) = self.inv.armor[3].as_mut().filter(|h| wear::piece(h.id).is_some_and(|p| p.vision > 0)) {
            h.tag ^= 1;
        }
    }

    /// RebBackpackToggleHandler：背上的电子战背包开关。
    pub(crate) fn toggle_reb(&mut self) {
        if let Some(s) = self.inv.extra.slot_mut(extra::BACK).and_then(Option::as_mut).filter(|s| world::warborn::is_reb(sim::item::name(s.id))) {
            s.tag ^= 1;
        }
    }
}
