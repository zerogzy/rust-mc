//! 传送的指令：家、路径点、返回、出生点、随机传送、跳。
//! 照 commands/impl/teleporting/{HomeCommand,WarpCommand}.java、commands/groups/TeleportingCommands.java、
//! util/{TeleportPos,WarmupCooldownTeleporter}.java。

use crate::data::{Keys, Places, TeleportPos, Teleporter, block_pos, now};
use crate::{duration, gamemaster};
use modapi::{ArgumentType, ChatFormatting, Cmd, CommandContext, CommandDispatcher, CommandError, Ctx, DVec3, Holder, IVec3, PlayerClone, Text, argument, literal};

pub fn register(d: &mut CommandDispatcher, k: Keys) {
    // 名字这个参数，带不带候选
    let name = || argument("name", ArgumentType::Greedy);
    let home_name = move || name().suggests(move |s| k.player_of(s).homes.into_keys().collect());
    let warp_name = move || name().suggests(move |s| s.server_data(k.warps).into_keys().collect());

    d.register(literal("home").executes(move |c| home(c, k, "home".into())).then(home_name().executes(move |c| home(c, k, lower(c)))));
    d.register(literal("sethome").executes(move |c| set_home(c, k, "home".into())).then(name().executes(move |c| set_home(c, k, lower(c)))));
    d.register(literal("delhome").executes(move |c| delete_home(c, k, "home".into())).then(home_name().executes(move |c| delete_home(c, k, lower(c)))));
    d.register(literal("listhomes").executes(move |c| list_homes(c, k)));

    d.register(literal("warp").then(warp_name().executes(move |c| {
        let to = level_warps(c, k).get(&lower(c)).copied();
        to_saved(c, k, Teleporter::Warp, to)
    })));
    d.register(literal("setwarp").requires(gamemaster).then(name().executes(move |c| {
        let here = TeleportPos::of(c.source.player()?);
        let mut warps = level_warps(c, k);
        warps.insert(lower(c), here);
        c.ctx.cmd(k.save_warps(warps));
        Ok(tell(c, "ftbessentials.warp.set", 1))
    })));
    d.register(literal("delwarp").requires(gamemaster).then(warp_name().executes(move |c| {
        c.source.player()?;
        let mut warps = level_warps(c, k);
        if warps.remove(&lower(c)).is_none() {
            return Ok(tell(c, "ftbessentials.warp.not_found", 0));
        }
        c.ctx.cmd(k.save_warps(warps));
        Ok(tell(c, "ftbessentials.warp.deleted", 1))
    })));
    d.register(literal("listwarps").executes(move |c| {
        let warps = level_warps(c, k);
        if warps.is_empty() {
            return Ok(tell(c, "ftbessentials.none", 1));
        }
        list(c, &warps);
        Ok(1)
    }));

    d.register(literal("back").executes(move |c| {
        c.source.player()?;
        let Some(last) = k.player(c.ctx).teleport_history.last().copied() else {
            c.send_success(Text::translatable("ftbessentials.teleport.history_empty", &[]).color(ChatFormatting::Red));
            return Ok(0);
        };
        teleport(c, k, Teleporter::Back, |c| safe_for_player(c.ctx, last))
    }));
    d.register(literal("spawn").executes(move |c| {
        let (pos, yaw) = c.source.server.shared_spawn();
        teleport(c, k, Teleporter::Spawn, |_| TeleportPos { pos, rot: Some([yaw, 0.0]) })
    }));
    d.register(literal("playerspawn").executes(move |c| {
        let s = c.source.server;
        let (pos, yaw) = s.respawn_position().unwrap_or_else(|| (s.shared_spawn().0, 0.0));
        teleport(c, k, Teleporter::Spawn, |_| TeleportPos { pos, rot: Some([yaw, 0.0]) })
    }));
    // 自定距离的两种写法默认配置里关着（allow_custom_max_distance、allow_custom_min_max_distance）
    d.register(literal("rtp").executes(move |c| {
        let here = TeleportPos::of(c.source.player()?);
        teleport(c, k, Teleporter::Rtp, |c| find_block_pos(c).unwrap_or(here))
    }));
    d.register(literal("jump").requires(gamemaster).executes(jump));
}

/// 参数 `name`，小写。
fn lower(c: &CommandContext) -> String {
    c.get_string("name").to_lowercase()
}

fn level_warps(c: &CommandContext, k: Keys) -> Places {
    c.ctx.data(Holder::Server, k.warps)
}

/// 给一行没有参数的反馈，返回 `result`。
fn tell(c: &mut CommandContext, key: &'static str, result: i32) -> i32 {
    c.send_success(Text::translatable(key, &[]));
    result
}

// ---------------- 传送 ----------------

