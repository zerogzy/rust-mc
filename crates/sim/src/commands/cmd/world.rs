//! 改世界的命令：`setblock`、`fill`、`summon`、`kill`、`weather`，照抄原版 26.3 `SetBlockCommand`、`FillCommand`、`SummonCommand`、
//! `KillCommand`、`WeatherCommand`、`commands/arguments/blocks/BlockInput`。

use super::{Res, loaded_pos, spawnable};
use crate::commands::args::{BlockArg, BlockTest, Ty};
use crate::commands::entity::{EType, EntityId};
use crate::commands::exec::{Ctx, Tally, Who};
use crate::commands::nbt::Compound;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::err;
use crate::damage_type::{By, Typed};
use crate::hooks::command::Text;
use crate::place::{Edits, UPDATE_ORDER, vec, with};
use crate::player::GameMode;
use crate::vitals::{Cause, Effect};
use ::world::blocks::reg;
use ::world::{AIR, BlockId};
use glam::{DVec3, IVec3};

pub fn nodes() -> Vec<Node> {
    let modes = |mut n: Node, list: &[&'static str], f| {
        for m in list {
            n = n.then(lit(m).run(f));
        }
        n
    };
    let fill_modes = ["outline", "hollow", "destroy", "strict"];
    vec![
        lit("setblock").then(arg("pos", Ty::BlockPos).then(modes(arg("block", Ty::Block).run(setblock), &["destroy", "keep", "replace", "strict"], setblock))),
        lit("fill").then(arg("from", Ty::BlockPos).then(arg("to", Ty::BlockPos).then(
            modes(arg("block", Ty::Block).run(fill), &fill_modes, fill)
                .then(lit("replace").run(fill).then(modes(arg("filter", Ty::BlockTest).run(fill), &fill_modes, fill)))
                .then(lit("keep").run(fill)),
        ))),
        lit("summon").then(arg("entity", Ty::Kind).run(do_summon).then(arg("pos", Ty::Vec3).run(do_summon).then(arg("nbt", Ty::EntityNbt).run(do_summon)))),
        lit("kill").run(kill).then(arg("targets", Ty::ENTITIES).run(kill)),
        lit("weather").then_all(["clear", "rain", "thunder"].map(|k| lit(k).run(weather).then(arg("duration", Ty::Time(1)).run(weather)))),
    ]
}

// ---------------- 方块 ----------------

/// `BlockInput.place`：放一格，和原来一样时是 false。`strict`：不看邻居，也不通知邻居。
fn put(e: &mut Edits, p: IVec3, to: BlockId, b: &BlockArg, strict: bool) -> bool {
    let changed = put_state(e, p, to, &b.props, strict);
    // 带了 NBT：这一格有方块实体就载入，前后不一样也算改了
    let Some(nbt) = &b.nbt else { return changed };
    let Some(before) = crate::commands::block_nbt::save(e, p) else { return changed };
    crate::commands::block_nbt::load(e, p, nbt);
    changed || crate::commands::block_nbt::save(e, p).is_some_and(|after| after != before)
}

/// `fill … hollow` 里面填的空气。
const HOLLOW: BlockArg = BlockArg { state: None, props: Vec::new(), nbt: None };

fn put_state(e: &mut Edits, p: IVec3, to: BlockId, props: &[(String, String)], strict: bool) -> bool {
    let mut id = to;
    if !strict {
        // Block.updateFromNeighbourShapes
        for d in UPDATE_ORDER {
            let q = p + vec(d);
            let n = e.get(q);
            id = e.update_shape(id, p, d, n);
        }
        if id == AIR {
            id = to;
        }
        for (k, v) in props {
            id = with(id, k, v);
        }
    }
    if e.get(p) == id {
        return false;
    }
    // UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS：换成别的方块时，里面的东西直接没了，不掉出来
    let block = |id| reg().state(id).block;
    if block(e.get(p)) != block(id)
        && let Some(b) = e.lv.entities.get_mut(&p)
    {
        b.items.fill(None);
        b.loot = None;
        b.used.clear();
    }
    if strict {
        // LevelChunk.setBlockState：不触发方块更新，方块实体照样换成新的
        let was = e.get(p);
        let changed = block(was) != block(id);
        e.put(p, id);
        if changed {
            e.invalidate_entity(p, was);
            e.lv.entities.remove(&p);
            if crate::level::has_entity_at(id) {
                e.entity(p);
            }
        }
    } else {
        e.set(p, id)
    }
    true
}

