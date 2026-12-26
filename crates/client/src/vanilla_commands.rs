//! 原版命令接到客户端上（openspec 变更 vanilla-commands）：引擎要的宿主、每刻跑函数、存档。
//! 引擎在 `sim::commands`；聊天栏里一行归谁执行看 `commands.rs`；标题的画面在 `gui/titles.rs`。

use crate::camera::Controller;
use crate::gui::chat::WHITE;
use crate::interact::{EditWorld, Sight};
use glam::{DVec3, IVec3};
use serde_json::Value;
use sim::commands::{ARMOR_SLOT, Commands, Host, ItemView, OFFHAND_SLOT, Outcome, TitleCmd};
use sim::hooks::command::{CommandSource, PLAYER_NAME, PermissionLevel};
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::mob::Mobs;
use sim::place::Edits;
use sim::player::Player;
use std::collections::HashMap;
use std::path::PathBuf;
use world::BlockId;
use world::climate::Climate;

/// 玩家执行一行（不带 `/`）。`say`、`tellraw` 的话留在 [`State::chat`] 里。
pub fn execute(cmd: &str, level: PermissionLevel, c: &mut Controller, w: &mut impl EditWorld) -> Outcome {
    with_engine(c, w, |engine, host| engine.execute(host, cmd, level))
}

/// 每刻一次：`#minecraft:load`、`#minecraft:tick` 和到点的排期。
pub fn tick(c: &mut Controller, w: &mut impl EditWorld) {
    with_engine(c, w, |engine, host| engine.tick(host));
}

fn with_engine<W: EditWorld, R>(c: &mut Controller, w: &mut W, f: impl FnOnce(&mut Commands, &mut dyn Host) -> R) -> R {
    // 宿主要借整个控制器，引擎先拿出来
    let mut engine = std::mem::take(&mut c.game.cmd.engine);
    let r = f(&mut engine, &mut Game { c, w: World(w) });
    c.game.cmd.engine = engine;
    r
}

/// 存进 `world.json` 的命令数据。生物的次序同 `WorldData::capture`：活着的，照 `Mobs::list`。
pub fn save(c: &Controller) -> Value {
    let mobs: Vec<u32> = c.game.mobs.list.iter().filter(|m| m.alive()).map(|m| m.id).collect();
    c.game.cmd.engine.save(&mobs, &saved_drops(&c.game.drops), c.game.lv.time)
}

/// 会存进存档的掉落物的编号，次序同 `WorldData::capture`、`WorldData::restore_drops`。
pub fn saved_drops(drops: &game::drops::Drops) -> Vec<u32> {
    drops.list.iter().filter(|i| i.picked.is_none() && crate::save::pack(Some(i.stack)).is_some()).map(|i| i.id).collect()
}

fn view(i: &game::drops::ItemEntity) -> ItemView {
    ItemView { id: i.id, pos: i.pos, vel: i.delta, stack: i.stack, age: i.age, pickup_delay: i.pickup_delay, on_ground: i.on_ground }
}

/// 语言表里的字填上参数；没有这个键就是键本身。
fn translate(words: &HashMap<String, String>, key: &str, args: &[String]) -> String {
    crate::commands::fill(words.get(key).cloned().unwrap_or_else(|| key.to_string()), args)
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
    fn is_biome(&self, p: IVec3, name: &str) -> Option<bool> {
        self.0.is_biome(p, name)
    }
    fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        Sight(&*self.0).biomes(x, z)
    }
    fn nests(&self, cx: i32, cz: i32) -> Vec<IVec3> {
        Sight(&*self.0).nests(cx, cz)
    }
}

/// 命令看到的这局游戏。
struct Game<'a, W> {
    c: &'a mut Controller,
    w: World<'a, W>,
}