/// `WarmupCooldownTeleporter.teleport`：冷却没到就报还剩多久；预热默认是 0，马上走。
fn teleport(c: &mut CommandContext, k: Keys, which: Teleporter, to: impl FnOnce(&mut CommandContext) -> TeleportPos) -> Result<i32, CommandError> {
    let here = TeleportPos::of(c.source.player()?);
    let mut last_run = c.ctx.data(Holder::Player, k.last_run);
    let left = last_run[which as usize] + which.cooldown() * 1000 - now();
    if left > 0 {
        c.send_success(Text::translatable("ftbessentials.teleport.on_cooldown", &[&duration::pretty(left / 1000)]));
        return Ok(0);
    }
    let to = to(c);
    last_run[which as usize] = now();
    c.ctx.cmd(k.save_last_run(last_run));
    let mut data = k.player(c.ctx);
    if which == Teleporter::Back {
        data.teleport_history.pop();
    } else {
        data.add_history(here);
    }
    c.ctx.cmd(k.save_player(data));
    // TeleportPos.actuallyTeleport
    c.ctx.cmd(Cmd::Teleport { pos: to.pos.as_dvec3() + DVec3::new(0.5, 0.1, 0.5), rot: to.rot });
    Ok(1)
}

/// `SavedTeleportManager.teleportTo`
fn to_saved(c: &mut CommandContext, k: Keys, which: Teleporter, to: Option<TeleportPos>) -> Result<i32, CommandError> {
    c.source.player()?;
    match to {
        Some(p) => teleport(c, k, which, |_| p),
        None => Ok(tell(c, "ftbessentials.unknown_dest", 0)),
    }
}

/// `FTBEEventHandler.onPlayerDeath`：死的地方记进历史，不带朝向。冷却抄到新玩家身上：原件的数据按玩家编号存，死了不清，
/// 而附件不存档就不能标"死后保留"（NeoForge 不允许）。
pub fn remember_death(e: &PlayerClone, ctx: &mut Ctx, k: Keys) {
    if let Some(v) = e.original.get(k.last_run) {
        ctx.cmd(k.save_last_run(*v));
    }
    if e.was_death {
        let mut data = k.player(ctx);
        data.add_history(TeleportPos { pos: block_pos(e.original_pos), rot: None });
        ctx.cmd(k.save_player(data));
    }
}

/// `BlockPos.spiralAround(center, radius, first, second)`
fn spiral(center: IVec3, radius: i32, first: IVec3, second: IVec3) -> impl Iterator<Item = IVec3> {
    let dirs = [first, second, -first, -second];
    let (mut at, mut leg, mut size, mut index) = (center + second, -1, 0, 0);
    std::iter::from_fn(move || {
        at += dirs[((leg + 4) % 4) as usize];
        if index >= size {
            if leg >= 4 * radius {
                return None;
            }
            leg += 1;
            index = 0;
            size = leg / 2 + 1;
        }
        index += 1;
        Some(at)
    })
}

/// `TeleportPos.safeForPlayer`：就近找两格都不闷人的，找不到就用原处。
fn safe_for_player(ctx: &Ctx, to: TeleportPos) -> TeleportPos {
    // checkForPos
    let fits = |p: &IVec3| !ctx.is_suffocating(*p) && !ctx.is_suffocating(*p + IVec3::Y);
    let search = |first, second| spiral(to.pos, 16, first, second).flat_map(|p| [0, 1, 2, 3, -1, -2, -3].map(|y| p + IVec3::Y * y)).find(fits);
    let (north, west) = (IVec3::NEG_Z, IVec3::NEG_X);
    let pos = search(north, west).or_else(|| search(-north, -west)).unwrap_or(to.pos);
    TeleportPos { pos, ..to }
}

// ---------------- 家和路径点 ----------------

fn home(c: &mut CommandContext, k: Keys, name: String) -> Result<i32, CommandError> {
    let to = k.player(c.ctx).homes.get(&name).copied();
    to_saved(c, k, Teleporter::Home, to)
}

fn set_home(c: &mut CommandContext, k: Keys, name: String) -> Result<i32, CommandError> {
    // FTBEConfig.MAX_HOMES
    const MAX: usize = 1;
    let here = TeleportPos::of(c.source.player()?);
    let mut data = k.player(c.ctx);
    if data.homes.len() >= MAX && !data.homes.contains_key(&name) {
        return Ok(tell(c, "ftbessentials.home.too_many", 0));
    }
    data.homes.insert(name, here);
    c.ctx.cmd(k.save_player(data));
    Ok(tell(c, "ftbessentials.home.set", 1))
}

fn delete_home(c: &mut CommandContext, k: Keys, name: String) -> Result<i32, CommandError> {
    c.source.player()?;
    let mut data = k.player(c.ctx);
    if data.homes.remove(&name).is_none() {
        return Ok(tell(c, "ftbessentials.home.not_found", 0));
    }
    c.ctx.cmd(k.save_player(data));
    Ok(tell(c, "ftbessentials.home.deleted", 1))
}

