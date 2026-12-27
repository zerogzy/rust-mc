//! 队伍，照原版 26.3 `world/scores/PlayerTeam`、`Scoreboard` 里和队伍有关的部分（openspec 变更 commands-scoreboard design.md D2）。
//! 成员按记分板里的名字记：玩家是名字，别的实体是 UUID。

use super::component;
use super::entity::EntityId;
use super::scoreboard::Scoreboard;
use super::{Commands, Host};
use crate::mob::teams::CollisionRule;
use crate::text::Text;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// `Team.Visibility`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Visibility {
    #[default]
    Always,
    Never,
    HideForOtherTeams,
    HideForOwnTeam,
}

impl Visibility {
    pub fn name(self) -> &'static str {
        match self {
            Visibility::Always => "always",
            Visibility::Never => "never",
            Visibility::HideForOtherTeams => "hideForOtherTeams",
            Visibility::HideForOwnTeam => "hideForOwnTeam",
        }
    }
}

/// 一个队伍（`PlayerTeam`）。友伤、看见隐身的队友、名牌和死亡消息的可见性只存着：要有别的玩家才用得上。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Team {
    pub display: Text,
    /// `TeamColor` 的名字。
    pub color: Option<String>,
    pub prefix: Text,
    pub suffix: Text,
    pub friendly_fire: bool,
    pub see_friendly_invisibles: bool,
    pub nametag_visibility: Visibility,
    pub death_message_visibility: Visibility,
    pub collision: CollisionRule,
    pub members: BTreeSet<String>,
}

impl Default for Team {
    fn default() -> Self {
        Self {
            display: Text::default(),
            color: None,
            prefix: Text::default(),
            suffix: Text::default(),
            friendly_fire: true,
            see_friendly_invisibles: true,
            nametag_visibility: Visibility::Always,
            death_message_visibility: Visibility::Always,
            collision: CollisionRule::Always,
            members: BTreeSet::new(),
        }
    }
}

impl Team {
    /// 给玩家看的部分，不带成员。死亡消息由服务端决定说给谁，不告诉客户端（`ClientboundSetPlayerTeamPacket.Parameters`）。
    pub(super) fn look(&self) -> Team {
        Team {
            display: self.display.clone(),
            color: self.color.clone(),
            prefix: self.prefix.clone(),
            suffix: self.suffix.clone(),
            members: BTreeSet::new(),
            death_message_visibility: Visibility::Always,
            ..*self
        }
    }

    /// [`Self::look`] 一样不一样。
    pub(super) fn looks_like(&self, o: &Team) -> bool {
        let key = |t: &Team| (t.friendly_fire, t.see_friendly_invisibles, t.nametag_visibility, t.collision);
        key(self) == key(o) && (&self.display, &self.color, &self.prefix, &self.suffix) == (&o.display, &o.color, &o.prefix, &o.suffix)
    }

    pub fn rgb(&self) -> Option<u32> {
        self.color.as_deref().and_then(component::color)
    }

    /// `getFormattedDisplayName`：`[显示名]`，队伍的颜色。
    pub fn shown(&self) -> Text {
        self.display.clone().bracketed().tinted(self.rgb())
    }

    /// `getFormattedName`：前缀、名字、后缀，没有颜色的用队伍的颜色。
    pub fn format(&self, name: Text) -> Text {
        Text::joined(vec![self.prefix.clone(), name, self.suffix.clone()]).tinted(self.rgb())
    }
}

impl Scoreboard {
    pub fn team(&self, name: &str) -> Option<&Team> {
        self.teams.get(name)
    }

    /// 这个名字在哪个队（`getPlayersTeam`）：(队名, 队伍)。
    pub fn team_of(&self, holder: &str) -> Option<(&String, &Team)> {
        self.teams.iter().find(|t| t.1.members.contains(holder))
    }

    /// `addPlayerToTeam`：先离开原来的队。没有这个队是假。
    pub(crate) fn join(&mut self, holder: &str, team: &str) -> bool {
        if !self.teams.contains_key(team) {
            return false;
        }
        self.leave(holder);
        self.teams.get_mut(team).is_some_and(|t| t.members.insert(holder.to_string()))
    }

    /// `removePlayerFromTeam`：不在队里是假。
    pub(crate) fn leave(&mut self, holder: &str) -> bool {
        self.teams.values_mut().any(|t| t.members.remove(holder))
    }
}

impl Commands {
    /// 实体在哪个队；还没有 UUID 的实体不会在队里。
    pub fn team_of(&self, id: EntityId) -> Option<(&String, &Team)> {
        if self.scoreboard.teams.is_empty() {
            return None;
        }
        self.scoreboard.team_of(&self.known_name(id)?)
    }

    /// 队伍变过了的话，把生物要看的那张表换成新的（design.md D3）。
    pub(super) fn sync_teams(&mut self, host: &mut dyn Host) {
        if !std::mem::take(&mut self.teams_changed) {
            return;
        }
        let mut table = Vec::new();
        for (i, t) in self.scoreboard.teams.values().enumerate() {
            for name in &t.members {
                let id = self.named(name).or_else(|| super::entities::parse_uuid(name).and_then(|u| self.by_uuid(u)));
                if let Some(EntityId::Player(n) | EntityId::Mob(n)) = id {
                    table.push((n, (i as u32, t.collision)));
                }
            }
        }
        host.with_mobs(&mut |mobs, _| mobs.set_teams(table.iter().copied()));
    }
}
