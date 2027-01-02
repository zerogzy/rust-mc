//! 一刻的入口（openspec 变更 game-tick D1）：权威一侧一刻里的步骤照固定的先后走完。
//! 本地一侧的声音、粒子、动画从返回的 [`Ticked`] 里取，不在中间插步骤。

use crate::access::{EditWorld, Sight};
use crate::interact::Event;
use crate::{Game, Show};
use glam::DVec3;
use sim::hooks::{EquipmentChange, Moment};
use sim::player::GameMode;
use std::time::Instant;

/// 这一刻的动作从哪来，和权威一侧要问宿主的事。现在是本地的按键，以后是连接上收到的包。
pub trait Host<W> {
    /// 一刻开头：交输入（`PlayerInput`、松开右键）。`awake` = 玩家活着、没睡着，能动手。
    fn input(&mut self, _g: &mut Game, _w: &mut W, _awake: bool) {}
    /// 手上的事开了头（吃、搬）以后：交点击。`busy` = 手上正忙，这一刻的点击不算数。
    fn clicks(&mut self, _g: &mut Game, _w: &mut W, _busy: bool) {}
}

/// 客户端报上来的设置。
#[derive(Clone, Debug)]
pub struct Client {
    pub language: String,
    /// 看多远（区块）。
    pub view_distance: i32,
    /// 主手选了左手。
    pub left_handed: bool,
    /// 自动跳、双击疾跑的窗口。
    pub opts: sim::player::Options,
}

impl Default for Client {
    fn default() -> Self {
        Self { language: "zh_cn".into(), view_distance: 12, left_handed: false, opts: Default::default() }
    }
}

/// 没有宿主：没有输入。
#[derive(Default)]
pub struct NoHost;

impl<W> Host<W> for NoHost {}

impl<W, T: Host<W> + ?Sized> Host<W> for &mut T {
    fn input(&mut self, g: &mut Game, w: &mut W, awake: bool) {
        (**self).input(g, w, awake)
    }
    fn clicks(&mut self, g: &mut Game, w: &mut W, busy: bool) {
        (**self).clicks(g, w, busy)
    }
}

/// 几个玩家一起走完的一刻（[`Game::tick_all`]）。
#[derive(Default)]
pub struct Round {
    /// 世界里发生的事要怎么表现，大家的。
    pub shows: Vec<Show>,
    /// 见 [`Ticked::ran`]。
    pub ran: bool,
    /// 在场的每个人各自的，0 号位的在前；`shows` 是空的。
    pub people: Vec<(u32, Ticked)>,
}

/// 一刻走完，本地一侧要用的。
#[derive(Default)]
pub struct Ticked {
    /// 交互的事件（挥手、打开界面、吃完……）。
    pub events: Vec<Event>,
    /// 世界里发生的事要怎么表现（声音、粒子）。
    pub shows: Vec<Show>,
    /// 这一刻世界动了没有（`tick freeze` 冻结着时不动，玩家照常）；没动时 `shows`、`swing`、`picked` 都是空的。
    pub ran: bool,
    /// 处理器交出了挥手的命令：(挥几刻, 副手的？)。
    pub swing: Option<(u32, bool)>,
    /// 身体那一步之前在哪。
    pub before: DVec3,
    /// 这一刻捡起来的掉落物在哪。
    pub picked: Vec<DVec3>,
    /// 这一刻起跳了。
    pub jumped: bool,
    /// 走完身体那一步在疾跑。
    pub sprinting: bool,
    /// 单人的一刻里别人（局域网来客）各自的。
    pub others: Round,
}

/// 刻速超过 20 或在冲刺时，一次最多花多久补跑世界：单人是一帧，专用服务器是一刻。
pub struct Budget {
    began: Instant,
    limit: std::time::Duration,
}

impl Budget {
    pub fn new(limit: std::time::Duration) -> Budget {
        Budget { began: Instant::now(), limit }
    }
}

impl Ticked {
    /// 这一刻的声音、粒子都不要了：联机时照服务器发来的放。
    pub fn mute(&mut self) {
        self.shows.clear();
    }
}

