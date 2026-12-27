//! 服务器的管理命令，照抄原版 26.3 `server/commands/{BanPlayerCommands,BanIpCommands,BanListCommands,PardonCommand,
//! PardonIpCommand,OpCommand,DeOpCommands,KickCommand,WhitelistCommand,SaveAllCommand,SaveOffCommand,SaveOnCommand,
//! StopCommand,SetPlayerIdleTimeoutCommand,TransferCommand}`（openspec 变更 commands-admin）。
//! 除了 `kick` 都只在专用服务器注册。

use super::Res;
use crate::commands::args::{Profiles, Ty};
use crate::commands::entity::EntityId;
use crate::commands::err;
use crate::commands::exec::{Ctx, not_yet};
use crate::commands::server::{Ban, NameAndId, ServerHost};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::hooks::command::{PermissionLevel, Text};
use std::net::IpAddr;

const DEFAULT_PORT: i32 = 25565;

pub fn nodes(dedicated: bool) -> Vec<Node> {
    use PermissionLevel::{Admins, Owners};
    let reason = |run| arg("reason", Ty::Message).run(run);
    let targets = |run| arg("targets", Ty::Profiles).run(run);
    let mut all = vec![lit("kick").level(Admins).then(arg("targets", Ty::PLAYERS).run(kick).then(reason(kick)))];
    if dedicated {
        all.extend([
            lit("ban").level(Admins).then(targets(ban).then(reason(ban))),
            lit("ban-ip").level(Admins).then(arg("target", Ty::Word).run(ban_ip).then(reason(ban_ip))),
            lit("banlist").level(Admins).run(ban_list).then(lit("ips").run(ban_list)).then(lit("players").run(ban_list)),
            lit("pardon").level(Admins).then(targets(pardon)),
            lit("pardon-ip").level(Admins).then(arg("target", Ty::Word).run(pardon_ip)),
            lit("op").level(Admins).then(targets(op)),
            lit("deop").level(Admins).then(targets(deop)),
            lit("whitelist").level(Admins).then_all([
                lit("on").run(white_list_on),
                lit("off").run(white_list_off),
                lit("list").run(white_list),
                lit("add").then(targets(white_list_add)),
                lit("remove").then(targets(white_list_remove)),
                lit("reload").run(white_list_reload),
            ]),
            lit("save-all").level(Owners).run(save_all).then(lit("flush").run(save_all)),
            lit("save-off").level(Owners).run(save_off),
            lit("save-on").level(Owners).run(save_on),
            lit("stop").level(Owners).run(stop),
            lit("setidletimeout").level(Admins).then(arg("minutes", Ty::Int(0, i32::MAX)).run(set_idle_timeout)),
            lit("transfer").level(Admins).then(
                arg("hostname", Ty::Str).run(transfer).then(arg("port", Ty::Int(1, 65535)).run(transfer).then(arg("players", Ty::PLAYERS).run(transfer))),
            ),
        ]);
    }
    all
}

// ---------------- 共用 ----------------

fn server<'a>(c: &'a mut Ctx) -> Res<&'a mut dyn ServerHost> {
    c.host.server().ok_or_else(|| not_yet("没有服务器"))
}

fn fail<T>(key: &'static str) -> Res<T> {
    Err(err(key, &[]))
}

fn text(s: &str) -> Text {
    Text::Literal(s.to_owned())
}

/// `CommandSourceStack.getTextName`
fn source_name(c: &Ctx, s: &Source) -> String {
    s.entity.map_or_else(|| s.own_name().into(), |e| crate::commands::entity::plain_name(c.cmds, c.host, e))
}

/// `Player.getDisplayName`
fn display_name(c: &Ctx, name: &str) -> Text {
    match c.cmds.scoreboard.team_of(name) {
        Some((_, t)) => t.format(name.into()),
        None => name.into(),
    }
}

/// 这几个玩家的名字和 UUID。
fn profiles_of(c: &Ctx, who: Vec<EntityId>) -> Vec<NameAndId> {
    let one = |e| match e {
        EntityId::Player(n) => c.cmds.person(n).map(|m| NameAndId { id: m.id(), name: m.name.clone() }),
        _ => None,
    };
    who.into_iter().filter_map(one).collect()
}

/// `EntityArgument.getPlayers`
fn players(c: &mut Ctx, s: &Source, a: &Args, name: &str) -> Res<Vec<NameAndId>> {
    let who = c.players(s, a.target(name)?)?;
    Ok(profiles_of(c, who))
}

