//! 记分板和血条（openspec 变更 net-scoreboard）。照 `ServerScoreboard`、`ServerBossEvent`：只发有显示位置的记分项。
//! 两个方向的转换都在这里，客户端的那一半在 `client/src/replica/hud.rs`。

use game::Game;
use protocol::game::scoreboard as wire;
use protocol::{Component, ConnectionHandle, Uuid};
use sim::commands::Line;
use sim::commands::display::BossBar;
use sim::commands::scoreboard::{Change, NumberFormat, ObjectiveShown, ScoreShown, Scoreboard};
use sim::commands::team::{Team, Visibility};
use sim::mob::teams::CollisionRule;

/// `ChatFormatting` 的颜色名，次序同 `TeamColor`、[`wire::DisplaySlot`] 里的队伍侧边栏。
const COLORS: [&str; 16] = [
    "black", "dark_blue", "dark_green", "dark_aqua", "dark_red", "dark_purple", "gold", "gray", "dark_gray", "blue", "green", "aqua", "red", "light_purple", "yellow", "white",
];
const VISIBILITY: [Visibility; 4] = [Visibility::Always, Visibility::Never, Visibility::HideForOtherTeams, Visibility::HideForOwnTeam];
const COLLISION: [CollisionRule; 4] = [CollisionRule::Always, CollisionRule::Never, CollisionRule::PushOtherTeams, CollisionRule::PushOwnTeam];

#[derive(Default)]
pub struct Seen {
    board: Scoreboard,
    /// 他屏幕上的血条，按他看到的次序。
    bars: Vec<Bar>,
    /// 用过几个血条的编号。
    count: u128,
}

struct Bar {
    wire: Uuid,
    /// 命令里的名字。
    id: String,
    look: wire::BossBar,
}

impl Seen {
    pub fn send(&mut self, game: &Game, to: &ConnectionHandle) {
        let engine = &game.cmd.engine;
        // 发不出去的已经断了，下一刻会收到他离开的事件；下同
        engine.scoreboard.update(&mut self.board, |c| write(c, to));
        self.bars(engine.boss_bars(), to);
    }

    fn bars<'a>(&mut self, now: impl Iterator<Item = &'a BossBar>, to: &ConnectionHandle) {
        use wire::BossEventOperation::*;
        let say = |id, operation| _ = to.send(wire::ClientboundBossEvent { id, operation });
        let now: Vec<&BossBar> = now.collect();
        self.bars.retain(|b| {
            let stays = now.iter().any(|n| n.id == b.id);
            if !stays {
                say(b.wire, Remove);
            }
            stays
        });
        for n in now {
            let look = look(n);
            let Some(b) = self.bars.iter_mut().find(|b| b.id == n.id) else {
                self.count += 1;
                say(Uuid(self.count), Add(look.clone()));
                self.bars.push(Bar { wire: Uuid(self.count), id: n.id.clone(), look });
                continue;
            };
            if b.look.progress != look.progress {
                say(b.wire, UpdateProgress(look.progress));
            }
            if b.look.name != look.name {
                say(b.wire, UpdateName(look.name.clone()));
            }
            if (b.look.color, b.look.overlay) != (look.color, look.overlay) {
                say(b.wire, UpdateStyle(look.color, look.overlay));
            }
            b.look = look;
        }
    }
}

fn look(b: &BossBar) -> wire::BossBar {
    wire::BossBar { name: component(&b.name), progress: b.progress(), color: wire::BossBarColor::ALL[b.color], overlay: wire::BossBarOverlay::ALL[b.style], properties: 0 }
}

/// 一行带颜色的字。
pub fn component(l: &Line) -> Component {
    let one = |(s, color): &(String, Option<u32>)| {
        let c = Component::literal(s.clone());
        color.map_or(c.clone(), |rgb| c.with_color(rgb))
    };
    l.0.iter().map(one).reduce(Component::append).unwrap_or_else(|| Component::literal(""))
}