fn list_homes(c: &mut CommandContext, k: Keys) -> Result<i32, CommandError> {
    c.source.player()?;
    let homes = k.player(c.ctx).homes;
    if homes.is_empty() {
        return Ok(tell(c, "ftbessentials.none", 1));
    }
    c.send_success(Text::translatable("ftbessentials.home.for_player", &[c.source.name]).color(ChatFormatting::Gold));
    c.send_success(Text::literal("---").color(ChatFormatting::Gold));
    list(c, &homes);
    Ok(1)
}

/// 每个地方一行：名字、水平距离。控制台在世界出生点（`CommandSourceStack.getPosition`）。
fn list(c: &mut CommandContext, places: &Places) {
    let origin = c.source.actor.map_or_else(|| c.source.server.shared_spawn().0, |a| block_pos(a.player.pos));
    for (name, p) in places {
        let args = vec![Text::literal(name.as_str()).color(ChatFormatting::Aqua), Text::Literal(p.distance(origin))];
        c.send_success(Text::with("ftbessentials.home.show_home", args));
    }
}

// ---------------- 随机传送、跳 ----------------

/// `TeleportingCommands.findBlockPos`：绕原点随机找；都不行是 None，留在现在的地方。
fn find_block_pos(c: &mut CommandContext) -> Option<TeleportPos> {
    // FTBEConfig.RTP
    const TRIES: i32 = 100;
    const MIN: f64 = 500.0;
    const MAX: f64 = 25000.0;
    tell(c, "ftbessentials.rtp.looking", 0);
    for attempt in 1..=TRIES {
        let dist = MIN + f64::from(c.ctx.random()) * (MAX - MIN);
        let (sin, cos) = (f64::from(c.ctx.random()) * std::f64::consts::TAU).sin_cos();
        let (x, z) = ((cos * dist).floor() as i32, (sin * dist).floor() as i32);
        // data/ftbessentials/tags/worldgen/biome/ignore_rtp.json
        if c.source.server.biome_is(IVec3::new(x, 256, z), "#minecraft:is_ocean") {
            continue;
        }
        let Some(y) = c.source.server.surface(x, z).filter(|y| *y > 0) else { continue };
        c.send_success(Text::translatable("ftbessentials.rtp.found", &[&attempt.to_string(), &format!(" @ [x {x}, y {y}, z {z}]")]));
        return Some(TeleportPos { pos: IVec3::new(x, y + 1, z), rot: None });
    }
    c.send_success(Text::translatable("ftbessentials.rtp.failed", &[]).color(ChatFormatting::Red));
    None
}

/// 看着的方块（`BlockUtil.getFocusedBlock`）；没有时是 `NOT_LOOKING_AT_BLOCK`。返回那一格和点中的面。
pub fn focused_block(c: &CommandContext, range: f64) -> Result<(IVec3, IVec3), CommandError> {
    let p = c.source.player()?.player;
    let eye = p.pos + DVec3::Y * f64::from(p.eye_height);
    let hit = c.ctx.pick_block(eye, p.look_vector().as_dvec3(), range);
    hit.map(|h| (h.pos, h.normal)).ok_or_else(|| CommandError::new(Text::translatable("ftbessentials.kit.not_looking_at_block", &[])))
}

/// `TeleportingCommands.jump`：不进历史，没有冷却，返回 0。
fn jump(c: &mut CommandContext) -> Result<i32, CommandError> {
    let (hit, _) = focused_block(c, f64::from(c.source.server.view_distance() * 16))?;
    let top = c.ctx.height().end();
    let mut p = hit + IVec3::Y;
    while p.y < top && (c.ctx.has_collision(p + IVec3::Y) || c.ctx.has_collision(p + IVec3::Y * 2)) {
        p.y += 2;
    }
    c.ctx.cmd(Cmd::Teleport { pos: p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), rot: None });
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 次序对着 26.3 `BlockPos.spiralAround` 手算：中心、第一个方向、第二个方向，然后反着各两格。
    #[test]
    fn spiral_like_vanilla() {
        let v: Vec<_> = spiral(IVec3::ZERO, 16, IVec3::NEG_Z, IVec3::NEG_X).collect();
        let want = [(0, 0), (0, -1), (-1, -1), (-1, 0), (-1, 1), (0, 1), (1, 1), (1, 0), (1, -1)];
        assert_eq!(v[..9].iter().map(|p| (p.x, p.z)).collect::<Vec<_>>(), want);
        // 半径 1 走满 3×3，半径 16 走满 33×33，不重复，停在同一个角
        assert_eq!((v.len(), v.last()), (33 * 33, Some(&IVec3::new(16, 0, -16))));
        assert_eq!(v.iter().collect::<std::collections::HashSet<_>>().len(), v.len());
    }
}