impl Game {
    /// 走一刻，只有 0 号位的人有输入。返回他的。
    pub fn tick<W: EditWorld>(&mut self, w: &mut W, host: &mut impl Host<W>) -> Ticked {
        let id = self.id;
        let r = self.tick_all(w, &mut [(id, host)]);
        let (mine, others): (Vec<_>, Vec<_>) = r.people.into_iter().partition(|p| p.0 == id);
        let mine = mine.into_iter().next().map(|p| p.1).unwrap_or_default();
        Ticked { shows: r.shows, ran: r.ran, others: Round { people: others, ran: r.ran, ..Default::default() }, ..mine }
    }

    /// 走一刻。`hosts` = 每个人的输入从哪来，按编号对；没给的人站着不动。
    /// 次序：每人一段、世界一段地轮着来（openspec 变更 multi-player D3），世界的每刻只走一遍。
    pub fn tick_all<W: EditWorld, H: Host<W>>(&mut self, w: &mut W, hosts: &mut [(u32, H)]) -> Round {
        // 刻速走一步（commands-rules D5）。冲刺当中这一刻也是冲刺的一刻，要算进去（`MinecraftServer.runServer`：每个服务端刻之前问一次）
        let began = Instant::now();
        let mut laps = std::mem::take(&mut self.laps);
        laps.clear();
        let mut since = began;
        self.moment(Moment::ServerPre, w);
        let rate = &mut self.lv.tick;
        let counted = rate.is_sprinting() && rate.sprint_this_tick();
        rate.tick();
        let ran = rate.runs();
        // 模组事件的世界信息：这一刻开始时的时刻和每种生物的数量
        self.lv.clock = self.time.now().floor() as i64;
        self.mobs.take_census(&mut self.lv);
        self.name_people();
        self.turned();
        // Minecraft.tick：先处理按键（交互），再跑世界（玩家、掉落物）
        let mut people: Vec<(u32, bool, Ticked)> = Vec::new();
        let mut ids = self.ids();
        if self.waits {
            ids.retain(|&id| self.as_player(id, |g| g.ready(&*w)) == Some(true));
        }
        for id in ids {
            let host = hosts.iter_mut().find(|h| h.0 == id);
            let t = self.as_player(id, |g| match host {
                Some((_, h)) => g.hands_part(w, h, ran),
                None => g.hands_part(w, &mut NoHost, ran),
            });
            people.extend(t.map(|(alive, t)| (id, alive, t)));
            // 每刻事件里交出的、只给他一个人的消息（`Payload::reply`）写上是给谁；房主自己的不用写
            if !(self.present && id == self.id) {
                self.as_player(id, |g| g.lv.hooks.address_replies(&g.cmd.me.name));
            }
        }
        laps.split("people: hands", &mut since);
        // 函数文件在世界更新之前（vanilla-commands D7）；命令改了时刻，这一刻余下的就按新的算
        self.command_tick(w);
        self.settle_beds(w);
        for (id, ..) in &people {
            self.as_player(*id, |g| g.gear_part(w, true));
        }
        laps.split("commands and gear", &mut since);
        let mut world = Ticked::default();
        let mut awake = true;
        self.moment(Moment::LevelPre, w);
        if ran {
            awake = self.world_part(w, &mut world, true);
        } else {
            self.reset_empty_if_active();
            self.lend_to_mobs();
        }
        laps.split("world", &mut since);
        for (id, alive, t) in &mut people {
            self.as_player(*id, |g| {
                if ran {
                    g.rain_on(&*w);
                }
                g.body_part(w, *alive, t);
            });
        }
        laps.split("people: bodies", &mut since);
        if let Some((_, _, t)) = people.first_mut().filter(|p| self.present && p.0 == self.id) {
            t.swing = world.swing;
            if let Some((ticks, off)) = world.swing {
                self.hands_on.swung(ticks, off);
            }
        }
        if ran {
            if awake {
                self.drops.drift(&*w, &self.lv.border.bounds());
            }
            for (id, _, t) in &mut people {
                t.picked = self.as_player(*id, |g| g.pick_part(w)).unwrap_or_default();
            }
            if awake {
                self.drops.sweep(&self.lv);
                self.machine_items(w);
            }
        }
        self.ride_tick(w);
        self.moment(Moment::LevelPost, w);
        laps.split("drops and riding", &mut since);
        self.beside_ticks(w, ran);
        laps.split("other levels", &mut since);
        for (id, ..) in &people {
            self.as_player(*id, |g| g.last_part(w));
        }
        self.ticks += 1;
        self.announce_sleep();
        self.pass_time();
        self.moment(Moment::ServerPost, w);
        laps.split("menus", &mut since);
        self.laps = laps;
        let spent = began.elapsed().as_nanos() as u64;
        self.lv.tick.record(spent);
        if counted {
            self.lv.tick.end_sprint_tick(spent);
        }
        Round { shows: world.shows, ran, people: people.into_iter().map(|(id, _, t)| (id, t)).collect() }
    }

