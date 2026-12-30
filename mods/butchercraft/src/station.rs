//! 肉钩和屠宰台：挂上、摆上，一步步砍（MeatHookBlock / ButcherBlockBlock 和它们的方块实体）。
//!
//! 只有本体那一格存东西：肉钩 `dummy=0`，屠宰台 `dummy=false`；挂着的占下面两格，摆着的占上面一格。
//!
//! 和原模组不一样的：占位的那几格敲掉什么都不掉（原模组掉一个肉钩，能无限复制）。

use modapi::building::sim::level::Event;
use modapi::building::sim::place::Edits;
use modapi::{AIR, BlockCtx, BlockEntityData, BlockId, Cmd, DVec3, Extra, IVec3, InteractionResult, Stack, Tag, command::Text, reg};

use crate::blocks::{K, kind};
use crate::table::{cut, roll};

/// 砍到哪了。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Station {
    /// 第几步、这一步砍了几下。
    pub stage: u16,
    pub progress: u16,
    /// 拿纸点过：不画工具（原模组 `displayTools` 取反）。
    pub hidden: bool,
}

impl BlockEntityData for Station {
    fn load_additional(&mut self, t: &Tag) {
        let n = |k: &str| t.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as u16;
        *self = Station { stage: n("stage"), progress: n("progress"), hidden: n("hidden") != 0 };
    }

    fn save_additional(&self, out: &mut Tag) {
        for (k, v) in [("stage", self.stage), ("progress", self.progress), ("hidden", self.hidden as u16)] {
            out.insert(k.into(), v.into());
        }
    }
}

/// 占位的是哪几格。
pub fn spaces(hook: bool) -> &'static [IVec3] {
    const DOWN_TWO: [IVec3; 2] = [IVec3::new(0, -1, 0), IVec3::new(0, -2, 0)];
    const UP_ONE: [IVec3; 1] = [IVec3::Y];
    if hook { &DOWN_TWO } else { &UP_ONE }
}

/// 这一格是本体，不是占位。
pub fn is_main(id: BlockId) -> bool {
    matches!(reg().get(id, "dummy"), Some("0" | "false"))
}

/// 占位格 → 本体（肉钩往上 `dummy` 格，屠宰台往下一格）；本体没了是 None。
fn main_of(e: &Edits, p: IVec3, id: BlockId) -> Option<IVec3> {
    let up = match reg().get(id, "dummy")? {
        "true" => -1,
        d => d.parse().unwrap_or(0),
    };
    let q = p + IVec3::Y * up;
    (up == 0 || kind(e.get(q)) == kind(id) && is_main(e.get(q))).then_some(q)
}

pub fn data<'a>(e: &'a mut Edits<'_>, p: IVec3) -> &'a mut Station {
    let x = &mut e.entity(p).extra;
    if x.get::<Station>().is_none() {
        *x = Extra::new(Station::default());
    }
    x.get_mut().expect("刚放进去")
}

/// placeBelow / placeAbove：空着的才放占位。
pub fn fill(e: &mut Edits, p: IVec3, hook: bool) {
    let id = e.get(p);
    for (i, d) in spaces(hook).iter().enumerate() {
        if e.get(p + *d) == AIR {
            let n = (i + 1).to_string();
            e.set(p + *d, reg().with(id, "dummy", if hook { &n } else { "true" }));
        }
    }
}

/// removeBelow / removeAbove：同一种的占位拆掉，不掉东西。
fn clear(e: &mut Edits, p: IVec3, hook: bool) {
    let k = if hook { K::Hook } else { K::Table };
    for d in spaces(hook) {
        let q = p + *d;
        let n = e.get(q);
        if kind(n) == k && !is_main(n) {
            e.lv.events.push(Event::Broke { pos: q, id: n });
            let left = e.leftover(n);
            e.set(q, left);
        }
    }
}

/// neighborChanged：挂着东西就把占位补上；占位格转给本体。
pub fn neighbor(c: &mut BlockCtx, p: IVec3) {
    let e = c.edits();
    let id = e.get(p);
    if !matches!(kind(id), K::Hook | K::Table) {
        return;
    }
    if let Some(q) = main_of(e, p, id)
        && e.lv.entities.get(&q).is_some_and(|b| b.items.first().is_some_and(|s| s.is_some()))
    {
        fill(e, q, kind(id) == K::Hook);
    }
}

/// 本体拆掉之前：挂着的东西没了（原模组 onRemove 不撒），占位一起拆。
pub fn removed(c: &mut BlockCtx, p: IVec3, was: BlockId) {
    if !is_main(was) {
        return;
    }
    let e = c.edits();
    if let Some(b) = e.lv.entities.get_mut(&p) {
        b.items.iter_mut().for_each(|s| *s = None);
    }
    clear(e, p, kind(was) == K::Hook);
}

