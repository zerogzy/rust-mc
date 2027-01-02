//! 给玩家看的、听的：`say`、`tellraw`、`title`、`playsound`、`particle`，照抄原版 26.3 `SayCommand`、`TellRawCommand`、
//! `TitleCommand`、`PlaySoundCommand`、`ParticleCommand`。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::entity::{self, EntityId};
use crate::commands::exec::{Ctx, Tally, Who};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{Titled, component, err};
use crate::hooks::command::Text;
use crate::level::{Event, Level};
use crate::particle::ParticleCmd;
use glam::DVec3;

pub fn nodes() -> Vec<Node> {
    let text = |k: &'static str| lit(k).then(arg("title", Ty::Component).run(title));
    let time = |k: &'static str| arg(k, Ty::Time(0));
    let sources = Level::SOUND_SOURCES;
    let stop = |n: Node| n.then(arg("sound", Ty::Id).run(stopsound));
    let sound_args = || {
        let last = arg("pitch", Ty::Float(0.0, 2.0)).run(playsound).then(arg("minVolume", Ty::Float(0.0, 1.0)).run(playsound));
        arg("targets", Ty::PLAYERS).run(playsound).then(arg("pos", Ty::Vec3).run(playsound).then(arg("volume", Ty::Float(0.0, f32::MAX)).run(playsound).then(last)))
    };
    let view = |k: &'static str| lit(k).run(particle).then(arg("viewers", Ty::PLAYERS).run(particle));
    vec![
        lit("say").then(arg("message", Ty::Message).run(say)),
        lit("tellraw").then(arg("targets", Ty::PLAYERS).then(arg("message", Ty::Component).run(tellraw))),
        lit("title").then(
            arg("targets", Ty::PLAYERS)
                .then(lit("clear").run(title))
                .then(lit("reset").run(title))
                .then(text("title"))
                .then(text("subtitle"))
                .then(text("actionbar"))
                .then(lit("times").then(time("fadeIn").then(time("stay").then(time("fadeOut").run(title))))),
        ),
        lit("playsound").then(arg("sound", Ty::Id).run(playsound).then_all(sources.map(|k| lit(k).run(playsound).then(sound_args())))),
        // 只写 `*` 不行，后面要有声音
        lit("stopsound").then(arg("targets", Ty::PLAYERS).run(stopsound).then(stop(lit("*"))).then_all(sources.map(|k| stop(lit(k).run(stopsound))))),
        lit("particle").then(arg("name", Ty::Particle).run(particle).then(arg("pos", Ty::Vec3).run(particle).then(arg("delta", Ty::Delta).then(
            arg("speed", Ty::Float(0.0, f32::MAX)).then(arg("count", Ty::Int(0, i32::MAX)).run(particle).then(view("force")).then(view("normal"))),
        )))),
    ]
}

fn say(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let text = c.message_text(s, a.message("message")?)?;
    let who = s.name(c.cmds, c.host);
    c.host.broadcast(Text::with("chat.type.announcement", vec![who, text]));
    Ok(1)
}

fn tellraw(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players(s, a.target("targets")?)?;
    // 每个人各算一遍：执行者不变，分数里的 `*` 是收的人
    for &e in &who {
        let text = component::resolve_for(c, s, a.tag("message")?, e)?;
        c.on(e, |c| c.host.message(text))?;
    }
    Ok(who.len() as i32)
}

fn title(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players(s, a.target("targets")?)?;
    let mut tally = Tally::default();
    let mut said = ["", ""];
    for &e in &who {
        let (cmd, keys) = if let Some(t) = a.opt_tag("title") {
            let text = component::resolve_for(c, s, t, e)?;
            if a.has("subtitle") {
                (Titled::Subtitle(text), ["commands.title.show.subtitle.single", "commands.title.show.subtitle.multiple"])
            } else if a.has("actionbar") {
                (Titled::Actionbar(text),["commands.title.show.actionbar.single", "commands.title.show.actionbar.multiple"])
            } else {
                (Titled::Title(text),["commands.title.show.title.single", "commands.title.show.title.multiple"])
            }
        } else if a.has("clear") {
            (Titled::Clear,["commands.title.cleared.single", "commands.title.cleared.multiple"])
        } else if a.has("reset") {
            (Titled::Reset,["commands.title.reset.single", "commands.title.reset.multiple"])
        } else {
            (Titled::Times(a.int("fadeIn")?, a.int("stay")?, a.int("fadeOut")?), ["commands.title.times.single", "commands.title.times.multiple"])
        };
        c.on(e, |c| c.host.title(cmd))?;
        said = keys;
        tally.add(Who::Entity(e), 1);
    }
    tally.send(c, s, None, said, |who, _| vec![who.clone()])
}

