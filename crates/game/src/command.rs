//! 命令在权威一侧执行（openspec 变更 game-tick D3）：聊天栏里 `/` 开头的一行归谁、原版命令引擎要的宿主、每刻跑函数文件。
//! 移植 Horizon 833aa39ae 的 crates/horizon-client/src/game/administration/commands/execute.rs 中 with_source 的异常恢复，
//! 以及同目录 say.rs 的全服广播，改用 Game::in_level 和每位玩家的消息队列。
//! 次序：模组的（`mod_host.rs`）、原版的（引擎在 `sim::commands`）。

use crate::Game;
use crate::access::{EditWorld, Sight};
use glam::{DVec3, IVec3};
use sim::commands::{ARMOR_SLOT, Commands, EntityId, Host, ItemView, OFFHAND_SLOT, Outcome, ServerHost, Titled, Turn};
use sim::commands::share::SharedTree;
use sim::hooks::command::{Feedback, PermissionLevel, Text};
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::mob::Mobs;
use sim::place::Edits;
use sim::player::Player;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use world::BlockId;
use world::climate::Climate;

/// 聊天栏的颜色（`ChatFormatting`）。
pub const WHITE: u32 = 0xFFFF_FFFF;
pub const RED: u32 = 0xFFFF_5555;

/// 语言键和参数换成字。
pub type Tr<'a> = &'a dyn Fn(&str, &[String]) -> String;

/// 语言键（`Util.makeDescriptionId`）：原版和老模块的短名是 `<kind>.minecraft.<名字>`，
/// 模组的全名 `命名空间:路径` 是 `<kind>.<命名空间>.<路径>`。
pub fn lang_key(kind: &str, name: &str) -> String {
    match name.split_once(':') {
        Some((ns, path)) => format!("{kind}.{ns}.{}", path.replace('/', ".")),
        None => format!("{kind}.minecraft.{name}"),
    }
}

/// 物品在语言表里叫什么；没有就是它的短名。
pub fn item_name_in(lang: &HashMap<String, String>, id: BlockId) -> String {
    let Some(it) = world::blocks::reg().item_of(id) else { return String::new() };
    // 模组物品的短名是完整 id，翻译键是 item.<命名空间>.<路径>（26.3 Util.makeDescriptionId，见 lang_key）
    let k = ["item", "block"].iter().find_map(|k| lang.get(&lang_key(k, it.name)));
    k.cloned().unwrap_or_else(|| it.name.to_string())
}

pub use sim::text::fill;

fn view(i: &crate::drops::ItemEntity) -> ItemView {
    ItemView { id: i.id, pos: i.pos, vel: i.delta, stack: i.stack.clone(), age: i.age, pickup_delay: i.pickup_delay, on_ground: i.on_ground }
}

/// 借着可写的世界，又能当 [`View`] 看。
struct World<'a, W>(&'a mut W);

impl<W: EditWorld> View for World<'_, W> {
    fn block(&self, p: IVec3) -> BlockId {
        Sight(&*self.0).block(p)
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        Sight(&*self.0).light(p)
    }
    fn loaded(&self, cx: i32, cz: i32) -> bool {
        Sight(&*self.0).loaded(cx, cz)
    }
    fn height(&self) -> world::LevelHeight {
        self.0.height()
    }
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        Sight(&*self.0).growing(cx, cz)
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        Sight(&*self.0).roof(x, z)
    }
    fn climate(&self, x: i32, z: i32) -> Climate {
        Sight(&*self.0).climate(x, z)
    }
    fn biome_at(&self, p: IVec3) -> Option<world::BiomeKey> {
        self.0.biome_at(p)
    }
    fn biome_data(&self) -> Option<&std::sync::Arc<world::biome::Biomes>> {
        self.0.biome_data()
    }
    fn spawn_boxes(&self, cx: i32, cz: i32) -> &[world::biome::SpawnBox] {
        self.0.spawn_boxes(cx, cz)
    }
    fn is_biome(&self, p: IVec3, name: &str) -> Option<bool> {
        self.0.is_biome(p, name)
    }
    fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        Sight(&*self.0).biomes(x, z)
    }
    fn nests(&self, cx: i32, cz: i32) -> Vec<IVec3> {
        Sight(&*self.0).nests(cx, cz)
    }
    fn blocks_in(&self, cx: i32, cz: i32, want: &dyn Fn(world::BlockId) -> bool) -> Vec<(IVec3, world::BlockId)> {
        Sight(&*self.0).blocks_in(cx, cz, want)
    }
}