/// `Level.destroyBlock(pos, true)`
fn destroy(e: &mut Edits, p: IVec3) -> bool {
    let id = e.get(p);
    if id != AIR {
        e.destroy(p, id, None, true);
    }
    id != AIR
}

/// 引擎有的方块：没有的在执行之前就报错了（`Missing::fatal`）。
fn state(b: &BlockArg) -> Res<BlockId> {
    b.state.ok_or_else(|| err("command.failed", &[]))
}

fn setblock(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let p = loaded_pos(c, s, a.coords("pos")?)?;
    let b = a.block("block")?;
    let to = state(b)?;
    if a.has("keep") && c.host.view().block(p) != AIR {
        return Err(err("commands.setblock.failed", &[]));
    }
    let mut done = false;
    c.host.edit(&mut |e| {
        // 碎了以后本来就要空的，不用再放
        let enough = a.has("destroy") && {
            destroy(e, p);
            to == AIR && e.get(p) == AIR
        };
        done = enough || put(e, p, to, b, a.has("strict"));
    });
    if !done {
        return Err(err("commands.setblock.failed", &[]));
    }
    c.success(s, "commands.setblock.success", &[&p.x.to_string(), &p.y.to_string(), &p.z.to_string()]);
    Ok(1)
}

fn fill(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (p, q) = (loaded_pos(c, s, a.coords("from")?)?, loaded_pos(c, s, a.coords("to")?)?);
    let b = a.block("block")?;
    let to = state(b)?;
    let (min, max) = (p.min(q), p.max(q));
    let size = (max - min + 1).as_i64vec3();
    let area = size.x.saturating_mul(size.y).saturating_mul(size.z);
    let limit = c.host.level().game_rules.get(crate::gamerules::Rule::MAX_BLOCK_MODIFICATIONS) as i64;
    if area > limit {
        return Err(err("commands.fill.toobig", &[&limit.to_string(), &area.to_string()]));
    }
    let filter: Option<&BlockTest> = a.opt_block_test("filter").map(|t| &**t);
    let (keep, strict, outline, hollow, smash) = (a.has("keep"), a.has("strict"), a.has("outline"), a.has("hollow"), a.has("destroy"));
    let mut n = 0;
    // 一层一层写回世界：一批改动能带动的邻居有个数上限（`Edits` 的 budget）
    for z in min.z..=max.z {
        c.host.edit(&mut |e| {
            for y in min.y..=max.y {
                for x in min.x..=max.x {
                    let p = IVec3::new(x, y, z);
                    let was = e.get(p);
                    if keep && was != AIR || filter.is_some_and(|f| !f.has_at(e, p)) {
                        continue;
                    }
                    let broke = smash && destroy(e, p);
                    let inner = p.cmpgt(min).all() && p.cmplt(max).all();
                    let placed = match inner {
                        true if outline => false,
                        true if hollow => put(e, p, AIR, &HOLLOW, strict),
                        _ => put(e, p, to, b, strict),
                    };
                    n += (broke || placed) as i32;
                }
            }
        });
    }
    if n == 0 {
        return Err(err("commands.fill.failed", &[]));
    }
    c.success(s, "commands.fill.success", &[&n.to_string()]);
    Ok(n)
}

// ---------------- 实体 ----------------