/// 右键（useItemOn）。
pub fn used(c: &mut BlockCtx, p: IVec3, id: BlockId, shift: bool) -> InteractionResult {
    let hook = kind(id) == K::Hook;
    let Some(q) = main_of(c.edits(), p, id) else { return InteractionResult::Success };
    let held = c.held().and_then(|h| h.1);
    let have = c.edits().entity(q).items[0].clone();
    if shift {
        // 潜行：还没动刀才能取下来（extractItem）
        let d = data(c.edits(), q);
        if let Some(s) = have.filter(|_| d.stage == 0 && d.progress == 0) {
            c.edits().entity(q).items[0] = None;
            c.give(s);
            clear(c.edits(), q, hook);
        }
        return InteractionResult::Success;
    }
    if have.is_none() {
        if !spaces(hook).iter().all(|d| c.get(q + *d) == AIR) {
            let what = if hook { "butchercraft.block.meathook.no_space" } else { "butchercraft.block.butcherblock.no_space" };
            c.cmd(Cmd::Overlay(Text::translatable(what, &[])));
            return InteractionResult::Success;
        }
        // insertItem：对得上配方才收，一次一个（创造模式也扣，和原模组一样）
        if let Some(s) = held.filter(|s| cut(hook, s.id).is_some()) {
            *data(c.edits(), q) = Station::default();
            c.edits().entity(q).items[0] = s.with(1);
            c.set_held(s.with(s.count - 1));
            fill(c.edits(), q, hook);
        }
        return InteractionResult::Success;
    }
    if held.clone().is_some_and(|s| s.name() == "paper") {
        let d = data(c.edits(), q);
        d.hidden = !d.hidden;
        return InteractionResult::Success;
    }
    match (have, held) {
        (Some(have), Some(tool)) => chop(c, q, hook, have, tool),
        _ => InteractionResult::Pass,
    }
}

/// butcher：手里是这一步的工具就砍一下，砍够了掉东西、上效果、进下一步。
fn chop(c: &mut BlockCtx, q: IVec3, hook: bool, have: Stack, tool: Stack) -> InteractionResult {
    let Some(r) = cut(hook, have.id) else { return InteractionResult::Pass };
    let d = data(c.edits(), q);
    let (stage, progress) = ((d.stage as usize).min(r.steps.len() - 1), d.progress + 1);
    let step = &r.steps[stage];
    if !step.tool.contains(&tool.id) {
        return InteractionResult::Pass;
    }
    if tool.count < step.count {
        return InteractionResult::Success;
    }
    let wears = tool.durability() > 0;
    let mid = q.as_dvec3() + 0.5;
    if progress >= step.uses {
        if wears {
            c.hurt_held(1);
        } else if !c.creative() {
            // 肉钩用完一步扣 1 个，屠宰台扣这一步要的个数
            c.set_held(tool.with(tool.count.saturating_sub(if hook { 1 } else { step.count })));
        }
        let at = q.as_dvec3() + DVec3::new(0.5, if hook { -1.5 } else { 1.5 }, 0.5);
        let list = roll(&step.loot, Some(tool), &mut || c.random_float() as f64);
        for stack in list {
            c.edits().lv.events.push(Event::Throw { pos: at, vel: DVec3::ZERO, stack });
        }
        for &(e, t, a, chance) in &step.effects {
            if c.random_float() >= chance {
                c.cmd(Cmd::Potion(e, t, a));
            }
        }
        let last = stage + 1 >= r.steps.len();
        let d = data(c.edits(), q);
        (d.stage, d.progress) = (if last { 0 } else { stage as u16 + 1 }, 0);
        if last {
            // finishRecipe：东西没了，占位拆掉
            c.edits().entity(q).items[0] = None;
            clear(c.edits(), q, hook);
        }
        c.sound_at(mid, "entity.slime.squish", 1.0, 1.0);
        return InteractionResult::Success;
    }
    // 没砍完：有耐久的磨一点（创造模式不磨），没耐久的扣（肉钩扣 uses 个、屠宰台扣 count 个，创造模式也扣）
    if wears {
        c.hurt_held(1);
    } else {
        let n = if hook { step.uses.min(255) as u8 } else { step.count };
        c.set_held(tool.with(tool.count.saturating_sub(n)));
    }
    data(c.edits(), q).progress = progress;
    let (kind, y, dy) = if hook { ("falling_lava", -1.5, 0.0) } else { ("falling_dripstone_lava", -1.0, 0.5) };
    let n = 1 + c.random(4) as u32;
    c.puff(kind, q.as_dvec3() + DVec3::new(0.5, y, 0.5), DVec3::new(0.25, dy, 0.25), n);
    c.sound_at(mid, "entity.slime.squish_small", 1.0, 1.0);
    InteractionResult::Success
}