/// 命令看到的这局游戏。
struct Seen<'a, 's, W> {
    g: &'a mut Game,
    w: World<'a, W>,
    /// 专用服务器的名单、连接。
    server: Option<&'a mut (dyn ServerHost + 's)>,
}

impl<W: EditWorld> Host for Seen<'_, '_, W> {
    fn dimensions(&self) -> &[world::Identifier] {
        &self.g.level_order
    }
    fn parked_dimension(&self, id: EntityId) -> Option<world::Identifier> {
        self.g.parked_dimension(id)
    }
    fn parked_eye(&self, id: EntityId) -> Option<f64> {
        self.g.parked_eye(id)
    }
    fn parked_mob_kind(&self, id: u32) -> Option<sim::mob::Kind> {
        self.g.parked_mob(id).map(|m| m.kind)
    }
    fn parked_stack(&self, id: u32) -> Option<&Stack> {
        self.g.parked_stack(id)
    }

    fn dimension_kind(&self, name: &str) -> Option<&world::dimension::DimensionType> {
        self.g.dimension_kind(name)
    }

    fn visit_dimension(&mut self, dimension: world::Identifier, engine: &mut Commands, visit: &mut dyn FnMut(&mut Commands, &mut dyn Host)) {
        // 和换玩家一样，进出世界时让 trade 拿到真正的引擎。回调期间再借出来。
        let server = &mut self.server;
        std::mem::swap(engine, &mut self.g.cmd.engine);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.g.in_level(dimension, self.w.0, |g, w| {
                g.with_server(w, server.as_mut().map(|s| &mut **s as &mut dyn ServerHost), visit);
            });
        }));
        std::mem::swap(engine, &mut self.g.cmd.engine);
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }

    fn level(&self) -> &Level {
        &self.g.lv
    }
    fn level_mut(&mut self) -> &mut Level {
        &mut self.g.lv
    }
    fn view(&self) -> &dyn View {
        &self.w
    }
    fn terrain(&self) -> Option<&world::terrain_gen::Terrain> {
        self.w.0.terrain()
    }
    fn column(&self, cx: i32, cz: i32) -> Option<std::sync::Arc<world::Column>> {
        self.w.0.column(cx, cz)
    }
    fn peek(&self, cx: i32, cz: i32) -> Option<std::sync::Arc<world::Column>> {
        self.w.0.peek(cx, cz)
    }
    fn player(&self) -> &Player {
        &self.g.player
    }
    fn player_mut(&mut self) -> &mut Player {
        &mut self.g.player
    }
    fn gain(&mut self, g: sim::experience::Gain) {
        use sim::hooks::Cmd;
        use sim::level::Event;
        let from = self.g.lv.events.len();
        crate::bus::gain(&mut self.g.lv, &*self.w.0, &mut self.g.player, &self.g.inv, g);
        // /experience 的目标可能只是临时换上来的玩家。等收命令时已换回执行者，先写明收件人。
        if !self.g.others.is_empty() && self.g.lv.events.len() > from {
            let events = self.g.lv.events.split_off(from);
            let who = self.g.id;
            self.g.lv.events.extend(events.into_iter().map(|e| match e {
                Event::Cmd(c) if c.for_player() && !matches!(c, Cmd::To(..)) => Event::Cmd(Cmd::To(who, Box::new(c))),
                e => e,
            }));
        }
    }
    fn ids(&self) -> Vec<u32> {
        self.g.join_order()
    }
    fn body(&self, id: u32) -> Option<&Player> {
        self.g.body_of(id)
    }
    fn body_mut(&mut self, id: u32) -> Option<&mut Player> {
        self.g.body_of_mut(id)
    }
    fn ride_of(&self, id: u32) -> Option<u32> {
        if self.g.id == id { self.g.ride } else { self.g.others.iter().find(|o| o.present && o.id == id)?.ride }
    }
    fn turn(&mut self, id: u32, engine: &mut Commands) -> bool {
        let Some(k) = self.g.others.iter().position(|o| o.present && o.id == id) else { return false };
        std::mem::swap(engine, &mut self.g.cmd.engine);
        self.g.exchange(k);
        std::mem::swap(engine, &mut self.g.cmd.engine);
        true
    }
    fn mobs(&self) -> &Mobs {
        &self.g.mobs
    }
    fn prepare_damage(&mut self, by: u32) {
        self.g.prepare_mob_damage(by);
    }
    fn with_mobs(&mut self, f: &mut dyn FnMut(&mut Mobs, &dyn View)) {
        f(&mut self.g.mobs, &self.w)
    }
    fn each_mobs(&mut self, f: &mut dyn FnMut(&mut Mobs)) {
        self.g.all_mobs().for_each(f);
    }
    fn elsewhere(&self, id: EntityId) -> bool {
        self.g.is_elsewhere(id)
    }
    fn visit_parked_entities(&self, visit: &mut dyn FnMut(EntityId)) {
        self.g.visit_parked_entities(visit);
    }
    fn edit(&mut self, f: &mut dyn FnMut(&mut Edits)) {
        crate::access::edit(self.w.0, &mut self.g.lv, |e| f(e));
    }
    fn clock(&self) -> i64 {
        self.g.lv.clock
    }
    fn set_clock(&mut self, t: i64) {
        self.g.lv.clock = t;
        self.g.time.set(t as f64);
    }
    fn slot(&self, i: usize) -> Slot {
        let inv = &self.g.inv;
        match i {
            OFFHAND_SLOT => inv.offhand.clone(),
            // Inventory::armor 是脚、腿、胸、头
            ARMOR_SLOT.. => inv.armor[ARMOR_SLOT + 3 - i].clone(),
            _ => inv.items[i].clone(),
        }
    }
    fn set_slot(&mut self, i: usize, s: Slot) {
        let inv = &mut self.g.inv;
        match i {
            OFFHAND_SLOT => inv.offhand = s,
            ARMOR_SLOT.. => inv.armor[ARMOR_SLOT + 3 - i] = s,
            _ => inv.items[i] = s,
        }
    }
    fn selected(&self) -> usize {
        self.g.inv.selected
    }
    fn give(&mut self, s: Stack) -> u8 {
        self.g.inv.add(s, false)
    }
    fn wake_for_teleport(&mut self) {
        self.g.wake(self.w.0);
    }
    fn rotated(&mut self, rotation: sim::commands::Rotation) {
        if let Some(walk) = &mut self.g.walks {
            walk.rotated(&self.g.player, rotation);
        }
    }
    fn teleported(&mut self, turn: Turn) {
        self.g.moved(turn);
    }
    fn message(&mut self, text: Text) {
        self.g.cmd.chat.push(text);
    }
    fn title(&mut self, t: Titled) {
        self.g.cmd.titles.push(t);
    }
    fn dialog(&mut self, d: Option<std::sync::Arc<sim::commands::dialog::Dialog>>) {
        self.g.cmd.dialogs.push(d);
    }
    fn translate(&self, key: &str, args: &[String]) -> String {
        fill(self.g.cmd.words.get(key).cloned().unwrap_or_else(|| key.to_string()), args)
    }
    fn item_name(&self, id: BlockId) -> Text {
        world::blocks::reg().item_of(id).map_or_else(Text::default, |it| Text::key(lang_key("item", it.name)))
    }
    fn more_usage(&self, level: PermissionLevel) -> Vec<(String, Vec<String>)> {
        self.g.mod_usage(level).into_iter().map(|(n, u)| (n, vec![u])).collect()
    }
    fn players(&self) -> Vec<(u128, String)> {
        let who = |id: u32| {
            if self.g.id == id {
                return self.g.present.then_some(&self.g.cmd.me);
            }
            self.g.others.iter().find(|o| o.present && o.id == id).map(|o| &o.me)
        };
        self.ids().into_iter().filter_map(who).chain(self.g.parked_players().map(|o| &o.me))
            .map(|m| (m.id(), m.name.clone())).collect()
    }
    fn send_to(&mut self, id: u128, text: Text) -> bool {
        let chat = if self.g.present && self.g.cmd.me.id() == id {
            Some(&mut self.g.cmd.chat)
        } else {
            self.g.others.iter_mut().find(|o| o.present && o.me.id() == id).map(|o| &mut o.chat)
        };
        if let Some(chat) = chat {
            chat.push(text);
            return true;
        }
        self.g.parked_player_mut(id).map(|o| o.chat.push(text)).is_some()
    }
    fn broadcast(&mut self, text: Text) {
        for (id, _) in self.players() {
            self.send_to(id, text.clone());
        }
        match &mut self.server {
            Some(s) => s.log(text),
            None => self.g.cmd.log.push(text),
        }
    }
    fn player_limit(&self) -> i32 {
        self.server.as_ref().map_or(8, |s| s.player_limit())
    }
    fn server(&mut self) -> Option<&mut dyn ServerHost> {
        match &mut self.server {
            Some(s) => Some(&mut **s),
            None => None,
        }
    }
    fn published(&self) -> Option<u16> {
        self.g.lan.port()
    }
    fn publish(&mut self, guest_commands: bool, port: u16) -> Option<u16> {
        self.g.set_guest_commands(guest_commands);
        self.g.publish(port)
    }
    fn unpublish(&mut self) -> bool {
        self.g.unpublish()
    }
    fn debug_dir(&self) -> Option<PathBuf> {
        self.g.cmd.debug_dir.clone()
    }
    fn world_name(&self) -> String {
        self.g.cmd.world.clone()
    }
    fn local_time(&self) -> [u16; 6] {
        self.g.cmd.local_time.unwrap_or(sim::commands::utc)(std::time::SystemTime::now())
    }
    /// 世界出生点，没有就是原点那一列的地面。
    fn spawn_point(&self) -> DVec3 {
        if self.g.world_spawn.is_some() {
            return self.g.home();
        }
        let y = if self.w.loaded(0, 0) { self.w.roof(0, 0) } else { 64 };
        DVec3::new(0.5, y as f64, 0.5)
    }
    /// 正飞向玩家的（捡起来的动画）不算。
    fn items(&self) -> Vec<ItemView> {
        self.g.drops.list.iter().filter(|i| i.picked.is_none()).map(view).collect()
    }
    fn set_item(&mut self, v: &ItemView) {
        let Some(i) = self.g.drops.list.iter_mut().find(|i| i.id == v.id) else { return };
        if i.pos != v.pos {
            // 挪了地方：不从旧位置滑过去
            (i.old, i.old_y) = (v.pos, v.pos.y);
        }
        (i.pos, i.delta, i.stack, i.age, i.pickup_delay, i.on_ground) = (v.pos, v.vel, v.stack.clone(), v.age, v.pickup_delay, v.on_ground);
    }
    fn add_item(&mut self, v: ItemView) -> Option<u32> {
        let drops = &mut self.g.drops;
        drops.spawn_item(v.pos, v.vel, v.stack, v.pickup_delay);
        let i = drops.list.last_mut()?;
        i.age = v.age;
        Some(i.id)
    }
    fn remove_item(&mut self, id: u32) {
        self.g.drops.list.retain(|i| i.id != id);
    }
    fn riding(&self) -> Option<u32> {
        self.g.ride
    }
    /// 上了鞍的猪、不用鞍的照平时骑（能驾驶），条件同右键（`Mobs::touch`）。
    fn mount(&mut self, id: u32) -> bool {
        self.g.seat = None;
        let fits = |m: &sim::mob::Mob| (m.kind.spec().ride || m.has(sim::mob::flag::SADDLE)) && !m.baby() && m.alive();
        let ok = self.g.mobs.get(id).is_some_and(fits);
        if ok {
            self.g.ride = Some(id);
        }
        ok
    }
    fn unmount(&mut self) {
        (self.g.ride, self.g.seat) = (None, None);
    }
    fn set_world_spawn(&mut self, pos: IVec3, yaw: f32, pitch: f32) {
        (self.g.world_spawn, self.g.world_spawn_angle) = (Some(pos), [yaw, pitch]);
    }
    fn set_respawn(&mut self, pos: IVec3, yaw: f32, pitch: f32) {
        (self.g.spawn, self.g.spawn_forced) = (Some((pos, yaw)), Some(pitch));
    }
}

