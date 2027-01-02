//! `spreadplayers`：把实体散开，照抄原版 26.3 `SpreadPlayersCommand`（openspec 变更 commands-world）。
//! 改动：没加载的区块用 `Host::peek` 当场生成一份只读的来看（原版 `getBlockState` 会把区块生成出来）。

use super::Res;
use super::player::move_to;
use crate::commands::Host;
use crate::commands::args::Ty;
use crate::commands::entity::{self, EntityId};
use crate::commands::err;
use crate::commands::exec::Ctx;
use crate::commands::nbt::{java_fixed, java_float};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::hooks::command::PermissionLevel;
use ::world::blocks::reg;
use ::world::{AIR, BlockId, Column};
use glam::{BVec3, DVec3, IVec3};
use std::collections::HashMap;
use std::sync::Arc;

const MAX_ITERATIONS: usize = 10_000;

pub fn node() -> Node {
    let who = || arg("respectTeams", Ty::Bool).then(arg("targets", Ty::ENTITIES).run(spread));
    let under = lit("under").then(arg("maxHeight", Ty::Int(i32::MIN, i32::MAX)).then(who()));
    let range = arg("maxRange", Ty::Float(1.0, f32::MAX)).then(who()).then(under);
    lit("spreadplayers").level(PermissionLevel::Gamemasters).then(arg("center", Ty::Vec2).then(arg("spreadDistance", Ty::Float(0.0, f32::MAX)).then(range)))
}

/// 世界里的方块；没加载的区块当场生成来看，每个只生成一次。
struct Blocks<'a> {
    host: &'a dyn Host,
    seen: HashMap<(i32, i32), Option<Arc<Column>>>,
}

