//! 移植 Horizon 833aa39ae，crates/horizon-client/src/game/administration/commands/clone.rs。
//! 两端改用宿主切换，快照保留本项目的方块实体和计划刻所属模组。
//! `clone`：复制一片方块，照抄原版 26.3 `CloneCommands`（openspec 变更 commands-world design.md D6）。
//! 改动：引擎没有屏障，占位用石头（要放的就是石头时用基岩）；方块实体整个复制，不经 NBT；接着的电线不复制。

use super::Res;
use crate::commands::args::{BlockTest, Ty};
use crate::commands::err;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::hooks::command::PermissionLevel;
use crate::level::{BlockEntity, Kind, kind};
use crate::place::{Edits, base};
use ::world::blocks::{flag, reg};
use ::world::{AIR, BlockId, STONE};
use glam::IVec3;

/// `Edits` 一批改动能带动的邻居有个数上限，改这么多格就补满一次。
const REFILL: usize = 8192;
const BUDGET: u32 = 200_000;

pub fn node() -> Node {
    lit("clone")
        .level(PermissionLevel::Gamemasters)
        .then(corners())
        .then(lit("from").then(arg("sourceDimension", Ty::Dimension).then(corners())))
}

/// `beginEndDestinationAndModeSuffix`
fn corners() -> Node {
    let to = lit("to").then(arg("targetDimension", Ty::Dimension).then(destination()));
    arg("begin", Ty::BlockPos).then(arg("end", Ty::BlockPos).then(destination()).then(to))
}

fn destination() -> Node {
    filters(arg("destination", Ty::BlockPos).run(clone)).then(filters(lit("strict").run(clone)))
}

fn filters(n: Node) -> Node {
    n.then(modes(lit("replace").run(clone))).then(modes(lit("masked").run(clone))).then(lit("filtered").then(modes(arg("filter", Ty::BlockTest).run(clone))))
}

fn modes(n: Node) -> Node {
    n.then_all(["force", "move", "normal"].map(|m| lit(m).run(clone)))
}

/// 一格要复制的：从哪来、是什么、里面的东西。
struct Cell {
    from: IVec3,
    id: BlockId,
    be: Option<BlockEntity>,
}

/// 不留痕迹地换成占位的方块：里面的东西不撒，不通知邻居（原版换成屏障，标志 816）。
pub(super) fn blank(e: &mut Edits, p: IVec3, next: BlockId) {
    let was = e.get(p);
    if let Some(be) = e.lv.entities.get_mut(&p) {
        be.items.clear();
    }
    // 接着电线、拼成一台机器的，要把线拆掉、机器拆回去
    if matches!(kind(was), Kind::Tech | Kind::IeMultiblock) {
        e.changed(p, was, AIR);
    }
    e.lv.entities.remove(&p);
    e.lv.tickers.remove(&p);
    e.lv.moving.remove(&p);
    e.put(p, if next == STONE { base("bedrock") } else { STONE });
}

/// 放一格（标志 2：邻居的样子跟着变；`strict` 时连这个也没有）。
fn place(e: &mut Edits, p: IVec3, id: BlockId, strict: bool) {
    if strict {
        e.put(p, id);
        e.lv.adopt(p, id);
    } else {
        e.set(p, id);
    }
}

/// 把方块实体的内容放进新的那一格。
fn fill(e: &mut Edits, p: IVec3, id: BlockId, mut be: BlockEntity) {
    if e.get(p) != id {
        return;
    }
    (be.viewers, be.serial) = (0, 0);
    if kind(id) == Kind::Tech && crate::tech::connectable(id)
        && let Some(t) = &mut be.tech
    {
        t.ext.clear();
    }
    for s in be.items.iter_mut().flatten() {
        if let Some(b) = crate::item_behavior::of(s.id) {
            b.duplicated(&mut crate::behavior::BlockCtx { e }, s);
        }
    }
    crate::block_entity::fit(id, &mut be);
    e.lv.restore(p, kind(id), be);
    e.analog_changed(p);
}