/// 一行指令发出去的结果：往聊天栏加这几行（文字、颜色）。
pub type Lines = Vec<(String, u32)>;

impl Game {
    /// 命令和模组都能在生物停刻时击杀，按动手时的规则和装备结算。
    pub(crate) fn prepare_mob_damage(&mut self, by: u32) {
        self.mobs.world.drops = self.lv.game_rules.on(sim::gamerules::Rule::MOB_DROPS);
        let gear = self.people().find(|p| p.id == by).map(|p| {
            let [feet, legs, chest, head] = p.inv.armor.clone();
            [p.inv.selected_stack(), p.inv.offhand.clone(), feet, legs, chest, head]
        });
        if let Some(gear) = gear {
            self.mobs.gear.insert(by, gear);
        }
    }

    /// 本地玩家是谁：命令里的名字和 UUID。
    pub fn set_me(&mut self, me: sim::commands::Me) {
        self.cmd.engine.me = me.clone();
        self.player.name.clone_from(&me.name);
        self.cmd.me = me;
        self.name_people();
    }

    /// 掷生物记下的交易（`GoalCtx::roll_offers`），交给各自的收件函数；生物没了的不管。
    pub(crate) fn roll_offers(&mut self, asked: Vec<sim::trading::OfferRequest>, w: &mut impl EditWorld) {
        if asked.is_empty() {
            return;
        }
        let made = self.with_engine(w, |engine, host| asked.into_iter().map(|a| (engine.roll_offers(host, a.mob, &a.trade_set), a)).collect::<Vec<_>>());
        for (offers, a) in made {
            if let Some(m) = self.mobs.list.iter_mut().find(|m| m.id == a.mob) {
                (a.done)(m, offers);
            }
        }
    }