    /// 一个人的第一段：输入、手上的事、点击，受伤死亡、模组消息、载具、玩家每刻事件。返回这一刻开头活着没有。
    fn hands_part<W: EditWorld>(&mut self, w: &mut W, host: &mut impl Host<W>, ran: bool) -> (bool, Ticked) {
        let alive = self.player.alive();
        self.player.vitals.asleep = self.sleep.is_some();
        self.inv.hands = self.lv.hooks.hands(&self.player.attachments);
        let awake = alive && self.sleep.is_none();
        host.input(self, w, awake);
        if !alive {
            self.hands_on.stop_eating(&mut self.player);
        } else if awake {
            let busy = self.hands_begin(w);
            host.clicks(self, w, busy);
            self.strike_people(w);
            if !busy {
                self.hands_end(w);
            }
        }
        let events = std::mem::take(&mut self.hands_on.events);
        use crate::interact::Event::{Swing, SwingOff};
        if let Some(e) = events.iter().find(|e| matches!(e, Swing | SwingOff)) {
            self.hands_on.swung(crate::interact::SWING_TICKS, matches!(e, SwingOff));
        }
        for e in &events {
            self.hands_event(e, w);
        }
        self.settle_beds(w);
        self.after_hands(w, false);
        (alive, Ticked { events, ran, ..Default::default() })
    }

