//! 一局里的几个玩家（openspec 变更 multi-player）。
//!
//! `Game` 的 `player`、`inv` 这些每人一份的字段，装的是正轮到的那个人；别人的在 [`Game::others`]。
//! [`Game::as_player`] 把一个人换上来，跑完换回去。平时换在上面的是 0 号位的那个人（单人就是他自己）。

use crate::{Game, Out};
use sim::hooks::command::PermissionLevel;
use sim::mob::{PLAYER, player_id};
use sim::player::{GameMode, Player};
use std::mem::swap;

/// 在场的一个人（[`Game::people`]）。
pub struct Person<'a> {
    pub id: u32,
    pub me: &'a sim::commands::Me,
    pub player: &'a Player,
    pub inv: &'a crate::inventory::Inventory,
    /// 见 [`crate::interact::Interact::swings`]。
    pub swings: (u32, u32),
}

/// 一个玩家的东西。字段和 [`Game`] 里同名的一一对应，意思写在那边。
pub struct Someone {
    pub id: u32,
    pub present: bool,
    pub player: Player,
    pub inv: crate::inventory::Inventory,
    pub spawned: bool,
    pub settle: bool,
    pub search: Option<std::time::Instant>,
    pub seek: Option<crate::spawn::Search>,
    pub respawning: bool,
    pub spawn: Option<(glam::IVec3, f32)>,
    pub spawn_forced: Option<f32>,
    pub sleep: Option<(glam::IVec3, u32)>,
    pub sleep_timer: u32,
    pub morning: bool,
    pub ride: Option<u32>,
    pub hands_on: crate::interact::Interact,
    pub seat: Option<crate::body::Seat>,
    pub belt_split: Vec<(glam::IVec3, u8)>,
    pub belt_chute: (Option<glam::IVec3>, u64, u64),
    pub pack_work: crate::pack_work::Work,
    pub told: std::collections::BTreeSet<String>,
    pub life: sim::hooks::Life,
    pub out: Vec<Out>,
    pub menu: crate::menu::Container,
    pub menu_id: i32,
    pub pack: Option<crate::menu::pack::PackMenu>,
    pub ui_out: Vec<crate::menu::UiOut>,
    pub who: String,
    pub shows: Vec<crate::Show>,
    pub arms: crate::guns::Arms,
    pub builds: crate::effortless::History,
    pub built: Option<crate::effortless::Built>,
    pub gear: crate::gear::Gear,
    pub charge: u32,
    pub client: crate::step::Client,
    pub walks: Option<crate::walk::Walk>,
    pub looks: Option<Vec<(u32, u8)>>,
    pub op: Option<PermissionLevel>,
    /// 命令里的名字和 UUID，聊天栏、标题（`Game::cmd` 里的那几样）。
    pub me: sim::commands::Me,
    pub chat: Vec<sim::hooks::command::Text>,
    pub titles: Vec<sim::commands::Titled>,
    pub dialogs: Vec<Option<std::sync::Arc<sim::commands::dialog::Dialog>>>,
    /// 命令引擎里他的那一份：进度、学会的配方、附在谁身上看。
    pub own: sim::commands::Own,
    /// 末影箱；正换在上面的人的在 `Level::ender`。
    pub ender: Vec<sim::item::Slot>,
}

impl Someone {
    /// 新来的一个人，还没落脚。
    pub fn new(me: sim::commands::Me, mode: GameMode) -> Self {
        Self {
            id: PLAYER,
            present: true,
            player: Player::new(glam::DVec3::ZERO, mode),
            inv: Default::default(),
            spawned: false,
            settle: false,
            search: None,
            seek: None,
            respawning: false,
            spawn: None,
            spawn_forced: None,
            sleep: None,
            sleep_timer: 0,
            morning: false,
            ride: None,
            hands_on: Default::default(),
            seat: None,
            belt_split: Vec::new(),
            belt_chute: (None, 0, 0),
            pack_work: Default::default(),
            told: Default::default(),
            life: Default::default(),
            out: Vec::new(),
            menu: crate::menu::Container::own(false, &sim::hooks::SlotTable::empty()),
            menu_id: 0,
            pack: None,
            ui_out: Vec::new(),
            who: me.name.clone(),
            shows: Vec::new(),
            arms: Default::default(),
            builds: Default::default(),
            built: None,
            gear: Default::default(),
            charge: 0,
            client: Default::default(),
            walks: None,
            looks: None,
            op: None,
            me,
            chat: Vec::new(),
            titles: Vec::new(),
            dialogs: Vec::new(),
            own: Default::default(),
            ender: vec![None; 27],
        }
    }
}

