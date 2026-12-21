//! 家具工作台、邮箱、邮筒、包裹。

use crate::item::{Slot, Stack, title_id, title_text};
use crate::level::{Kind, Level, kind};
use crate::place::*;
use crate::rules::{Bench, rules};
use glam::{DVec3, IVec3};
use std::collections::HashMap;
use world::BlockId;
use world::blocks::opposite;

/// 一个邮箱最多排队多少个包裹；名字、附言最多几个字。
const QUEUE: usize = 32;
pub const NAME: usize = 32;
pub const NOTE: usize = 1024;

/// 按顺序从手头的材料里扣；返回每种够不够和总共用掉的。
pub fn consumed(b: &Bench, have: &HashMap<BlockId, u32>) -> (Vec<bool>, HashMap<BlockId, u32>) {
    let mut used: HashMap<BlockId, u32> = HashMap::new();
    let ok = b
        .need
        .iter()
        .map(|(ids, n)| {
            let mut left = *n as u32;
            for i in ids {
                let u = used.entry(*i).or_default();
                let k = (have.get(i).copied().unwrap_or(0) - *u).min(left);
                *u += k;
                left -= k;
            }
            left == 0
        })
        .collect();
    (ok, used)
}

impl Edits<'_> {
    /// 工作台能用的格子：自己的，再加上四周的箱子。
    fn supplies(&self, p: IVec3) -> Vec<(IVec3, usize)> {
        let mut v: Vec<(IVec3, usize)> = (0..12).map(|i| (p, i)).collect();
        if !self.lv.wired(p).is_some_and(|h| h.alone) {
            for d in HORIZONTAL {
                let q = p + vec(d);
                if self.is_container(q) && kind(self.get(q)) != Kind::Workbench {
                    v.extend(self.ports(q, opposite(d)));
                }
            }
        }
        v
    }

    /// 工作台加上玩家身上一共有多少材料（用旧了的工具不算）。
    pub fn bench_stock(&self, p: IVec3, inv: &[Slot]) -> HashMap<BlockId, u32> {
        let mut n = HashMap::new();
        let own = self.supplies(p).into_iter().filter_map(|(q, i)| self.lv.entities.get(&q)?.items.get(i).copied().flatten());
        for s in own.chain(inv.iter().copied().flatten()).filter(|s| s.damage == 0) {
            *n.entry(s.id).or_default() += s.count as u32;
        }
        n
    }

    /// 选中的配方；材料够、有电才有结果。
    pub fn bench_result(&self, p: IVec3, inv: &[Slot]) -> Slot {
        let h = self.lv.wired(p)?;
        let b = rules().workbench.get((h.recipe as usize).checked_sub(1)?)?;
        (h.powered && consumed(b, &self.bench_stock(p, inv)).0.iter().all(|&o| o)).then_some(b.out)
    }

    /// 做一份：扣掉材料，返回成品。
    pub fn bench_make(&mut self, p: IVec3, inv: &mut [Slot]) -> Slot {
        let out = self.bench_result(p, inv)?;
        let b = &rules().workbench[self.home(p).recipe as usize - 1];
        let mut need = consumed(b, &self.bench_stock(p, inv)).1;
        let mut pull = |slot: &mut Slot| {
            let Some(s) = *slot else { return false };
            let Some(n) = need.get_mut(&s.id).filter(|n| **n > 0 && s.damage == 0) else { return false };
            let k = (*n).min(s.count as u32);
            *n -= k;
            *slot = s.with(s.count - k as u8);
            true
        };
        let mut touched = Vec::new();
        for (q, i) in self.supplies(p) {
            if self.lv.entities.get_mut(&q).and_then(|b| b.items.get_mut(i)).is_some_and(&mut pull) {
                touched.push(q);
            }
        }
        inv.iter_mut().for_each(|s| {
            pull(s);
        });
        touched.into_iter().for_each(|q| self.inventory_changed(q));
        self.play(p.as_dvec3() + super::CENTER, "block.workbench.craft", 1.0, 1.0);
        self.flush();
        Some(out)
    }

    /// 工作台选配方（+1）。
    pub fn pick_recipe(&mut self, p: IVec3, r: u16) {
        self.home(p).recipe = r;
    }

    /// 工作台翻不翻旁边的箱子。
    pub fn toggle_alone(&mut self, p: IVec3) {
        let h = self.home(p);
        h.alone = !h.alone;
    }

    /// 给邮箱、门铃起名。
    pub fn name_home(&mut self, p: IVec3, name: &str) {
        self.home(p).name = name.chars().take(NAME).collect();
    }

    /// 把邮筒里的东西打包寄给 `to` 那个邮箱。返回提示的键。
    pub fn send_mail(&mut self, p: IVec3, to: IVec3, sender: &str, note: &str) -> Result<(), &'static str> {
        let items = self.entity(p).items.clone();
        if items.iter().all(|s| s.is_none()) {
            return Err("");
        }
        if !self.lv.mailboxes().any(|(q, _)| q == to) {
            return Err("");
        }
        if self.lv.entities[&to].home.as_ref().is_some_and(|h| h.queue.len() >= QUEUE) {
            return Err("furniture.mail_box_limit");
        }
        let note: String = note.chars().take(NOTE).collect();
        let tag = self.lv.pack(items);
        let Some(s) = Stack::named("package", 1) else { return Err("") };
        let s = Stack { tag, title: title_id(&format!("{sender}\u{1}{}", note.trim())), ..s };
        self.lv.entities.get_mut(&to).unwrap().home().queue.push(s);
        self.entity(p).items.fill(None);
        self.analog_changed(p);
        self.flush();
        Ok(())
    }

    /// 有排队的包裹就塞进邮箱，竖起小旗。
    pub(crate) fn tick_mail(&mut self, p: IVec3, id: BlockId) {
        let be = self.entity(p);
        if be.home().queue.is_empty() {
            return;
        }
        if let Some(i) = be.items.iter().position(|x| x.is_none()) {
            let s = be.home().queue.remove(0);
            be.items[i] = Some(s);
            self.set(p, withb(id, "enabled", true));
            self.analog_changed(p);
        }
    }

    /// 拆包裹：里面的东西都掉出来。
    pub fn open_package(&mut self, at: DVec3, s: Stack) {
        let items = (s.tag as usize).checked_sub(1).and_then(|i| self.lv.packs.get(i)).cloned().unwrap_or_default();
        for s in items.into_iter().flatten() {
            self.toss(at + DVec3::Y * 0.5, 0.1, s);
        }
        let pitch = 0.9 + 0.2 * self.float();
        self.play(at, "item.package.open", 1.0, pitch);
    }
}

/// 包裹上写的：(谁寄的, 附言)。
pub fn package_note(s: &Stack) -> (&'static str, &'static str) {
    title_text(s.title).split_once('\u{1}').unwrap_or(("", ""))
}

impl Level {
    /// 所有邮箱：(位置, 名字)。
    pub fn mailboxes(&self) -> impl Iterator<Item = (IVec3, &str)> {
        self.entities.iter().filter_map(|(p, b)| b.home.as_ref().filter(|h| h.letters).map(|h| (*p, h.name.as_str())))
    }
}