/// `GameProfileArgument.getGameProfiles`
fn profiles(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<NameAndId>> {
    match a.profiles("targets")? {
        Profiles::Name(name) => server(c)?.find_profile(name).map(|p| vec![p]).ok_or_else(|| err("argument.player.unknown", &[])),
        Profiles::Selector(selector) => {
            let who = c.players(s, selector)?;
            Ok(profiles_of(c, who))
        }
    }
}

/// 参数 `reason`；没写是空。封禁名单里存的是字，用服务端的语言（`getString`）。
fn reason(c: &mut Ctx, s: &Source, a: &Args) -> Res<Option<String>> {
    let Some(m) = a.opt_message("reason") else { return Ok(None) };
    let text = c.message_text(s, m)?;
    Ok(Some(text.render(&|k, a| c.host.translate(k, a))))
}

/// `BanListEntry.getReasonMessage`
fn reason_message(reason: Option<&str>) -> Text {
    reason.map_or_else(|| Text::translatable("multiplayer.disconnect.banned.reason.default", &[]), text)
}

/// `MinecraftServer.kickUnlistedPlayers`：只看名单，管理员不在里面也踢。
fn kick_unlisted(c: &mut Ctx) -> Res<()> {
    let players = c.host.players();
    let server = server(c)?;
    if server.enforce_white_list() && server.using_white_list() {
        for (id, name) in players {
            if !server.is_white_listed(&NameAndId { id, name }) {
                server.disconnect(id, Text::translatable("multiplayer.disconnect.not_whitelisted", &[]));
            }
        }
    }
    Ok(())
}

/// 对名单里还不是这样的每个人做一遍；一个都没有是错。返回做了几个。
fn change(
    c: &mut Ctx,
    s: &Source,
    a: &Args,
    already: fn(&mut dyn ServerHost, &NameAndId) -> bool,
    apply: fn(&mut dyn ServerHost, &NameAndId),
    [success, failed]: [&'static str; 2],
) -> Res<i32> {
    let mut count = 0;
    for who in profiles(c, s, a)? {
        let server = server(c)?;
        if !already(server, &who) {
            apply(server, &who);
            count += 1;
            c.success_admins(s, success, vec![Text::Literal(who.name)]);
        }
    }
    if count == 0 { fail(failed) } else { Ok(count) }
}

// ---------------- 封禁 ----------------

fn ban(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (targets, reason, source) = (profiles(c, s, a)?, reason(c, s, a)?, source_name(c, s));
    let mut count = 0;
    for who in targets {
        let server = server(c)?;
        if server.is_banned(&who) {
            continue;
        }
        server.ban(&who, &source, reason.as_deref());
        count += 1;
        c.success_admins(s, "commands.ban.success", vec![text(&who.name), reason_message(reason.as_deref())]);
        // 不在线的什么也不做
        self::server(c)?.disconnect(who.id, Text::translatable("multiplayer.disconnect.banned", &[]));
    }
    if count == 0 { fail("commands.ban.failed") } else { Ok(count) }
}

fn ban_ip(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (target, reason, source) = (a.str("target")?, reason(c, s, a)?, source_name(c, s));
    let players = c.host.players();
    let ip = if target.parse::<IpAddr>().is_ok() {
        target.to_owned()
    } else {
        let player = players.iter().find(|p| p.1.eq_ignore_ascii_case(target));
        let address = player.map(|p| p.0).and_then(|id| c.host.server()?.address(id));
        address.ok_or_else(|| err("commands.banip.invalid", &[]))?
    };
    let server = server(c)?;
    if server.is_ip_banned(&ip) {
        return fail("commands.banip.failed");
    }
    let hit: Vec<_> = players.into_iter().filter(|p| server.address(p.0).as_deref() == Some(&*ip)).collect();
    server.ban_ip(&ip, &source, reason.as_deref());
    c.success_admins(s, "commands.banip.success", vec![text(&ip), reason_message(reason.as_deref())]);
    let count = hit.len() as i32;
    if count > 0 {
        let names = Text::list(hit.iter().map(|p| display_name(c, &p.1)));
        c.success_admins(s, "commands.banip.info", texts![count, names]);
    }
    for (id, _) in hit {
        self::server(c)?.disconnect(id, Text::translatable("multiplayer.disconnect.ip_banned", &[]));
    }
    Ok(count)
}

fn ban_list(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let server = server(c)?;
    let mut list: Vec<Ban> = if a.has("ips") { Vec::new() } else { server.bans() };
    if !a.has("players") {
        list.extend(server.ip_bans());
    }
    if list.is_empty() {
        c.success(s, "commands.banlist.none", &[]);
    } else {
        c.success(s, "commands.banlist.list", &[&list.len().to_string()]);
    }
    for b in &list {
        let args = vec![text(&b.name), text(&b.source), reason_message(b.reason.as_deref())];
        c.tell_success(s, Text::with("commands.banlist.entry", args));
    }
    Ok(list.len() as i32)
}

fn pardon(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    change(c, s, a, |h, p| !h.is_banned(p), |h, p| h.pardon(p), ["commands.pardon.success", "commands.pardon.failed"])
}

fn pardon_ip(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let ip = a.str("target")?;
    if ip.parse::<IpAddr>().is_err() {
        return fail("commands.pardonip.invalid");
    }
    let server = server(c)?;
    if !server.is_ip_banned(ip) {
        return fail("commands.pardonip.failed");
    }
    server.pardon_ip(ip);
    c.success_admins(s, "commands.pardonip.success", vec![text(ip)]);
    Ok(1)
}

// ---------------- 管理员、踢人、白名单 ----------------

fn op(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    change(c, s, a, |h, p| h.is_op(p), |h, p| h.op(p), ["commands.op.success", "commands.op.failed"])
}

fn deop(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let count = change(c, s, a, |h, p| !h.is_op(p), |h, p| h.deop(p), ["commands.deop.success", "commands.deop.failed"])?;
    kick_unlisted(c)?;
    Ok(count)
}

fn kick(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let targets = players(c, s, a, "targets")?;
    let reason = match a.opt_message("reason") {
        Some(m) => c.message_text(s, m)?,
        None => Text::translatable("multiplayer.disconnect.kicked", &[]),
    };
    let lan = c.host.published().is_some();
    if !lan && !c.host.server().is_some_and(|h| h.is_published()) {
        return fail("commands.kick.singleplayer.failed");
    }
    let mut count = 0;
    for who in targets {
        // 单人里选得到的只有房主自己
        let Some(server) = c.host.server() else { continue };
        if server.is_owner(who.id) {
            continue;
        }
        server.disconnect(who.id, reason.clone());
        let name = display_name(c, &who.name);
        c.success_admins(s, "commands.kick.success", vec![name, reason.clone()]);
        count += 1;
    }
    if count == 0 { fail("commands.kick.owner.failed") } else { Ok(count) }
}

fn white_list_on(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let server = server(c)?;
    if server.using_white_list() {
        return fail("commands.whitelist.alreadyOn");
    }
    server.set_using_white_list(true);
    c.success_admins(s, "commands.whitelist.enabled", Vec::new());
    kick_unlisted(c)?;
    Ok(1)
}

fn white_list_off(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let server = server(c)?;
    if !server.using_white_list() {
        return fail("commands.whitelist.alreadyOff");
    }
    server.set_using_white_list(false);
    c.success_admins(s, "commands.whitelist.disabled", Vec::new());
    Ok(1)
}

fn white_list(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let names = server(c)?.white_list();
    if names.is_empty() {
        c.success(s, "commands.whitelist.none", &[]);
    } else {
        c.success(s, "commands.whitelist.list", &[&names.len().to_string(), &names.join(", ")]);
    }
    Ok(names.len() as i32)
}

fn white_list_add(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let keys = ["commands.whitelist.add.success", "commands.whitelist.add.failed"];
    change(c, s, a, |h, p| h.is_white_listed(p), |h, p| h.white_list_add(p), keys)
}

fn white_list_remove(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let keys = ["commands.whitelist.remove.success", "commands.whitelist.remove.failed"];
    let count = change(c, s, a, |h, p| !h.is_white_listed(p), |h, p| h.white_list_remove(p), keys)?;
    kick_unlisted(c)?;
    Ok(count)
}

fn white_list_reload(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    server(c)?.reload_white_list();
    c.success_admins(s, "commands.whitelist.reloaded", Vec::new());
    kick_unlisted(c)?;
    Ok(1)
}

// ---------------- 存盘、停服、空闲、转服 ----------------

fn save_all(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.success(s, "commands.save.saving", &[]);
    if !server(c)?.save_everything(a.has("flush")) {
        return fail("commands.save.failed");
    }
    c.success_admins(s, "commands.save.success", Vec::new());
    Ok(1)
}

fn save_off(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    if !server(c)?.set_auto_save(false) {
        return fail("commands.save.alreadyOff");
    }
    c.success_admins(s, "commands.save.disabled", Vec::new());
    Ok(1)
}

fn save_on(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    if !server(c)?.set_auto_save(true) {
        return fail("commands.save.alreadyOn");
    }
    c.success_admins(s, "commands.save.enabled", Vec::new());
    Ok(1)
}

fn stop(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    c.success_admins(s, "commands.stop.stopping", Vec::new());
    server(c)?.halt();
    Ok(1)
}

fn set_idle_timeout(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let minutes = a.int("minutes")?;
    server(c)?.set_idle_timeout(minutes);
    if minutes > 0 {
        c.success_admins(s, "commands.setidletimeout.success", vec![text(&minutes.to_string())]);
    } else {
        c.success_admins(s, "commands.setidletimeout.success.disabled", Vec::new());
    }
    Ok(minutes)
}

fn transfer(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (host, port) = (a.str("hostname")?, a.opt_int("port").unwrap_or(DEFAULT_PORT));
    let who = c.players_or_self(s, a, "players")?;
    let targets = profiles_of(c, who);
    for who in &targets {
        server(c)?.transfer(who.id, host, port);
    }
    let (host, port) = (text(host), text(&port.to_string()));
    match targets.as_slice() {
        [one] => c.success_admins(s, "commands.transfer.success.single", vec![display_name(c, &one.name), host, port]),
        many => c.success_admins(s, "commands.transfer.success.multiple", vec![text(&many.len().to_string()), host, port]),
    }
    Ok(targets.len() as i32)
}