impl Game {
    /// 和 `s` 对换每人一份的东西。`Someone` 在这里穷举拆开：加了字段不换就编译不过。
    fn trade(&mut self, s: &mut Someone) {
        let Someone {
            id,
            present,
            player,
            inv,
            spawned,
            settle,
            search,
            seek,
            respawning,
            spawn,
            spawn_forced,
            sleep,
            sleep_timer,
            morning,
            ride,
            hands_on,
            seat,
            belt_split,
            belt_chute,
            pack_work,
            told,
            life,
            out,
            menu,
            menu_id,
            pack,
            ui_out,
            who,
            shows,
            arms,
            builds,
            built,
            gear,
            charge,
            client,
            walks,
            looks,
            op,
            me,
            chat,
            titles,
            dialogs,
            own,
            ender,
        } = s;
        swap(&mut self.id, id);
        swap(&mut self.present, present);
        swap(&mut self.player, player);
        swap(&mut self.inv, inv);
        swap(&mut self.spawned, spawned);
        swap(&mut self.settle, settle);
        swap(&mut self.search, search);
        swap(&mut self.seek, seek);
        swap(&mut self.respawning, respawning);
        swap(&mut self.spawn, spawn);
        swap(&mut self.spawn_forced, spawn_forced);
        swap(&mut self.sleep, sleep);
        swap(&mut self.sleep_timer, sleep_timer);
        swap(&mut self.morning, morning);
        swap(&mut self.ride, ride);
        swap(&mut self.hands_on, hands_on);
        swap(&mut self.seat, seat);
        swap(&mut self.belt_split, belt_split);
        swap(&mut self.belt_chute, belt_chute);
        swap(&mut self.pack_work, pack_work);
        swap(&mut self.told, told);
        swap(&mut self.life, life);
        swap(&mut self.out, out);
        swap(&mut self.menu, menu);
        swap(&mut self.menu_id, menu_id);
        swap(&mut self.pack, pack);
        swap(&mut self.ui_out, ui_out);
        swap(&mut self.who, who);
        swap(&mut self.shows, shows);
        swap(&mut self.arms, arms);
        self.arms.keep_numbering(arms);
        swap(&mut self.builds, builds);
        swap(&mut self.built, built);
        swap(&mut self.gear, gear);
        swap(&mut self.charge, charge);
        swap(&mut self.client, client);
        swap(&mut self.walks, walks);
        swap(&mut self.looks, looks);
        swap(&mut self.op, op);
        swap(&mut self.cmd.me, me);
        self.cmd.engine.me = self.cmd.me.clone();
        swap(&mut self.cmd.chat, chat);
        swap(&mut self.cmd.titles, titles);
        swap(&mut self.cmd.dialogs, dialogs);
        self.cmd.engine.trade(own);
        self.cmd.engine.who = self.id;
        swap(&mut self.lv.ender, ender);
    }

    /// 在场的人的编号：0 号位的在前，别人按进来的先后。
    pub fn ids(&self) -> Vec<u32> {
        self.present.then_some(self.id).into_iter().chain(self.others.iter().filter(|o| o.present).map(|o| o.id)).collect()
    }

    /// 在场的人，按进来的先后，换人时不变；[`Self::ids`] 会把换上来的排到前面。
    pub(crate) fn join_order(&self) -> Vec<u32> {
        let people = &self.mobs.people;
        if people.is_empty() { self.ids() } else { people.iter().map(|p| p.0).collect() }
    }

    /// 在场几个人。
    pub fn crowd(&self) -> usize {
        self.present as usize + self.others.iter().filter(|o| o.present).count()
    }

    /// 这个人的身体；不在场是 None。
    pub fn body_of(&self, id: u32) -> Option<&Player> {
        if self.id == id {
            return self.present.then_some(&self.player);
        }
        self.others.iter().find(|o| o.present && o.id == id).map(|o| &o.player)
    }

    pub(crate) fn body_of_mut(&mut self, id: u32) -> Option<&mut Player> {
        if self.id == id {
            return self.present.then_some(&mut self.player);
        }
        self.others.iter_mut().find(|o| o.present && o.id == id).map(|o| &mut o.player)
    }