fn playsound(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players_or_self(s, a, "targets")?;
    let sound = a.str("sound")?;
    let at = a.opt_coords("pos").map_or(s.pos, |p| p.pos(s, c.host));
    let loud = a.opt_num("volume").unwrap_or(1.0);
    // SoundEvent.getRange
    let range = if loud > 1.0 { 16.0 * loud } else { 16.0 };
    let min = a.opt_num("minVolume").unwrap_or(0.0);
    let mut tally = Tally::default();
    // 引擎的声音没有收的人，附近都听得到：同一处的只放一遍
    let mut plays: Vec<(DVec3, f64)> = Vec::new();
    for e in who {
        let Some(me) = entity::get(c.cmds, c.host, e).map(|e| e.pos) else { continue };
        let d = at - me;
        let play = if d.length_squared() <= range * range {
            (at, loud)
        } else if min > 0.0 {
            // 太远：写了最小音量的放在两格以外
            (me + d.normalize() * 2.0, min)
        } else {
            continue;
        };
        if !plays.contains(&play) {
            plays.push(play);
        }
        tally.add(Who::Entity(e), 1);
    }
    let pitch = a.opt_num("pitch").unwrap_or(1.0) as f32;
    let name = sound.strip_prefix("minecraft:").unwrap_or(sound);
    // 没写类别是 master
    let source = source_of(a).unwrap_or(0);
    for (pos, volume) in plays {
        c.host.level_mut().events.push(Event::Play { pos, name: name.to_string(), volume: volume as f32, pitch, source });
    }
    let keys = ["commands.playsound.success.single", "commands.playsound.success.multiple"];
    tally.send(c, s, Some("commands.playsound.failed"), keys, |who, _| texts![sound, who])
}

/// 写了哪个声音类别。
fn source_of(a: &Args) -> Option<u8> {
    Level::SOUND_SOURCES.iter().position(|k| a.has(k)).map(|i| i as u8)
}

/// `StopSoundCommand`
fn stopsound(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players(s, a.target("targets")?)?;
    let (source, sound) = (source_of(a), a.opt_str("sound").map(str::to_string));
    // 事件是整个世界收的，几个目标在同一个世界只发一次
    let mut sent = Vec::new();
    for &e in &who {
        c.on(e, |c| {
            let here = c.host.level().dimension;
            if !sent.contains(&here) {
                sent.push(here);
                c.host.level_mut().events.push(Event::StopSound { source, name: sound.clone() });
            }
        })?;
    }
    let kind = source.map(|i| Level::SOUND_SOURCES[i as usize]);
    match (kind, &sound) {
        (Some(k), Some(n)) => c.success(s, "commands.stopsound.success.source.sound", &[n, k]),
        (Some(k), None) => c.success(s, "commands.stopsound.success.source.any", &[k]),
        (None, Some(n)) => c.success(s, "commands.stopsound.success.sourceless.sound", &[n]),
        (None, None) => c.success(s, "commands.stopsound.success.sourceless.any", &[]),
    }
    Ok(who.len() as i32)
}

fn particle(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let viewers = match a.opt_target("viewers") {
        Some(t) => c.players(s, t)?,
        None => c.host.ids().into_iter().map(EntityId::Player).collect(),
    };
    let what = a.particle("name")?;
    let pos = a.opt_coords("pos").map_or(s.pos, |p| p.pos(s, c.host));
    // ServerLevel.sendParticles：看得见的距离按玩家所在的格子算
    let far = if a.has("force") { 512.0 } else { 32.0 };
    let sees = |e: &&EntityId| entity::get(c.cmds, c.host, **e).is_some_and(|e| (e.pos.floor() + 0.5).distance_squared(pos) < far * far);
    let seen = viewers.iter().filter(sees).count() as i32;
    if seen == 0 {
        return Err(err("commands.particle.failed", &[]));
    }
    let dist = a.opt_coords("delta").map_or(DVec3::ZERO, |p| p.pos(s, c.host));
    let (count, speed) = (a.opt_int("count").unwrap_or(0) as u32, a.opt_num("speed").unwrap_or(0.0));
    let cmd = ParticleCmd { particle: what.id, color: what.color, scale: what.scale, thing: what.thing, pos, count, dist, speed };
    c.host.level_mut().events.push(Event::Particles(cmd));
    c.success(s, "commands.particle.success", &[what.id.as_str()]);
    Ok(seen)
}