impl<W: EditWorld> Host for Game<'_, W> {
    fn level(&self) -> &Level {
        &self.c.game.lv
    }
    fn level_mut(&mut self) -> &mut Level {
        &mut self.c.game.lv
    }
    fn view(&self) -> &dyn View {
        &self.w
    }
    fn terrain(&self) -> Option<&world::terrain_gen::Terrain> {
        self.w.0.terrain()
    }
    fn player(&self) -> &Player {
        &self.c.game.player
    }
    fn player_mut(&mut self) -> &mut Player {
        &mut self.c.game.player
    }
    fn mobs(&self) -> &Mobs {
        &self.c.game.mobs
    }
    fn with_mobs(&mut self, f: &mut dyn FnMut(&mut Mobs, &dyn View)) {
        f(&mut self.c.game.mobs, &self.w)
    }
    fn edit(&mut self, f: &mut dyn FnMut(&mut Edits)) {
        crate::interact::edit(self.w.0, &mut self.c.game.lv, |e| f(e));
    }
    fn clock(&self) -> i64 {
        self.c.game.lv.clock
    }
    fn set_clock(&mut self, t: i64) {
        self.c.game.lv.clock = t;
        self.c.game.time.set(t as f64);
    }
    fn slot(&self, i: usize) -> Slot {
        let inv = &self.c.game.inv;
        match i {
            OFFHAND_SLOT => inv.offhand,
            // Inventory::armor 是脚、腿、胸、头
            ARMOR_SLOT.. => inv.armor[ARMOR_SLOT + 3 - i],
            _ => inv.items[i],
        }
    }
    fn set_slot(&mut self, i: usize, s: Slot) {
        let inv = &mut self.c.game.inv;
        match i {
            OFFHAND_SLOT => inv.offhand = s,
            ARMOR_SLOT.. => inv.armor[ARMOR_SLOT + 3 - i] = s,
            _ => inv.items[i] = s,
        }
    }
    fn selected(&self) -> usize {
        self.c.game.inv.selected
    }
    fn give(&mut self, s: Stack) -> u8 {
        self.c.game.inv.add(s, false)
    }
    fn teleported(&mut self) {
        self.c.game.moved();
    }
    fn message(&mut self, text: String, color: Option<u32>) {
        self.c.game.cmd.chat.push((text, color.map_or(WHITE, |c| 0xFF00_0000 | c)));
    }
    fn title(&mut self, t: TitleCmd) {
        self.c.game.cmd.titles.push(t);
    }
    fn translate(&self, key: &str, args: &[String]) -> String {
        translate(&self.c.game.cmd.words, key, args)
    }
    fn item_name(&self, id: BlockId) -> String {
        crate::gui::item_name_in(&self.c.game.cmd.words, id)
    }
    /// 写死的 FTB 指令（不看权限，只有名字），再是模组的。
    fn more_usage(&self, level: PermissionLevel) -> Vec<(String, Vec<String>)> {
        let ftb = crate::essentials::COMMANDS;
        let mut out: Vec<_> = ftb.iter().map(|n| (n.to_string(), vec![n.to_string()])).collect();
        if let Some(d) = self.c.game.lv.hooks.commands() {
            let actor = crate::hooks::actor(&self.c.game.player, &self.c.game.inv);
            let source = CommandSource { actor: &actor, name: PLAYER_NAME, level };
            out.extend(d.usage(&source).into_iter().filter(|(n, _)| !ftb.contains(&n.as_str())).map(|(n, u)| (n, vec![u])));
        }
        out
    }
    fn debug_dir(&self) -> Option<PathBuf> {
        Some(crate::paths::debug())
    }
    fn world_name(&self) -> String {
        self.c.game.cmd.world.clone()
    }
    fn local_time(&self) -> [u16; 6] {
        crate::save::local_time(std::time::SystemTime::now())
    }
    /// 世界重生点同 `/spawn`：世界出生点，没有就是原点那一列的地面。
    fn spawn_point(&self) -> DVec3 {
        if self.c.game.world_spawn.is_some() {
            return self.c.game.home();
        }
        let y = if self.w.loaded(0, 0) { self.w.roof(0, 0) } else { 64 };
        DVec3::new(0.5, y as f64, 0.5)
    }
    /// 正飞向玩家的（捡起来的动画）不算。
    fn items(&self) -> Vec<ItemView> {
        self.c.game.drops.list.iter().filter(|i| i.picked.is_none()).map(view).collect()
    }
    fn set_item(&mut self, v: &ItemView) {
        let Some(i) = self.c.game.drops.list.iter_mut().find(|i| i.id == v.id) else { return };
        if i.pos != v.pos {
            // 挪了地方：不从旧位置滑过去
            (i.old, i.old_y) = (v.pos, v.pos.y);
        }
        (i.pos, i.delta, i.stack, i.age, i.pickup_delay, i.on_ground) = (v.pos, v.vel, v.stack, v.age, v.pickup_delay, v.on_ground);
    }
    fn add_item(&mut self, v: ItemView) -> Option<u32> {
        let drops = &mut self.c.game.drops;
        drops.spawn_item(v.pos, v.vel, v.stack, v.pickup_delay);
        let i = drops.list.last_mut()?;
        i.age = v.age;
        Some(i.id)
    }
    fn remove_item(&mut self, id: u32) {
        self.c.game.drops.list.retain(|i| i.id != id);
    }
    fn riding(&self) -> Option<u32> {
        self.c.game.ride
    }
    fn set_world_spawn(&mut self, pos: IVec3, yaw: f32, pitch: f32) {
        (self.c.game.world_spawn, self.c.game.world_spawn_angle) = (Some(pos), [yaw, pitch]);
    }
    fn set_respawn(&mut self, pos: IVec3, yaw: f32, pitch: f32) {
        (self.c.game.spawn, self.c.game.spawn_forced) = (Some((pos, yaw)), Some(pitch));
    }
}

/// `--ui-test commands:show` 在第几刻截图：那时数据包已经跑完，标题还在。
pub const SHOW_TICKS: u64 = 200;

impl crate::App {
    /// 装上仓库里的测试数据包，玩家浮在平地上朝前看。数据包自己搭台子、放羊毛、出标题。
    pub(crate) fn commands_show(&mut self) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/datapacks");
        let c = &mut self.camera;
        c.game.cmd.engine = Commands::new(Some(dir), &c.game.lv.hooks);
        for (id, why) in c.game.cmd.engine.failed() {
            eprintln!("测试数据包的函数 {id} 没有载入：{why}");
        }
        for (id, what) in c.game.cmd.engine.gaps() {
            eprintln!("测试数据包的函数 {id} 用到了还没有的：{}", what.join("、"));
        }
        c.game.player.set_mode(sim::player::GameMode::Creative);
        c.game.place(DVec3::new(0.5, 66.0, 0.5), 0.0, 8.0);
    }
}