    pub(crate) fn with_engine<W: EditWorld, R>(&mut self, w: &mut W, f: impl FnOnce(&mut Commands, &mut dyn Host) -> R) -> R {
        self.with_server(w, None, f)
    }

    fn with_server<W: EditWorld, R>(&mut self, w: &mut W, server: Option<&mut dyn ServerHost>, f: impl FnOnce(&mut Commands, &mut dyn Host) -> R) -> R {
        // 宿主要借整个 `Game`，引擎先拿出来
        let mut engine = std::mem::take(&mut self.cmd.engine);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            f(&mut engine, &mut Seen { g: self, w: World(w), server })
        }));
        self.cmd.engine = engine;
        r.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    }

    /// 执行一行原版命令（不带 `/`）。`say`、`tellraw` 的话留在 `cmd.chat` 里。
    pub fn execute(&mut self, cmd: &str, level: PermissionLevel, w: &mut impl EditWorld) -> Outcome {
        self.with_engine(w, |engine, host| engine.execute(host, cmd, level))
    }

    /// 专用服务器的控制台执行一行（不带 `/`），4 级。重名时模组的优先，同玩家发的。
    pub fn execute_console(&mut self, cmd: &str, w: &mut impl EditWorld, server: &mut dyn ServerHost) -> Outcome {
        if cmd.split_whitespace().next().is_some_and(|name| self.mod_command(name)) {
            return self.run_mod(cmd.trim_start(), w, true);
        }
        self.with_server(w, Some(server), |engine, host| engine.execute_console(host, cmd))
    }

    /// 专用服务器的远程控制台执行一行（不带 `/`），4 级。
    pub fn execute_rcon(&mut self, cmd: &str, w: &mut impl EditWorld, server: &mut dyn ServerHost) -> Outcome {
        self.with_server(w, Some(server), |engine, host| engine.execute_rcon(host, cmd))
    }

    /// 每刻一次：`#minecraft:load`、`#minecraft:tick`。
    pub fn command_tick(&mut self, w: &mut impl EditWorld) {
        self.with_engine(w, |engine, host| engine.tick(host));
        self.limit_crafting();
        for id in self.ids().into_iter().filter(|id| *id != self.id).collect::<Vec<_>>() {
            self.as_player(id, |g| {
                g.with_engine(w, |engine, host| engine.own_tick(host));
                g.limit_crafting();
            });
        }
    }

    /// 主世界以外的世界每刻一次，正轮到它的时候调（[`Commands::level_tick`]）。
    pub(crate) fn level_commands(&mut self, w: &mut impl EditWorld) {
        self.with_engine(w, |engine, host| engine.level_tick(host));
    }

    /// 几个人在场时，一个人做完一段：引起的击杀、进度算他的。
    pub(crate) fn settle_own(&mut self, w: &mut impl EditWorld) {
        self.with_engine(w, |engine, host| engine.settle_own(host));
    }

    /// 命令让玩家骑着东西（commands-entity-actions design.md D3）：潜行下来；坐到别处、睡下、死了就不算了。
    /// 返回身体这一刻该在哪。
    pub(crate) fn perch(&mut self, w: &mut impl EditWorld, shift: bool) -> Option<DVec3> {
        // 旁观者附在别的实体上（design.md D7）
        if self.cmd.engine.watching().is_some() {
            let at = self.with_engine(w, |engine, host| engine.follow_watched(host, shift));
            if at.is_none() && self.player.mode == sim::player::GameMode::Spectator {
                self.player.flying = true;
            }
            return at;
        }
        self.cmd.engine.rides(self.cmd.engine.myself())?;
        if self.ride.is_some() || self.seat.is_some() || self.sleep.is_some() || !self.player.alive() {
            self.cmd.engine.unseat();
            return None;
        }
        self.with_engine(w, |engine, host| {
            if shift {
                engine.step_off(host);
            }
            engine.seat_of_player(host)
        })
    }

    /// 大家都走完了：骑着东西的摆到坐骑上。
    pub(crate) fn ride_tick(&mut self, w: &mut impl EditWorld) {
        self.with_engine(w, |engine, host| engine.ride_tick(host));
    }

    /// 主世界以外的世界里骑着东西的摆到坐骑上；谁不在了由主世界的 [`Self::ride_tick`] 去掉。
    pub(crate) fn place_riders(&mut self, w: &mut impl EditWorld) {
        self.with_engine(w, |engine, host| engine.place(host));
    }

    /// 规则 `limited_crafting`：把学会的配方告诉合成格。重新读了数据包，附魔也换成新的。
    fn limit_crafting(&mut self) {
        if !Arc::ptr_eq(&self.menu.enchantments, &self.lv.enchantments) {
            (self.menu.enchantments, self.menu.grid_was) = (self.lv.enchantments.clone(), None);
        }
        let on = self.lv.game_rules.on(sim::gamerules::Rule::LIMITED_CRAFTING);
        let now = on.then(|| self.cmd.engine.recipes());
        if self.menu.learned.as_ref().map(Arc::as_ptr) != now.as_ref().map(Arc::as_ptr) {
            // 换了：下次重新算结果
            (self.menu.learned, self.menu.grid_was) = (now, None);
        }
    }

    /// 方块还记着没掷的战利品表时掷一次，装进去。
    pub(crate) fn unpack_loot(&mut self, p: IVec3, w: &mut impl EditWorld) {
        if self.lv.entities.get(&p).is_some_and(|b| b.loot.is_some()) {
            self.with_engine(w, |engine, host| engine.unpack_loot(host, p));
        }
    }

    /// 世界的一刻里，时间加一以后：到点的排期函数。
    pub(crate) fn schedule_tick(&mut self, w: &mut impl EditWorld) {
        self.with_engine(w, |engine, host| engine.tick_schedule(host));
    }

    /// 玩家发出一行指令，返回反馈，不翻译；命令自己说的话（say、tellraw）留在 `cmd.chat` 里，要显示在反馈前面。
    /// 重名时模组的优先；权限看世界允不允许作弊（[`Game::command_level`]）。玩家死着时照常执行，同原版。
    pub fn run_line(&mut self, line: &str, w: &mut impl EditWorld) -> Vec<Feedback> {
        self.run_line_on(line, w, None)
    }

    /// 同 [`Self::run_line`]，`server` 是专用服务器的名单和连接。
    pub fn run_line_on(&mut self, line: &str, w: &mut impl EditWorld, server: Option<&mut dyn ServerHost>) -> Vec<Feedback> {
        let cmd = line.strip_prefix('/').unwrap_or(line).trim_start();
        let Some(name) = cmd.split_whitespace().next() else { return Vec::new() };
        let level = self.command_level();
        if self.mod_command(name) {
            self.run_mod(cmd, w, false).feedback
        } else if self.cmd.engine.has_command(name, level) {
            self.with_server(w, server, |engine, host| engine.execute(host, cmd, level)).feedback
        } else {
            let here = Text::Joined(vec![Text::literal(cmd), Text::translatable("command.context.here", &[])]);
            vec![Feedback::Failure(Text::translatable("command.unknown.command", &[])), Feedback::Failure(here)]
        }
    }

    /// 同 [`Self::run_line`]，变成要显示的几行。`line` 是带 `/` 的原文，`tr` 给语言键和参数、返回翻译好的字。
    /// 给没有连接的地方用（只有 `Game` 的测试）；玩家发的走包，见 `server::Server::requests`。
    pub fn command(&mut self, line: &str, w: &mut impl EditWorld, tr: Tr) -> Lines {
        let feedback = self.run_line(line, w);
        let said = std::mem::take(&mut self.cmd.chat).into_iter().map(|t| (t, WHITE));
        let answers = feedback.into_iter().map(|f| match f {
            Feedback::Success(t) => (t, WHITE),
            Feedback::Failure(t) => (t, RED),
        });
        // 颜色：文字自己有就用它的，没有时成功白、失败红
        let shown = |(t, plain): (Text, u32)| (t.outer_color().map_or(plain, |c| 0xFF00_0000 | c), t.named(tr).render(tr));
        said.chain(answers).map(shown).map(|(color, s)| (s, color)).collect()
    }

    /// 是不是模组指令。
    fn mod_command(&self, name: &str) -> bool {
        self.lv.hooks.commands().is_some_and(|d| d.roots().contains(&name))
    }

    /// 玩家能用的全部命令，要发给客户端的。和模组指令重名的原版命令不在内，执行时也轮不到它。
    pub fn command_tree(&self) -> SharedTree {
        let mut tree = SharedTree::default();
        self.share_mod(&mut tree);
        self.cmd.engine.share(self.command_level(), &|name| !self.mod_command(name), &mut tree);
        tree
    }

    /// 输入打到这里时（不带 `/`），最后那个词的候选：模组的在前，再是原版的。
    pub fn completions(&self, input: &str) -> Vec<String> {
        let mut v = self.suggest_mod(input);
        // 和模组指令重名的归模组
        if !input.trim_start().split_once(' ').is_some_and(|(name, _)| self.mod_command(name)) {
            let dimensions = || std::iter::once(self.lv.dimension).chain(self.other_levels()).map(|d| d.to_string()).collect();
            for s in self.cmd.engine.suggest_in(input, self.command_level(), &dimensions) {
                if !v.contains(&s) {
                    v.push(s);
                }
            }
        }
        v
    }

    /// 界面上的按钮要替玩家执行这一行（不带 `/`），放不放心（`ClientPacketListener.verifyCommand`）。
    pub fn check_command(&self, line: &str) -> Unattended {
        let name = line.split_whitespace().next().unwrap_or("");
        if self.mod_command(name) {
            // 模组的命令没有只解析不执行的办法，只看要不要权限
            let open = self.mod_usage(PermissionLevel::All).iter().any(|u| u.0 == name);
            return if open { Unattended::Fine } else { Unattended::Elevated };
        }
        match self.cmd.engine.parse(line, self.command_level()) {
            Err(_) => Unattended::Broken,
            Ok(p) if p.signable() => Unattended::Signed,
            Ok(_) if self.cmd.engine.parse(line, PermissionLevel::All).is_err() => Unattended::Elevated,
            Ok(_) => Unattended::Fine,
        }
    }
}

/// [`Game::check_command`] 的结果。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unattended {
    Fine,
    /// 写错了，或者没有这条命令。
    Broken,
    /// 会以玩家的名义说话。
    Signed,
    /// 要权限。
    Elevated,
}

#[cfg(test)]
mod tests {
    #[test]
    fn fills_in_order_and_by_number() {
        let f = |s: &str, a: &[&str]| super::fill(s.into(), a);
        assert_eq!(f("把 %s 给了 %s", &["石头", "100%s"]), "把 石头 给了 100%s");
        assert_eq!(f("%2$s 返回 %1$s", &["7", "t:f"]), "t:f 返回 7");
        assert_eq!(f("50%% %s %d 5%", &[]), "50% %s %d 5%");
    }
}