fn clone(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    // 先按命令源算出三处坐标，切换世界时不再缩放。
    let position = |key| a.coords(key).map(|p| p.block(s, c.host));
    let (begin, end, to) = (position("begin")?, position("end")?, position("destination")?);
    let from_dim = clone_dimension(c, s, a, "sourceDimension")?;
    c.in_dimension(from_dim, |c| { loaded(c, begin)?; loaded(c, end) })?;
    let to_dim = clone_dimension(c, s, a, "targetDimension")?;
    c.in_dimension(to_dim, |c| loaded(c, to))?;
    let (min, max) = (begin.min(end), begin.max(end));
    let offset = to - min;
    let to_max = to + (max - min);
    let shift = a.has("move");
    if !shift && !a.has("force") && overlaps((from_dim, min, max), (to_dim, to, to_max)) {
        return Err(err("commands.clone.overlap", &[]));
    }
    let size = (max - min + 1).as_i64vec3();
    let area = size.x.saturating_mul(size.y).saturating_mul(size.z);
    let limit = c.host.level().game_rules.get(crate::gamerules::Rule::MAX_BLOCK_MODIFICATIONS) as i64;
    if area > limit {
        return Err(err("commands.clone.toobig", &[&limit.to_string(), &area.to_string()]));
    }
    c.in_dimension(from_dim, |c| check_box(c, min, max))?;
    let height = c.in_dimension(to_dim, |c| { check_box(c, to, to_max)?; Ok(c.host.view().height()) })?;
    let filter: Option<&BlockTest> = a.opt_block_test("filter").map(|t| &**t);
    let (masked, strict) = (a.has("masked"), a.has("strict"));
    let (mut solid, waiting) = c.in_dimension(from_dim, |c| {
        let waiting: Vec<_> = c.host.level().waiting().into_iter().filter(|t| !t.3 && t.2.cmpge(min).all() && t.2.cmple(max).all()).collect();
        let mut cells = Vec::new();
        c.host.edit(&mut |e| {
            // 整块的先放，有方块实体的其次，靠着别的方块的最后
            let (mut solid, mut full, mut other) = (Vec::new(), Vec::new(), Vec::new());
            for z in min.z..=max.z {
                for y in min.y..=max.y {
                    for x in min.x..=max.x {
                        let from = IVec3::new(x, y, z);
                        let id = e.get(from);
                        if masked && id == AIR || filter.is_some_and(|f| !f.has_at(e, from)) {
                            continue;
                        }
                        let be = e.lv.entities.get(&from).cloned();
                        let st = reg().state(id);
                        let list = match be {
                            Some(_) => &mut full,
                            None if st.flag(flag::SOLID_RENDER) || st.flag(flag::COLLISION_FULL) => &mut solid,
                            None => &mut other,
                        };
                        list.push(Cell { from, id, be });
                    }
                }
            }
            if shift {
                // 靠着别的方块的先清
                let order = || other.iter().rev().chain(&solid).chain(&full);
                order().for_each(|q| blank(e, q.from, AIR));
                for (i, q) in order().enumerate() {
                    if i % REFILL == 0 {
                        e.budget = BUDGET;
                    }
                    place(e, q.from, AIR, strict);
                }
            }
            solid.append(&mut full);
            solid.append(&mut other);
            cells = solid;
        });
        Ok((cells, waiting))
    })?;
    let count = c.in_dimension(to_dim, |c| {
        let mut count = 0;
        c.host.edit(&mut |e| {
            solid.retain(|q| height.contains(q.from.y + offset.y));
            solid.iter().rev().for_each(|q| blank(e, q.from + offset, q.id));
            for (i, q) in solid.iter().enumerate() {
                if i % REFILL == 0 {
                    e.budget = BUDGET;
                }
                place(e, q.from + offset, q.id, strict);
            }
            count = solid.len() as i32;
            for q in solid.drain(..) {
                if let Some(be) = q.be {
                    fill(e, q.from + offset, q.id, be);
                }
            }
            e.budget = BUDGET;
        });
        // LevelTicks.copyAreaFrom：选区里没通过过滤的格子也复制方块刻。
        for (delay, prio, p, _, owner) in waiting {
            c.host.level_mut().schedule_by(p + offset, delay, prio, false, owner);
        }
        Ok(count)
    })?;
    if count == 0 {
        return Err(err("commands.clone.failed", &[]));
    }
    c.success(s, "commands.clone.success", &[&count.to_string()]);
    Ok(count)
}

fn overlaps((from, lo, hi): (::world::Identifier, IVec3, IVec3), (to, start, end): (::world::Identifier, IVec3, IVec3)) -> bool {
    from == to && start.cmple(hi).all() && end.cmpge(lo).all()
}

#[test]
fn overlap_includes_the_last_block_only_in_the_same_world() {
    let main = ::world::dimension::overworld();
    let cave = ::world::Identifier::parse("rmc_test:cave").unwrap();
    let region = (main, -IVec3::ONE, IVec3::ZERO);
    assert!(overlaps(region, (main, IVec3::ZERO, IVec3::ONE)));
    assert!(!overlaps(region, (main, IVec3::X, IVec3::ONE)));
    assert!(!overlaps(region, (cave, IVec3::ZERO, IVec3::ONE)));
}

fn clone_dimension(c: &Ctx, s: &Source, a: &Args, key: &str) -> Res<::world::Identifier> {
    match a.opt_str(key) {
        Some(id) => Ok(c.dimension(id)?.0),
        None => Ok(s.dimension),
    }
}

fn loaded(c: &Ctx, p: IVec3) -> Res<()> {
    let v = c.host.view();
    if !v.loaded(p.x >> 4, p.z >> 4) {
        return Err(err("argument.pos.unloaded", &[]));
    }
    if !v.height().contains(p.y) || !(-30_000_000..30_000_000).contains(&p.x) || !(-30_000_000..30_000_000).contains(&p.z) {
        return Err(err("argument.pos.outofworld", &[]));
    }
    Ok(())
}

fn check_box(c: &Ctx, lo: IVec3, hi: IVec3) -> Res<()> {
    let v = c.host.view();
    if hi.y < v.height().min_y() || lo.y >= v.height().end() || (lo.x >> 4..=hi.x >> 4).any(|x| (lo.z >> 4..=hi.z >> 4).any(|z| !v.loaded(x, z))) {
        return Err(err("argument.pos.unloaded", &[]));
    }
    Ok(())
}
