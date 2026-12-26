//! 给玩家看的、听的：`say`、`tellraw`、`title`、`playsound`、`particle`，照抄原版 26.3 `SayCommand`、`TellRawCommand`、
//! `TitleCommand`、`PlaySoundCommand`、`ParticleCommand`。

use super::Res;
use crate::commands::args::{Message, Ty};
use crate::commands::entity::EntityId;
use crate::commands::exec::{Ctx, Tally, Who};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{TitleCmd, component, err};
use crate::level::Event;
use crate::particle::ParticleCmd;
use glam::DVec3;

pub fn nodes() -> Vec<Node> {
    let text = |k: &'static str| lit(k).then(arg("title", Ty::Component).run(title));
    let time = |k: &'static str| arg(k, Ty::Time(0));
    let sources = ["master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient", "voice", "ui"];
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
        lit("particle").then(arg("name", Ty::Particle).run(particle).then(arg("pos", Ty::Vec3).run(particle).then(arg("delta", Ty::Delta).then(
            arg("speed", Ty::Float(0.0, f32::MAX)).then(arg("count", Ty::Int(0, i32::MAX)).run(particle).then(view("force")).then(view("normal"))),
        )))),
    ]
}

/// 只有一个玩家时的反馈。
fn tell(c: &mut Ctx, s: &Source, keys: [&'static str; 2], args: impl Fn(&str) -> Vec<String>) -> Res<i32> {
    let mut tally = Tally::default();
    tally.add(Who::Entity(EntityId::Player), 1);
    tally.send(c, s, None, keys, |who, _| args(who))
}

/// 消息里的选择器换成名字（`MessageArgument.Message.resolveComponent`）。
pub fn message_text(c: &mut Ctx, s: &Source, m: &Message) -> Res<String> {
    let mut text = String::new();
    let mut from = 0;
    for (start, end, sel) in &m.parts {
        text.extend(&m.text[from..*start]);
        let names: Vec<String> = c.find(s, sel)?.into_iter().map(|e| c.name(e)).collect();
        text.push_str(&names.join(", "));
        from = *end;
    }
    text.extend(&m.text[from..]);
    Ok(text)
}

fn say(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let text = message_text(c, s, a.message("message")?)?;
    let who = s.name(c.cmds, c.host);
    let line = c.host.translate("chat.type.announcement", &[who, text]);
    c.host.message(line, None);
    Ok(1)
}

fn tellraw(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("targets")?)?;
    let (text, color) = component::resolve(c, s, a.tag("message")?)?;
    c.host.message(text, color);
    Ok(1)
}

fn title(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("targets")?)?;
    let (cmd, keys) = if let Some(t) = a.opt_tag("title") {
        let (text, color) = component::resolve(c, s, t)?;
        if a.has("subtitle") {
            (TitleCmd::Subtitle(text, color), ["commands.title.show.subtitle.single", "commands.title.show.subtitle.multiple"])
        } else if a.has("actionbar") {
            (TitleCmd::Actionbar(text, color), ["commands.title.show.actionbar.single", "commands.title.show.actionbar.multiple"])
        } else {
            (TitleCmd::Title(text, color), ["commands.title.show.title.single", "commands.title.show.title.multiple"])
        }
    } else if a.has("clear") {
        (TitleCmd::Clear, ["commands.title.cleared.single", "commands.title.cleared.multiple"])
    } else if a.has("reset") {
        (TitleCmd::Reset, ["commands.title.reset.single", "commands.title.reset.multiple"])
    } else {
        (TitleCmd::Times(a.int("fadeIn")?, a.int("stay")?, a.int("fadeOut")?), ["commands.title.times.single", "commands.title.times.multiple"])
    };
    c.host.title(cmd);
    tell(c, s, keys, |who| vec![who.to_string()])
}

fn playsound(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.player_or_self(s, a, "targets")?;
    let sound = a.str("sound")?;
    let mut pos = a.opt_coords("pos").map_or(s.pos, |p| p.pos(s, c.host));
    let mut volume = a.opt_num("volume").unwrap_or(1.0);
    // SoundEvent.getRange
    let range = if volume > 1.0 { 16.0 * volume } else { 16.0 };
    let me = c.host.player().pos;
    let d = pos - me;
    if d.length_squared() > range * range {
        // 太远：没写最小音量就听不到，写了的放在两格以外
        let min = a.opt_num("minVolume").unwrap_or(0.0);
        if min <= 0.0 {
            return Err(err("commands.playsound.failed", &[]));
        }
        (pos, volume) = (me + d.normalize() * 2.0, min);
    }
    let pitch = a.opt_num("pitch").unwrap_or(1.0) as f32;
    c.host.level_mut().sound_at(pos, sound.strip_prefix("minecraft:").unwrap_or(sound), volume as f32, pitch);
    tell(c, s, ["commands.playsound.success.single", "commands.playsound.success.multiple"], |who| vec![sound.to_string(), who.to_string()])
}

fn particle(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    if let Some(t) = a.opt_target("viewers") {
        c.players(s, t)?;
    }
    let what = a.particle("name")?;
    let pos = a.opt_coords("pos").map_or(s.pos, |p| p.pos(s, c.host));
    // ServerLevel.sendParticles：看得见的距离按玩家所在的格子算
    let far = if a.has("force") { 512.0 } else { 32.0 };
    if (c.host.player().pos.floor() + 0.5).distance_squared(pos) >= far * far {
        return Err(err("commands.particle.failed", &[]));
    }
    let dist = a.opt_coords("delta").map_or(DVec3::ZERO, |p| p.pos(s, c.host));
    let (count, speed) = (a.opt_int("count").unwrap_or(0) as u32, a.opt_num("speed").unwrap_or(0.0));
    let cmd = ParticleCmd { particle: what.id, color: what.color, scale: what.scale, thing: what.thing, pos, count, dist, speed };
    c.host.level_mut().events.push(Event::Particles(cmd));
    c.success(s, "commands.particle.success", &[what.id.as_str()]);
    Ok(1)
}