impl Blocks<'_> {
    fn get(&mut self, p: IVec3) -> BlockId {
        let v = self.host.view();
        if !v.height().contains(p.y) {
            return AIR;
        }
        let at = (p.x >> 4, p.z >> 4);
        if v.loaded(at.0, at.1) {
            return v.block(p);
        }
        let host = self.host;
        let col = self.seen.entry(at).or_insert_with(|| host.peek(at.0, at.1));
        col.as_ref().map_or(AIR, |c| c.get((p.x & 15) as usize, p.y, (p.z & 15) as usize))
    }

    /// `Position.getSpawnY`：从 `top` 往下第一处头上有两格空气的方块上面。
    fn spawn_y(&mut self, at: [f64; 2], top: i32) -> i32 {
        let (x, z) = (at[0].floor() as i32, at[1].floor() as i32);
        let h = self.host.view().height();
        // 世界顶上面全是空气，不用一格一格数
        let mut y = top.saturating_add(1).min(h.end() + 2);
        let mut above2 = self.get(IVec3::new(x, y, z)) == AIR;
        y -= 1;
        let mut above1 = self.get(IVec3::new(x, y, z)) == AIR;
        while y > h.min_y() {
            y -= 1;
            let air = self.get(IVec3::new(x, y, z)) == AIR;
            if !air && above1 && above2 {
                return y + 1;
            }
            (above2, above1) = (above1, air);
        }
        top.saturating_add(1)
    }

    /// `Position.isSafe`
    fn safe(&mut self, at: [f64; 2], top: i32) -> bool {
        let y = self.spawn_y(at, top) - 1;
        let id = self.get(IVec3::new(at[0].floor() as i32, y, at[1].floor() as i32));
        let r = reg();
        y < top && !matches!(r.block(id).name, "water" | "lava" | "bubble_column") && r.tag(id, "entities_can_teleport_to")
    }
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn spread(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let p = a.coords("center")?.pos(s, c.host);
    let center = [p.x as f32, p.z as f32];
    let (apart, range) = (a.num("spreadDistance")?, a.num("maxRange")? as f32);
    let height = c.host.view().height();
    let top = a.opt_int("maxHeight").unwrap_or(height.end());
    let teams = a.bool("respectTeams")?;
    let who = c.entities(s, a.target("targets")?)?;
    c.all_in(c.host.level().dimension, &who)?;
    if top < height.min_y() {
        return Err(err("commands.spreadplayers.failed.invalid.height", &[&top.to_string(), &height.min_y().to_string()]));
    }
    // 每个实体归第几处：不是玩家的都算没有队伍
    let mut groups: Vec<Option<String>> = Vec::new();
    let mut group = |e: EntityId, i: usize| {
        if !teams {
            return i;
        }
        let team = if e.is_player() { c.cmds.team_of(e).map(|t| t.0.clone()) } else { None };
        groups.iter().position(|g| *g == team).unwrap_or_else(|| {
            groups.push(team);
            groups.len() - 1
        })
    };
    let place: Vec<usize> = who.iter().enumerate().map(|(i, &e)| group(e, i)).collect();
    let n = place.iter().max().map_or(0, |m| m + 1);

    let min = center.map(|v| (v - range) as f64);
    let max = center.map(|v| (v + range) as f64);
    // 另起一串（`RandomSource.createThreadLocalInstance`），只从世界的随机数里取个种子
    let lv = c.host.level_mut();
    let mut rng = (lv.random() as u64) << 32 | lv.random() as u64 | 1;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut anywhere = || [0, 1].map(|i| min[i] + next() * (max[i] - min[i]));
    let mut spots: Vec<[f64; 2]> = (0..n).map(|_| anywhere()).collect();

    let mut world = Blocks { host: &*c.host, seen: HashMap::new() };
    let (mut clash, mut nearest, mut round) = (true, f32::MAX as f64, 0);
    while round < MAX_ITERATIONS && clash {
        (clash, nearest) = (false, f32::MAX as f64);
        for i in 0..n {
            let (mut close, mut away) = (0, [0.0; 2]);
            for j in (0..n).filter(|&j| j != i) {
                let d = dist(spots[i], spots[j]);
                nearest = nearest.min(d);
                if d < apart {
                    close += 1;
                    (0..2).for_each(|k| away[k] += spots[j][k] - spots[i][k]);
                }
            }
            if close > 0 {
                let away = away.map(|v| v / close as f64);
                let length = dist(away, [0.0; 2]);
                if length > 0.0 {
                    (0..2).for_each(|k| spots[i][k] -= away[k] / length);
                } else {
                    spots[i] = anywhere();
                }
                clash = true;
            }
            let inside = [0, 1].map(|k| spots[i][k].clamp(min[k], max[k]));
            clash |= inside != spots[i];
            spots[i] = inside;
        }
        if !clash {
            for p in &mut spots {
                if !world.safe(*p, top) {
                    *p = anywhere();
                    clash = true;
                }
            }
        }
        round += 1;
    }
    if nearest == f32::MAX as f64 {
        nearest = 0.0;
    }
    let shown = [n.to_string(), java_float(center[0]), java_float(center[1])];
    if round >= MAX_ITERATIONS {
        let key = if teams { "commands.spreadplayers.failed.teams" } else { "commands.spreadplayers.failed.entities" };
        return Err(err(key, &[&shown[0], &shown[1], &shown[2], &java_fixed(nearest, 2)]));
    }
    let feet: Vec<DVec3> = spots.iter().map(|&p| DVec3::new(p[0].floor() + 0.5, world.spawn_y(p, top) as f64, p[1].floor() + 0.5)).collect();
    let mut total = 0.0;
    for (&e, &i) in who.iter().zip(&place) {
        // 位置出了世界时原版只是不传送
        // 给玩家的朝向是绝对的，就是服务端这边的（`Set.of()`）
        let rot = entity::get(c.cmds, c.host, e).filter(|_| e.is_player()).map(|t| (t.yaw, t.pitch));
        let _ = move_to(c, e, feet[i], BVec3::FALSE, rot, [false; 2]);
        total += (0..n).filter(|&j| j != i).map(|j| dist(spots[i], spots[j])).fold(f64::MAX, f64::min);
    }
    let average = if who.len() < 2 { 0.0 } else { total / who.len() as f64 };
    let key = if teams { "commands.spreadplayers.success.teams" } else { "commands.spreadplayers.success.entities" };
    c.success(s, key, &[&shown[0], &shown[1], &shown[2], &java_fixed(average, 2)]);
    Ok(n as i32)
}