/// [`component`] 的反面。
pub fn line(c: &Component) -> Line {
    fn walk(c: &Component, color: Option<u32>, out: &mut Line) {
        match c {
            Component::Literal(s) if s.is_empty() => {}
            Component::Literal(s) => out.0.push((s.clone(), color)),
            Component::Translatable { key, .. } => out.0.push((key.to_string(), color)),
            Component::Compound(parts) => parts.iter().for_each(|p| walk(p, color, out)),
            Component::Styled { color, text } => walk(text, Some(*color), out),
        }
    }
    let mut out = Line::default();
    walk(c, None, &mut out);
    out
}

/// 样式里只有颜色：没有是空的，有是三个字节。
fn format_out(f: &NumberFormat) -> wire::NumberFormat {
    match f {
        NumberFormat::Blank => wire::NumberFormat::Blank,
        NumberFormat::Fixed(l) => wire::NumberFormat::Fixed(component(l)),
        NumberFormat::Styled(c) => wire::NumberFormat::Styled(c.map_or_else(Vec::new, |c| c.to_be_bytes()[1..].to_vec()).into()),
    }
}

fn format_in(f: &wire::NumberFormat) -> NumberFormat {
    match f {
        wire::NumberFormat::Blank => NumberFormat::Blank,
        wire::NumberFormat::Fixed(c) => NumberFormat::Fixed(line(c)),
        wire::NumberFormat::Styled(b) => NumberFormat::Styled(if let [r, g, b] = b[..] { Some(u32::from_be_bytes([0, r, g, b])) } else { None }),
    }
}

/// 显示位置的名字和编号。
fn slot_out(name: &str) -> Option<wire::DisplaySlot> {
    let n = match name {
        "list" => 0,
        "sidebar" => 1,
        "below_name" => 2,
        _ => 3 + COLORS.iter().position(|c| Some(*c) == name.strip_prefix("sidebar.team."))?,
    };
    Some(wire::DisplaySlot::ALL[n])
}

fn slot_in(s: wire::DisplaySlot) -> String {
    match s as usize {
        0 => "list".into(),
        1 => "sidebar".into(),
        2 => "below_name".into(),
        n => format!("sidebar.team.{}", COLORS[n - 3]),
    }
}

fn team_out(t: &Team) -> wire::TeamParameters {
    let options = [(t.friendly_fire, wire::TeamParameters::ALLOW_FRIENDLY_FIRE), (t.see_friendly_invisibles, wire::TeamParameters::SEE_FRIENDLY_INVISIBLES)];
    wire::TeamParameters {
        display_name: component(&t.display),
        player_prefix: component(&t.prefix),
        player_suffix: component(&t.suffix),
        name_tag_visibility: wire::TeamVisibility::ALL[t.nametag_visibility as usize],
        collision_rule: wire::CollisionRule::ALL[t.collision as usize],
        color: t.color.as_ref().and_then(|c| COLORS.iter().position(|n| n == c)).map(|n| wire::TeamColor::ALL[n]),
        options: options.iter().filter(|o| o.0).map(|o| o.1).sum(),
    }
}

fn team_in(p: &wire::TeamParameters) -> Team {
    Team {
        display: line(&p.display_name),
        prefix: line(&p.player_prefix),
        suffix: line(&p.player_suffix),
        nametag_visibility: VISIBILITY[p.name_tag_visibility as usize],
        collision: COLLISION[p.collision_rule as usize],
        color: p.color.map(|c| COLORS[c as usize].into()),
        friendly_fire: p.options & wire::TeamParameters::ALLOW_FRIENDLY_FIRE != 0,
        see_friendly_invisibles: p.options & wire::TeamParameters::SEE_FRIENDLY_INVISIBLES != 0,
        ..Default::default()
    }
}

