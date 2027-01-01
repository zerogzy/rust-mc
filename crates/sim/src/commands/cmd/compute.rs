//! `compute`，照抄原版 26.3 `ComputeCommand`、`LootContextSources`。

use super::{Res, loaded_pos};
use crate::commands::args::Ty;
use crate::commands::exec::Ctx;
use crate::commands::numbers::{Bad, Kind, NumCtx, Ref, float_text};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{err, numbers};
use crate::hooks::command::CommandError;

pub fn node() -> Node {
    let with = |n: Node| {
        n.then(lit("float").then(arg("provider", Ty::Provider(Kind::Float)).run(float).then(arg("scale", Ty::Float(-f32::MAX, f32::MAX)).run(float))))
            .then(lit("integer").then(arg("provider", Ty::Provider(Kind::Int)).run(int)))
    };
    lit("compute")
        .then(with(lit("default")))
        .then(lit("block").then(with(arg("computePos", Ty::BlockPos))))
        .then(lit("entity").then(with(arg("computeTarget", Ty::ENTITY))))
}

/// 算一个数；外面那层错是选不到目标，里面那层是算不出来。
pub(super) fn eval<T>(c: &mut Ctx, s: &Source, a: &Args, f: impl for<'x> FnOnce(&mut NumCtx<'x>, &'x Ref<numbers::Num>) -> Result<T, Bad>) -> Res<Result<T, Bad>> {
    let block = match a.opt_coords("computePos") {
        Some(p) => {
            let p = loaded_pos(c, s, p)?;
            Some(c.host.view().block(p))
        }
        None => None,
    };
    let target = match a.opt_target("computeTarget") {
        Some(t) => Some(c.entity(s, t)?),
        None => None,
    };
    let [this, target] = [s.entity, target].map(|e| e.map(|e| c.cmds.scoreboard_name(c.host, e)));
    let clock = c.host.clock();
    let level = c.host.level_mut();
    let random = [level.int(i32::MAX), level.int(i32::MAX)].iter().fold(0u64, |v, n| v << 32 | *n as u64);
    let (raining, thundering) = (level.weather.is_raining(), level.weather.is_thundering());
    let mut ctx = NumCtx { budget: None, book: &c.cmds.lib.book, scoreboard: &c.cmds.scoreboard, storage: &c.cmds.storage, this, target, block, clock, raining, thundering, random };
    Ok(f(&mut ctx, a.provider("provider")?))
}

/// 写的是名字时反馈里带上名字。
fn tell(c: &mut Ctx, s: &Source, a: &Args, [named, unnamed]: [&'static str; 2], rest: &[&str]) -> Res<()> {
    match &**a.provider("provider")? {
        Ref::Name(id) => c.success(s, named, &[&[id.as_str()], rest].concat()),
        Ref::Inline(_) => c.success(s, unnamed, rest),
    }
    Ok(())
}

fn invalid(a: &Args, why: &str) -> CommandError {
    match a.provider("provider").map(|p| &**p) {
        Ok(Ref::Name(id)) => err("command.compute.result.named.invalid", &[id, why]),
        Ok(Ref::Inline(_)) => err("command.compute.result.unnamed.invalid", &[why]),
        Err(e) => e,
    }
}

const EXACT: [&str; 2] = ["command.compute.result.named.exact", "command.compute.result.unnamed.exact"];
const ROUNDED: [&str; 2] = ["command.compute.result.named.rounded", "command.compute.result.unnamed.rounded"];

fn int(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let v = eval(c, s, a, |n, r| n.int_ref(r))?.map_err(|why| invalid(a, &why))?;
    tell(c, s, a, EXACT, &[&v.to_string()])?;
    Ok(v)
}

fn float(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let scale = a.opt_num("scale").unwrap_or(1.0) as f32;
    let v = eval(c, s, a, |n, r| n.float_ref(r))?.map_err(|why| invalid(a, &why))?;
    if !v.is_finite() {
        return Err(invalid(a, &float_text(v)));
    }
    // `Mth.floor(float)`：int 放不下时夹住
    let out = (v * scale).floor() as i32;
    if out as f32 == v {
        tell(c, s, a, EXACT, &[&out.to_string()])?;
    } else {
        tell(c, s, a, ROUNDED, &[&float_text(v), &out.to_string()])?;
    }
    Ok(out)
}