    fn after_hands<W: EditWorld>(&mut self, w: &mut W, shadow: bool) {
        // 受伤、死亡、重生事件（mod-interaction-events D6），排在玩家每刻事件之前
        crate::bus::life_tick(&mut self.life, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        // 客户端发给服务端的消息（mod-interaction-events D12），也在玩家每刻事件之前；影子的留着发给服务器
        if !shadow {
            crate::bus::payload_tick(&mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        }
        let mut riders = self.lv.hooks.riders().cloned();
        if let Some(r) = &mut riders {
            self.vehicle_before(r);
        }
        crate::bus::player_tick_near(self.ticks, Some(&self.mobs), &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        if let Some(r) = &riders {
            self.vehicle_after(r);
        }
        // 上面几步交出的传送、开菜单（ftb-essentials-mod D2）
        self.answer(w);
        self.own_events(w);
    }

    /// 连着别的服务器时客户端这边的一刻：只有自己的身体，世界由服务器走（openspec 变更 remote-world）。
    /// 手上的事客户端先预测过了，`events` 是它出的，`hands` 是它现在的样子。别的动作不在这里办，
    /// 进 [`crate::interact::Interact::outbox`]。血量、饥饿由服务器说了算，这里不变。
    pub fn shadow_tick<W: EditWorld>(&mut self, w: &mut W, hands: &crate::interact::Interact, events: Vec<crate::interact::Event>) -> Ticked {
        self.turned();
        let v = &self.player.vitals;
        let kept = (v.health, v.absorption, v.food, v.saturation, v.exhaustion, v.air, v.dead.clone());
        let alive = self.player.alive();
        self.hands_on.mirror(hands);
        self.inv.hands = self.lv.hooks.hands(&self.player.attachments);
        self.after_hands(w, true);
        let mut t = Ticked { events, ran: true, ..Default::default() };
        self.gear_part(w, false);
        self.body_part(w, alive, &mut t);
        // 盔甲掉多少耐久由服务器说了算
        self.player.vitals.worn.forget_wear();
        self.inv.tick();
        t.shows = self.settle(&Sight(&*w));
        self.ticks += 1;
        let v = &mut self.player.vitals;
        (v.health, v.absorption, v.food, v.saturation, v.exhaustion, v.air, v.dead) = kept;
        t
    }

    /// 一个人的第二段，在世界走之前：护甲、抱着的东西、骑、坐。
    /// 换护甲的事件只在权威一侧（`real`）触发。
    fn gear_part<W: EditWorld>(&mut self, w: &mut W, real: bool) {
        // 重生会换一个新的玩家，所以每刻照设置写一遍
        self.player.left_handed = self.client.left_handed;
        self.brief_enchantments();
        crate::gear::settle(&mut self.player, &mut self.inv);
        let changes = self.gear.tick(&mut self.player, &self.inv, &self.lv.enchantments);
        if real {
            let who = crate::bus::actor(&self.player, &self.inv);
            for (slot, from, to, age) in changes {
                crate::bus::fire::<EquipmentChange>(&mut self.lv, w, &mut EquipmentChange { actor: &who, slot, from, to, age });
            }
            self.ground_part(w);
        }
        // 联机时按一下潜行就松开的，两个包会挤在一刻里；要在 `steer_tick` 之前看，它会清掉
        let shift = self.hands_on.keys.shift || self.walks.as_ref().is_some_and(|w| w.off);
        self.steer_tick(w);
        self.sit_tick(&*w, shift);
        self.own_events(w);
    }

    /// 一个人的第三段，世界走完以后：身体、地图。
    fn body_part<W: EditWorld>(&mut self, w: &mut W, alive: bool, t: &mut Ticked) {
        let (keys, aim, opts) = (self.hands_on.keys, self.hands_on.aim, self.client.opts);
        let ground;
        (t.before, ground) = self.body_tick(w, keys, &opts, alive, aim);
        t.jumped = ground && !self.player.on_ground && self.player.delta.y > 0.0;
        t.sprinting = self.player.sprinting;
        self.tick_maps(&*w);
        self.own_events(w);
    }

    /// 一个人捡掉落物、箭，最后碰一个经验球。
    fn pick_part<W: EditWorld>(&mut self, w: &mut W) -> Vec<DVec3> {
        self.player.take_xp_delay = self.player.take_xp_delay.saturating_sub(1);
        if self.player.mode == GameMode::Spectator || !self.player.alive() {
            return Vec::new();
        }
        let mut picked = self.drops.pick_up(&*w, &self.player, &mut self.inv, &mut self.lv, self.player.mode == GameMode::Creative);
        let creative = self.player.mode == GameMode::Creative;
        let (reach, inv) = (self.player.bbox().inflate(DVec3::new(1.0, 0.5, 1.0)), &mut self.inv);
        picked.extend(self.mobs.pick_arrows(&reach, creative, |s| inv.add(s, creative) == 0));
        let before = self.lv.events.len();
        self.pick_orb(&*w);
        self.finish_rewards(before, w);
        picked
    }

    /// 世界这一步已结束，独自在线的人可能在下一刻之前退出，拾取或死亡奖励必须随他存档。
    fn finish_rewards(&mut self, before: usize, w: &mut impl EditWorld) {
        if self.others.is_empty() && self.lv.events[before.min(self.lv.events.len())..].iter().any(|e| matches!(e, sim::level::Event::Cmd(_))) {
            crate::bus::drain(&mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
            self.answer(w);
        }
        self.own_events(w);
    }

    /// 一个人的最后一段：物品栏、死亡结算、开着的容器。
    fn last_part<W: EditWorld>(&mut self, w: &mut W) {
        self.inv.tick();
        let before = self.lv.events.len();
        // 这一刻里不管怎么死的，物品栏都在这一刻掉出去（26.3 `ServerPlayer.die` 当场掉，vanilla-parity design.md D3）
        crate::bus::settle_death(&mut self.player, &mut self.inv, &*w, &mut self.lv);
        crate::gear::settle(&mut self.player, &mut self.inv);
        self.check_menu(w);
        self.finish_rewards(before, w);
    }

    /// 登记了的附魔、实体标签抄给世界（重读数据包时一起换，附魔总是新的 `Arc`，所以只比它）。没有人准备好时世界照样走，生物的装备要看它，所以不等到 [`Self::gear_part`]。
    fn brief_enchantments(&mut self) {
        if !std::sync::Arc::ptr_eq(&self.lv.enchantments, self.cmd.engine.enchantments()) {
            self.lv.enchantments = self.cmd.engine.enchantments().clone();
            self.lv.entity_tags = self.cmd.engine.entity_tags();
        }
    }

    /// 刻速超过 20 或在冲刺时补跑一刻只有世界的；`owed` = 还欠世界几刻。None = 不用补了，或者时间花完了。
    /// 冻结着时世界不动、只跑函数，得到的 `ran` 是 false。
    pub fn extra_tick<W: EditWorld>(&mut self, w: &mut W, owed: &mut f64, budget: &Budget) -> Option<Ticked> {
        if budget.began.elapsed() >= budget.limit {
            return None;
        }
        let rate = &mut self.lv.tick;
        let mut counted = false;
        if rate.is_sprinting() {
            // 尽量快地跑（`MinecraftServer.runServer` 冲刺时不等）
            *owed = 0.0;
            // 冻结着开始冲刺时，头一刻世界照走但不算数：问的时候上一刻还是不走的（`checkShouldSprintThisTick` 看 `runGameElements`）
            counted = rate.sprint_this_tick();
            if !rate.is_sprinting() {
                return None;
            }
        } else if *owed >= 1.0 {
            *owed -= 1.0;
        } else {
            return None;
        }
        // 前一刻和这一刻之间也办模组排着的事，和不补跑时一样
        let until = self.tasks_until(Instant::now());
        self.run_mod_tasks(w, until);
        let began = Instant::now();
        self.moment(Moment::ServerPre, w);
        let rate = &mut self.lv.tick;
        rate.tick();
        let t = if rate.runs() {
            self.world_only_tick(w)
        } else {
            // 冻结着函数照跑，也照刻速跑（`MinecraftServer.tickChildren`）
            self.command_tick(w);
            self.moment(Moment::LevelPre, w);
            self.reset_empty_if_active();
            self.moment(Moment::LevelPost, w);
            self.beside_ticks(w, false);
            Ticked::default()
        };
        self.moment(Moment::ServerPost, w);
        let spent = began.elapsed().as_nanos() as u64;
        self.lv.tick.record(spent);
        if counted {
            self.lv.tick.end_sprint_tick(spent);
        }
        Some(t)
    }

    /// 只有世界的一刻（刻速超过 20 或冲刺时多出来的）：函数、生物和方块、掉落物、机器吐的东西、死亡结算、时间。
    /// 玩家的移动和手上的事不在这里；刻速走一步、记耗时由调用方做。
    pub fn world_only_tick<W: EditWorld>(&mut self, w: &mut W) -> Ticked {
        self.lv.clock = self.time.now().floor() as i64;
        self.command_tick(w);
        self.settle_beds(w);
        let mut t = Ticked { ran: true, before: self.player.pos, ..Default::default() };
        self.moment(Moment::LevelPre, w);
        let awake = self.world_part(w, &mut t, true);
        if awake {
            self.drops.drift(&*w, &self.lv.border.bounds());
        }
        for id in self.ids() {
            let picked = self.as_player(id, |g| {
                g.rain_on(&*w);
                g.pick_part(w)
            });
            if id == self.id {
                t.picked = picked.unwrap_or_default();
            }
        }
        if awake {
            self.drops.sweep(&self.lv);
            self.machine_items(w);
        }
        self.ride_tick(w);
        self.moment(Moment::LevelPost, w);
        self.beside_ticks(w, true);
        for id in self.ids() {
            self.as_player(id, |g| {
                if !g.player.alive() && !g.inv.death_dropped {
                    let before = g.lv.events.len();
                    crate::bus::settle_death(&mut g.player, &mut g.inv, &*w, &mut g.lv);
                    // LivingExperienceDrop 的玩家命令要在换回房主之前执行。
                    g.finish_rewards(before, w);
                }
            });
        }
        self.pass_time();
        t
    }

    /// 主世界走完，别的世界按开的先后各走一刻（`MinecraftServer.tickChildren`，openspec 变更 level-set D3）。
    /// 冻结时仍处理命令、加载票和世界事件。
    fn beside_ticks<W: EditWorld>(&mut self, w: &mut W, ran: bool) {
        for k in 0..self.elsewhere.len() {
            let dimension = self.other_level(k);
            self.in_level(dimension, w, |g, w| g.beside_tick(w, ran))
                .unwrap_or_else(|| panic!("找不到 {dimension} 的方块仓库"));
        }
    }

    /// 正轮到的不是主世界，走一刻。画面和声音没有人看，不留。
    fn beside_tick<W: EditWorld>(&mut self, w: &mut W, ran: bool) {
        self.prepare_beside(w);
        self.mobs.take_census(&mut self.lv);
        self.level_commands(w);
        self.settle_beds(w);
        self.moment(Moment::LevelPre, w);
        if !ran {
            self.reset_empty_if_active();
            self.lend_to_mobs();
        } else if self.world_part(w, &mut Ticked::default(), false) {
            self.drops.drift(&*w, &self.lv.border.bounds());
            self.drops.sweep(&self.lv);
            self.machine_items(w);
        }
        self.place_riders(w);
        self.moment(Moment::LevelPost, w);
        self.renew_stand_in();
    }

    /// 强制加载的列在恢复运转的第一刻就得可用，掉落物等不能少走几刻。
    pub fn prepare_beside<W: EditWorld>(&mut self, w: &mut W) {
        if let Some((store, lights)) = w.secondary_store() {
            let forced = self.lv.forced_columns();
            let mut centers: Vec<_> = forced.iter().copied().collect();
            centers.sort_unstable();
            store.set_forced(forced);
            store.update_all(&[]);
            for change in &store.out {
                lights.apply(change, store);
            }
            lights.update_all(&centers, store);
            // 没有画面和收包的人。结构自带的生物和方块实体要在下一次存盘前落地。
            store.out.clear();
            store.changed.clear();
            store.touched.clear();
            store.top_changes.clear();
            lights.out.clear();
            let mobs = std::mem::take(&mut store.spawned);
            let data = std::mem::take(&mut store.block_data);
            self.settle_structure_mobs(w, mobs);
            self.settle_structure_data(w, data);
        }
    }

    /// 世界这一步：生物、方块走一刻，再结算。返回实体那一半走了没有（[`Self::level_step`]）。
    fn world_part<W: EditWorld>(&mut self, w: &mut W, t: &mut Ticked, main: bool) -> bool {
        self.brief_enchantments();
        let shift = self.hands_on.keys.shift;
        let awake = self.level_step(w, shift, main);
        self.mod_level_tick(w);
        // 处理器交出的挥手命令（mod-interaction-events D10）：结算取走世界事件之前看一眼
        t.swing = crate::bus::swing(&self.lv);
        // 先结算（扣血、击退、掉落物），再由本地一侧照事件表放声音和粒子
        t.shows = self.settle(&Sight(&*w));
        awake
    }

    /// 骑着：按住空格蓄力、松开起跳。
    fn steer_tick<W: EditWorld>(&mut self, w: &W) {
        let Some(id) = self.ride else {
            if let Some(walk) = &mut self.walks {
                walk.afoot();
            }
            return;
        };
        if self.walks.is_some() {
            return self.lead_tick(id, &Sight(w));
        }
        let k = self.hands_on.keys;
        let jump = if k.jump {
            self.charge += 1;
            0.0
        } else {
            // LocalPlayer.aiStep：0.1 一刻涨到 1，按太久又回落到 0.8；AbstractHorse.onPlayerJump：至少 0.4
            let n = std::mem::take(&mut self.charge) as f32;
            let p = if n < 10.0 { n * 0.1 } else { 0.8 + 2.0 / (n - 9.0) * 0.1 };
            if n == 0.0 { 0.0 } else if p >= 0.9 { 1.0 } else { 0.4 + 0.4 * p / 0.9 }
        };
        // 影子：只有听自己的才在这边走；下来等服务器说（原版的客户端也不自己下来）
        if self.hands_on.outbox.is_some() {
            if self.driving().is_some() {
                let axis = |a: bool, b: bool| a as i32 as f32 - b as i32 as f32;
                self.mobs.steer(id, self.player.y_rot, axis(k.left, k.right), axis(k.forward, k.backward), jump, true);
                self.mobs.tick_ridden(&Sight(w), id);
            }
            return;
        }
        self.steer(k, jump);
    }
}