fn write(c: &Change, to: &ConnectionHandle) {
    use wire::{ObjectiveMethod, ObjectiveRenderType, TeamMethod};
    let _ = match c {
        Change::Objective { name, to: o, new } => {
            let parameters = o.as_ref().map(|o| wire::ObjectiveParameters {
                display_name: component(&o.display),
                render_type: if o.render == "hearts" { ObjectiveRenderType::Hearts } else { ObjectiveRenderType::Integer },
                number_format: o.format.as_ref().map(format_out),
            });
            let method = match parameters {
                None => ObjectiveMethod::Remove,
                Some(p) if *new => ObjectiveMethod::Add(p),
                Some(p) => ObjectiveMethod::Change(p),
            };
            to.send(wire::ClientboundSetObjective { objective_name: name.clone(), method })
        }
        Change::Slot(slot, name) => match slot_out(slot) {
            Some(slot) => to.send(wire::ClientboundSetDisplayObjective { slot, objective_name: name.clone() }),
            None => return,
        },
        Change::Score { holder, objective, to: Some(s) } => to.send(wire::ClientboundSetScore {
            owner: holder.clone(),
            objective_name: objective.clone(),
            score: s.value,
            display: s.display.as_ref().map(component),
            number_format: s.format.as_ref().map(format_out),
        }),
        Change::Score { holder, objective, to: None } => to.send(wire::ClientboundResetScore { owner: holder.clone(), objective_name: Some(objective.clone()) }),
        Change::Team { name, to: t, new } => {
            let method = match t.as_ref().map(team_out) {
                None => TeamMethod::Remove,
                Some(parameters) if *new => TeamMethod::Add { parameters, players: Vec::new() },
                Some(p) => TeamMethod::Change(p),
            };
            to.send(wire::ClientboundSetPlayerTeam { name: name.clone(), method })
        }
        Change::Members { team, join, who } => {
            // 一个包装不下的分几次
            for who in who.chunks(4096) {
                let method = if *join { TeamMethod::Join(who.to_vec()) } else { TeamMethod::Leave(who.to_vec()) };
                let _ = to.send(wire::ClientboundSetPlayerTeam { name: team.clone(), method });
            }
            return;
        }
    };
}

/// 记分板的包说的是改哪里；不是这一类的包是 None。
pub fn read(p: &protocol::Received) -> Option<Vec<Change>> {
    use wire::{ObjectiveMethod, ObjectiveRenderType, TeamMethod};
    if let Some(p) = p.get::<wire::ClientboundSetObjective>() {
        let (to, new) = match &p.method {
            ObjectiveMethod::Remove => (None, false),
            ObjectiveMethod::Add(o) => (Some(o), true),
            ObjectiveMethod::Change(o) => (Some(o), false),
        };
        let to = to.map(|o| ObjectiveShown {
            display: line(&o.display_name),
            render: if o.render_type == ObjectiveRenderType::Hearts { "hearts" } else { "integer" }.into(),
            format: o.number_format.as_ref().map(format_in),
        });
        return Some(vec![Change::Objective { name: p.objective_name.clone(), to, new }]);
    }
    if let Some(p) = p.get::<wire::ClientboundSetDisplayObjective>() {
        return Some(vec![Change::Slot(slot_in(p.slot), p.objective_name.clone())]);
    }
    if let Some(p) = p.get::<wire::ClientboundSetScore>() {
        let to = ScoreShown { value: p.score, display: p.display.as_ref().map(line), format: p.number_format.as_ref().map(format_in) };
        return Some(vec![Change::Score { holder: p.owner.clone(), objective: p.objective_name.clone(), to: Some(to) }]);
    }
    if let Some(p) = p.get::<wire::ClientboundResetScore>() {
        // 我们的服务端总写明是哪一项
        let one = |objective: &String| Change::Score { holder: p.owner.clone(), objective: objective.clone(), to: None };
        return Some(p.objective_name.iter().map(one).collect());
    }
    let p = p.get::<wire::ClientboundSetPlayerTeam>()?;
    let team = |to, new| Change::Team { name: p.name.clone(), to, new };
    let members = |join, who: &Vec<String>| Change::Members { team: p.name.clone(), join, who: who.clone() };
    Some(match &p.method {
        TeamMethod::Add { parameters, players } => vec![team(Some(team_in(parameters)), true), members(true, players)],
        TeamMethod::Remove => vec![team(None, false)],
        TeamMethod::Change(t) => vec![team(Some(team_in(t)), false)],
        TeamMethod::Join(who) => vec![members(true, who)],
        TeamMethod::Leave(who) => vec![members(false, who)],
    })
}
