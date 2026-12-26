//! 从在线的玩家里选（openspec 变更 commands-admin，design.md D2）。引擎里只有一个玩家实体，专用服务器上却有好几个人，
//! 所以那里只按名字、编号算得出来的条件选；要看位置之类的报错，不猜。

use super::{Order, Selector, Test};
use crate::commands::entity::{EType, EntityId};
use crate::commands::exec::not_yet;
use crate::commands::server::NameAndId;
use crate::commands::source::Source;
use crate::commands::{Commands, Host, entities, err};
use crate::hooks::command::{CommandError, PermissionLevel};

type Res<T> = Result<T, CommandError>;

impl Selector {
    /// `findPlayers`，次序同 [`Host::players`]。
    pub fn find_online(&self, c: &mut Commands, host: &mut dyn Host, s: &Source) -> Res<Vec<NameAndId>> {
        let players: Vec<NameAndId> = host.players().into_iter().map(|(id, name)| NameAndId { id, name }).collect();
        let me = c.me.id();
        if host.server().is_none() {
            let found = !self.find(c, host, s, true)?.is_empty();
            return Ok(players.into_iter().filter(|p| found && p.id == me).collect());
        }
        if self.at && s.level < PermissionLevel::Gamemasters {
            return Err(err("argument.entity.selector.not_allowed", &[]));
        }
        if let Some(name) = &self.name {
            return Ok(players.into_iter().find(|p| p.name.eq_ignore_ascii_case(name)).into_iter().collect());
        }
        if let Some(uuid) = self.uuid {
            let id = entities::join(uuid);
            return Ok(players.into_iter().filter(|p| p.id == id).collect());
        }
        if self.needs_world() {
            return Err(not_yet("服务器上按位置、模式、标签、NBT、进度选玩家"));
        }
        let executor = (s.entity == Some(EntityId::Player)).then_some(me);
        let mut found: Vec<_> = players.into_iter().filter(|p| (!self.current || Some(p.id) == executor) && self.fits_name(c, &p.name)).collect();
        if found.len() > self.limit {
            match self.order {
                Order::Arbitrary => {}
                Order::Random => {
                    for i in (1..found.len()).rev() {
                        found.swap(i, host.level_mut().int(i as i32 + 1) as usize);
                    }
                }
                // 离执行者最近的是他自己，别的要有位置才知道
                Order::Nearest if self.limit == 1 && self.origin == [None; 3] && found.iter().any(|p| Some(p.id) == executor) => {
                    found.retain(|p| Some(p.id) == executor);
                }
                Order::Nearest | Order::Furthest => return Err(not_yet("服务器上按远近选玩家")),
            }
            found.truncate(self.limit);
        }
        Ok(found)
    }

    fn needs_world(&self) -> bool {
        self.distance.is_some()
            || self.level.is_some()
            || self.delta.iter().any(Option::is_some)
            || self.rot.iter().any(Option::is_some)
            || !self.nbt.is_empty()
            || self.tests.iter().any(|t| matches!(t, Test::Tag(..) | Test::Mode(..) | Test::Advancements(..)))
    }

    fn fits_name(&self, c: &Commands, name: &str) -> bool {
        self.names.iter().all(|(n, not)| (n == name) != *not)
            && self.tests.iter().all(|t| match t {
                Test::Kind(set, not) => set.has(EType::Player) != *not,
                Test::Scores(list) => list.iter().all(|(o, b)| c.scoreboard.get(name, o).is_some_and(|v| b.has(v))),
                Test::Team(team, not) => (c.scoreboard.team_of(name).map_or("", |t| t.0) == team) != *not,
                // `needs_world` 挡掉了
                Test::Tag(..) | Test::Mode(..) | Test::Advancements(..) => false,
            })
    }
}