    /// 这个人的名字；没有这个人是空的。
    pub fn name_of(&self, id: u32) -> &str {
        if self.id == id {
            return &self.cmd.me.name;
        }
        self.others.iter().find(|o| o.id == id).map_or("", |o| &o.me.name)
    }

    /// 在场的人，别人看得见的那几样，次序同 [`Game::ids`]。
    pub fn people(&self) -> impl Iterator<Item = Person<'_>> {
        let me = self.present.then_some(Person { id: self.id, me: &self.cmd.me, player: &self.player, inv: &self.inv, swings: self.hands_on.swings });
        me.into_iter().chain(self.others.iter().filter(|o| o.present).map(|o| Person { id: o.id, me: &o.me, player: &o.player, inv: &o.inv, swings: o.hands_on.swings }))
    }

    /// 在场的谁骑着哪只生物：(玩家, 生物)。
    pub fn riders(&self) -> impl Iterator<Item = (u32, u32)> {
        let me = self.ride.filter(|_| self.present).map(|m| (self.id, m));
        me.into_iter().chain(self.others.iter().filter(|o| o.present).filter_map(|o| Some((o.id, o.ride?))))
    }

    /// 让 `id` 换到 [`Game::player`]、[`Game::inv`] 这些字段上，跑 `f`，再换回来。不在场就不跑，返回 None。
    /// 里面不能进人、走人。
    pub fn as_player<R>(&mut self, id: u32, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        if self.id == id {
            return self.present.then(|| f(self));
        }
        let k = self.others.iter().position(|o| o.present && o.id == id)?;
        self.exchange(k);
        let r = f(self);
        self.exchange(k);
        Some(r)
    }

    /// 和 `others[k]` 对换。命令执行当中引擎不在 `self.cmd` 里，换之前要先放回来。
    pub(crate) fn exchange(&mut self, k: usize) {
        // 他的事里模组发给"正在处理的玩家"的，换人之前写上是他
        self.lv.hooks.address_replies(&self.cmd.me.name);
        let mut others = std::mem::take(&mut self.others);
        self.trade(&mut others[k]);
        self.others = others;
        self.turned();
    }

    /// 进来一个人，返回给他的编号。没人的时候坐 0 号位。
    pub fn join(&mut self, mut s: Someone) -> u32 {
        s.present = true;
        let used = self.ids();
        s.id = (0..).map(player_id).find(|id| !used.contains(id)).unwrap();
        let id = s.id;
        self.cmd.engine.meet(id, &mut s.own);
        if self.present {
            self.others.push(s);
        } else {
            self.trade(&mut s);
            self.turned();
        }
        self.name_people();
        id
    }

    /// 告诉动物和命令引擎在场的各是谁：动物按 UUID 认主人（openspec 变更 player-data D7），命令按名字、UUID 找人。
    pub(crate) fn name_people(&mut self) {
        let here = self.present.then_some((self.id, &self.cmd.me));
        self.cmd.engine.set_people(here.into_iter().chain(self.others.iter().filter(|o| o.present).map(|o| (o.id, &o.me))));
        let people = &mut self.mobs.people;
        people.clear();
        people.extend(self.present.then_some((self.id, self.cmd.me.uuid)));
        people.extend(self.others.iter().filter(|o| o.present).map(|o| (o.id, o.me.uuid)));
    }

    /// 走一个人，把他的东西交回来（存档用）。0 号位的走了，下一个人坐过来；一个都不剩就空着。
    pub fn leave(&mut self, id: u32) -> Option<Someone> {
        self.mobs.forget(id);
        if let Some(r) = self.lv.hooks.riders() {
            r.left(id);
        }
        if self.id == id && self.present {
            let mut s = if self.others.is_empty() {
                // 空位子当旁观的：世界里的事碰不到它
                Someone { present: false, ..Someone::new(Default::default(), GameMode::Spectator) }
            } else {
                self.others.remove(0)
            };
            self.trade(&mut s);
            self.turned();
            self.cmd.engine.part(id, &mut s.own);
            self.name_people();
            return Some(s);
        }
        let k = self.others.iter().position(|o| o.id == id)?;
        let mut s = self.others.remove(k);
        self.cmd.engine.part(id, &mut s.own);
        self.name_people();
        Some(s)
    }
}