/// `SummonCommand.createEntity`。Ok(None)：召唤了，但它随即消失（没给物品的掉落物）。
pub fn summon(c: &mut Ctx, ty: EType, pos: DVec3, nbt: &Compound) -> Res<Option<EntityId>> {
    if !spawnable(pos) {
        return Err(err("commands.summon.invalidPosition", &[]));
    }
    let id = crate::commands::entity_nbt::spawn(c.cmds, c.host, ty, pos, nbt).map_err(|key| err(key, &[]))?;
    c.cmds.name_transmitters(c.host);
    Ok(id)
}

fn do_summon(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let pos = a.opt_coords("pos").map_or(s.pos, |p| p.pos(s, c.host));
    let ty = a.kind("entity")?;
    let nbt = if a.opt_tag("nbt").is_some() { a.compound("nbt")?.clone() } else { Compound::new() };
    let name = match summon(c, ty, pos, &nbt)? {
        Some(id) => c.name(id),
        None => Text::key(ty.key()),
    };
    c.success_with(s, "commands.summon.success", vec![name]);
    Ok(1)
}

fn kill(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let mut tally = Tally::default();
    // `DamageSources.genericKill`：死亡消息是"被杀死了"，不是掉出世界。数据包把它写坏了也照样要死
    let book = c.cmds.lib.book.clone();
    let cause = book.loot.damage_type("minecraft:generic_kill").map_or(Cause::Void, |ty| Cause::Typed(Typed { ty, by: By::Nobody }));
    for e in c.entities_or_self(s, a, "targets")? {
        c.beside(e, |c| {
            // 同一刻可能刚改过 mob_drops；genericKill 没有直接攻击者。
            c.host.prepare_damage(0);
            tally.add(Who::Shown(c.name(e)), 1);
            // 同一函数的后续命令仍引用这个执行者，移除前更新最后的位置和朝向。
            if let Some(last) = &s.executor
                && last.get().1.id == e
                && let Some(live) = crate::commands::entity::get(c.cmds, c.host, e)
            {
                last.set((c.host.level().dimension, live));
            }
            match e {
                EntityId::Player(n) => {
                    let Some(p) = c.host.body_mut(n) else { return Ok(()) };
                    // genericKill 不看无敌时间，也不看是什么模式
                    let mode = std::mem::replace(&mut p.mode, GameMode::Survival);
                    p.vitals.cooldown = 0;
                    p.hurt(cause, f32::MAX);
                    p.mode = mode;
                }
                EntityId::Mob(id) => c.host.with_mobs(&mut |mobs, v| {
                    let Some(i) = mobs.find(id) else { return };
                    let m = &mut mobs.list[i];
                    // 自己管挨打的（模组的稻草人）：直接没了
                    if m.kind.struck().is_some() {
                        m.death = 20;
                        return;
                    }
                    m.invul = 0;
                    m.effects.retain(|e| e.effect != Effect::Resistance);
                    mobs.hurt(v, i, f32::MAX, 0, None, 0.0);
                }),
                // Entity.kill：直接去掉
                EntityId::Item(id) => {
                    c.host.remove_item(id);
                    c.cmds.forget(e);
                }
                EntityId::Thing(_) => c.cmds.forget(e),
            }
            Ok(())
        })?;
    }
    tally.send(c, s, None, ["commands.kill.success.single", "commands.kill.success.multiple"], |who, _| vec![who.clone()])
}

// ---------------- 天气 ----------------

fn weather(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    // ServerLevel 的 RAIN_DELAY、RAIN_DURATION、THUNDER_DURATION
    let (what, key, min, max) = if a.has("clear") {
        (0, "commands.weather.set.clear", 12000, 180_000)
    } else if a.has("rain") {
        (1, "commands.weather.set.rain", 12000, 24000)
    } else {
        (2, "commands.weather.set.thunder", 3600, 15600)
    };
    let given = a.opt_int("duration");
    let lv = c.host.level_mut();
    let time = given.unwrap_or_else(|| min + lv.int(max - min + 1));
    lv.weather.set(what, time);
    c.success(s, key, &[]);
    Ok(given.unwrap_or(-1))
}
