//! `worldborder`：世界边界，照抄原版 26.3 `WorldBorderCommand`（openspec 变更 commands-world）。边界本身在 `border.rs`。

use super::Res;
use crate::border::{MAX_CENTER, MAX_SIZE};
use crate::commands::args::Ty;
use crate::commands::err;
use crate::commands::exec::{Ctx, Run};
use crate::commands::nbt::{java_fixed, java_float};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::hooks::command::PermissionLevel;

pub fn node() -> Node {
    let size = |f: Run| arg("distance", Ty::DoubleIn(-MAX_SIZE, MAX_SIZE)).run(f).then(arg("time", Ty::Time(0)).run(f));
    lit("worldborder")
        .level(PermissionLevel::Gamemasters)
        .then(lit("add").then(size(add)))
        .then(lit("set").then(size(set)))
        .then(lit("center").then(arg("pos", Ty::Vec2).run(center)))
        .then(
            lit("damage")
                .then(lit("amount").then(arg("damagePerBlock", Ty::Float(0.0, f32::MAX)).run(damage_amount)))
                .then(lit("buffer").then(arg("distance", Ty::Float(0.0, f32::MAX)).run(damage_buffer))),
        )
        .then(lit("get").run(get))
        .then(
            lit("warning")
                .then(lit("distance").then(arg("distance", Ty::Int(0, i32::MAX)).run(warning_distance)))
                .then(lit("time").then(arg("time", Ty::Time(0)).run(warning_time))),
        )
}

fn seconds(ticks: i64) -> String {
    java_fixed(ticks as f64 / 20.0, 2)
}

fn add(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let b = &c.host.level().border;
    let to = b.size() + a.num("distance")?;
    let ticks = a.opt_int("time").map_or(0, |t| b.lerp_time() + t as i64);
    set_size(c, s, to, ticks)
}

fn set(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    set_size(c, s, a.num("distance")?, a.opt_int("time").unwrap_or(0) as i64)
}

fn set_size(c: &mut Ctx, s: &Source, to: f64, ticks: i64) -> Res<i32> {
    let b = &mut c.host.level_mut().border;
    let now = b.size();
    if now == to {
        return Err(err("commands.worldborder.set.failed.nochange", &[]));
    }
    if to < 1.0 {
        return Err(err("commands.worldborder.set.failed.small", &[]));
    }
    if to > MAX_SIZE {
        return Err(err("commands.worldborder.set.failed.big", &[&java_float(MAX_SIZE as f32)]));
    }
    let shown = java_fixed(to, 1);
    if ticks > 0 {
        b.lerp(now, to, ticks);
        let key = if to > now { "commands.worldborder.set.grow" } else { "commands.worldborder.set.shrink" };
        c.success(s, key, &[&shown, &seconds(ticks)]);
    } else {
        b.set_size(to);
        c.success(s, "commands.worldborder.set.immediate", &[&shown]);
    }
    Ok((to - now) as i32)
}

fn center(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let p = a.coords("pos")?.pos(s, c.host);
    // Vec2 是 32 位的
    let (x, z) = (p.x as f32 as f64, p.z as f32 as f64);
    let b = &mut c.host.level_mut().border;
    if b.center() == (x, z) {
        return Err(err("commands.worldborder.center.failed", &[]));
    }
    if x.abs() > MAX_CENTER || z.abs() > MAX_CENTER {
        return Err(err("commands.worldborder.set.failed.far", &[&java_float(MAX_CENTER)]));
    }
    b.set_center(x, z);
    c.success(s, "commands.worldborder.center.success", &[&java_fixed(x, 2), &java_fixed(z, 2)]);
    Ok(0)
}

fn damage_amount(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let v = a.num("damagePerBlock")?;
    let b = &mut c.host.level_mut().border;
    if b.damage_per_block == v {
        return Err(err("commands.worldborder.damage.amount.failed", &[]));
    }
    b.damage_per_block = v;
    c.success(s, "commands.worldborder.damage.amount.success", &[&java_fixed(v, 2)]);
    Ok(v as i32)
}

fn damage_buffer(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let v = a.num("distance")?;
    let b = &mut c.host.level_mut().border;
    if b.safe_zone == v {
        return Err(err("commands.worldborder.damage.buffer.failed", &[]));
    }
    b.safe_zone = v;
    c.success(s, "commands.worldborder.damage.buffer.success", &[&java_fixed(v, 2)]);
    Ok(v as i32)
}

fn get(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let size = c.host.level().border.size();
    c.success(s, "commands.worldborder.get", &[&java_fixed(size, 0)]);
    Ok((size + 0.5).floor() as i32)
}

fn warning_distance(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let v = a.int("distance")?;
    let b = &mut c.host.level_mut().border;
    if b.warning_blocks == v {
        return Err(err("commands.worldborder.warning.distance.failed", &[]));
    }
    b.warning_blocks = v;
    c.success(s, "commands.worldborder.warning.distance.success", &[&v.to_string()]);
    Ok(v)
}

fn warning_time(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let v = a.int("time")?;
    let b = &mut c.host.level_mut().border;
    if b.warning_time == v {
        return Err(err("commands.worldborder.warning.time.failed", &[]));
    }
    b.warning_time = v;
    c.success(s, "commands.worldborder.warning.time.success", &[&seconds(v as i64)]);
    Ok(v)
}
