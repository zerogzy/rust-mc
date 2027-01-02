//! `rotate`、`swing`、`spectate`，照抄原版 26.3 `RotateCommand`、`SwingCommand`、`SpectateCommand`
//! （openspec 变更 commands-entity-actions design.md D5～D7）。
//! `rotate` 参考 Horizon 833aa39ae 的 `crates/horizon-gameplay/src/commands/rotate.rs`，以及
//! `crates/horizon-client/src/game/administration/commands/` 下的 `command_host/rotate.rs` 和 `execute.rs`。
//! 改动：用 `Ctx::beside` 分别读取朝向锚点、访问被转实体并写回；坐标和相对角仍按原命令源计算。

use super::Res;
use super::player::turn;
use crate::commands::args::Ty;
use crate::commands::coords::{Anchor, Coords, Rotation, Turn, anchored, look};
use crate::commands::entities::ThingKind;
use crate::commands::entity::{self, EType, EntityId};
use crate::commands::{err, err_with};
use crate::commands::exec::{Ctx, Tally, Who};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::level::Event;
use crate::player::GameMode;

/// `SwingAnimation.DEFAULT`：抡一下，6 刻。
const SWING: i32 = 6;

pub fn nodes() -> Vec<Node> {
    let facing = lit("facing")
        .then(lit("entity").then(arg("facingEntity", Ty::ENTITY).run(rotate).then(arg("facingAnchor", Ty::Anchor).run(rotate))))
        .then(arg("facingLocation", Ty::Vec3).run(rotate));
    let hand = |k: &'static str| lit(k).run(swing).then(arg("animation", Ty::SwingAnimation).run(swing).then(arg("duration", Ty::Time(1)).run(swing)));
    vec![
        lit("rotate").then(arg("target", Ty::ENTITY).then(arg("rotation", Ty::Rotation).run(rotate)).then(facing)),
        lit("swing").run(swing).then(arg("targets", Ty::ENTITIES).run(swing).then(hand("mainhand")).then(hand("offhand"))),
        lit("spectate").run(spectate).then(arg("target", Ty::ENTITY).run(spectate).then(arg("player", Ty::PLAYER).run(spectate))),
    ]
}

fn rotate(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.entity(s, a.target("target")?)?;
    let target = match a.opt_target("facingEntity") {
        Some(t) => Some((c.entity(s, t)?, a.opt_anchor("facingAnchor").unwrap_or(Anchor::Feet))),
        None => None,
    };
    let at = if let Some((id, anchor)) = target {
        c.beside(id, |c| Ok(entity::get(c.cmds, c.host, id).map(|t| anchored(&t, anchor))))?
    } else {
        a.opt_coords("facingLocation").map(|p| p.pos(s, c.host))
    };
    let name = c.beside(who, |c| {
        if let Some(me) = entity::get(c.cmds, c.host, who) {
            if let Some(r @ Coords::World(v)) = a.opt_coords("rotation") {
                // RotateCommand：按执行者算出目标，再减被转的实体原来的角度。和传送不同，差值不折回。
                let (y, x) = r.rotation(s);
                // 两个有限角相减也可能溢出。照 Entity.setYRot、setXRot，只丢弃出错的那一轴。
                let axis = |rel: bool, to: f32, was: f32| {
                    let by = if rel { to - was } else { to };
                    let value = if rel { was + by } else { by };
                    if value.is_finite() { (value, (rel, by)) } else { (was, (true, 0.0)) }
                };
                let (y, dy) = axis(v[1].0, y, me.yaw);
                let (x, dx) = axis(v[0].0, x, me.pitch);
                turn(c, who, (y, x), Rotation::Angles(Turn([dy, dx])));
            } else if let Some(at) = at {
                let how = Rotation::Look { eyes: s.anchor == Anchor::Eyes, at, target: target.map(|(id, a)| (id, a == Anchor::Eyes)) };
                turn(c, who, look(anchored(&me, s.anchor), at), how);
            }
        }
        Ok(c.name(who))
    })?;
    c.success_with(s, "commands.rotate.success", vec![name]);
    Ok(1)
}

fn swing(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let ticks = a.opt_int("duration").unwrap_or(SWING) as u32;
    // `none` 不动手；`stab` 引擎没有单独的画法，按抡画
    let still = a.opt_str("animation").is_some_and(|k| k == "none");
    let mut tally = Tally::default();
    for e in c.entities_or_self(s, a, "targets")? {
        match e {
            EntityId::Player(_) if !still => c.on(e, |c| c.host.level_mut().events.push(Event::Swing { offhand: a.has("offhand"), ticks }))?,
            EntityId::Player(_) | EntityId::Mob(_) => {}
            EntityId::Item(_) | EntityId::Thing(_) => continue,
        }
        tally.add(Who::Entity(e), 1);
    }
    tally.send(c, s, Some("commands.swing.failed.notliving"), ["commands.swing.success.single", "commands.swing.success.multiple"], |who, _| vec![who.clone()])
}

fn spectate(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let target = a.opt_target("target").map(|t| c.entity(s, t)).transpose()?;
    let me = match a.opt_target("player") {
        Some(t) => c.player(s, t)?,
        None => s.entity.filter(|e| e.is_player()).ok_or_else(|| err("permissions.requires.player", &[]))?,
    };
    if target == Some(me) {
        return Err(err("commands.spectate.self", &[]));
    }
    if c.on(me, |c| c.host.player().mode)? != GameMode::Spectator {
        let me = c.name(me);
        return Err(err_with("commands.spectate.not_spectator", vec![me]));
    }
    let Some(t) = target else {
        c.on(me, |c| c.cmds.watch_from(c.host, None))?;
        c.success(s, "commands.spectate.success.stopped", &[]);
        return Ok(1);
    };
    let name = c.name(t);
    // 不发给客户端的种类（`clientTrackingRange` 是 0）
    if entity::get(c.cmds, c.host, t).is_some_and(|e| e.ty == EType::Thing(ThingKind::Marker)) {
        return Err(err_with("commands.spectate.cannot_spectate", vec![name]));
    }
    c.all_in(entity::resident(c.cmds, c.host, me), &[t])?;
    c.on(me, |c| c.cmds.watch_from(c.host, Some(t)))?;
    c.success_with(s, "commands.spectate.success.started", vec![name]);
    Ok(1)
}
