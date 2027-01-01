//! 原版命令的测试宿主（openspec 变更 vanilla-commands design.md D9）：在 [`Game`] 上加物品栏、聊天栏、标题和一个临时的 `datapacks` 目录。
//!
//! 文字不翻译：`translate` 得到 `键`，有参数时是 `键(参数1, 参数2)`。

use crate::{Game, RulesDir, block};
use glam::{DVec3, IVec3};
use sim::commands::packs::Packs;
use sim::commands::{ARMOR_SLOT, Commands, EntityId, Host, ItemView, MAIN_SLOTS, OFFHAND_SLOT, Outcome, TitleCmd, Titled};
use sim::hooks::command::{CommandError, Feedback, PermissionLevel, Text};
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::mob::{Kind, Mobs};
use sim::place::Edits;
use sim::player::Player;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use world::BlockId;

/// 一局带命令引擎的游戏。玩家站在 (0.5, 64, 0.5)，生存模式，物品栏是空的；y < 64 是石头。
pub struct CommandGame {
    pub commands: Commands,
    pub host: TestHost,
    pub datapacks: PathBuf,
    _rules: RulesDir,
}

/// 命令看到的那局游戏。
pub struct TestHost {
    pub game: Game,
    /// 主栏；0 号是手里拿的。盔甲、副手在 [`Game`] 里。
    pub items: [Slot; MAIN_SLOTS],
    /// 聊天栏里的话和颜色（`say`、`tellraw`；命令的反馈不在这里，在 [`Outcome::feedback`]）。
    pub chat: Vec<(String, Option<u32>)>,
    pub titles: Vec<TitleCmd>,
    /// 掉在地上的物品。测试世界里它们不动、不会被捡，每刻只长一岁。
    pub drops: Vec<ItemView>,
    next_drop: u32,
    /// 时刻不满一刻的部分。
    clock_part: f64,
    /// 玩家骑着哪只生物。
    pub riding: Option<u32>,
    /// `setworldspawn` 定的世界出生点：(位置, 偏航, 俯仰)。没定过是 None。
    pub world_spawn: Option<(IVec3, f32, f32)>,
    /// `spawnpoint` 定的玩家重生点（强制的）。
    pub respawn: Option<(IVec3, f32, f32)>,
    /// 命令问结构时用的地形；默认没有。
    pub terrain: Option<std::sync::Arc<world::terrain_gen::Terrain>>,
    /// `debug` 目录（临时的，用到时才建，测完删）。
    pub debug: PathBuf,
    /// 别的指令的用法，`/help` 接在后面。
    pub more_usage: Vec<(String, Vec<String>)>,
}

impl Default for CommandGame {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandGame {
    pub fn new() -> Self {
        Self::with_mods(&[], None)
    }

    /// 同 [`Self::new`]，装着这些模组（物品、方块要先用 `install_test_mods_with` 登记）；给了官方 jar 的从里面读数据。
    pub fn with_mods(mods: &[&sim::hooks::ModDef], jar: Option<&std::path::Path>) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let datapacks = std::env::temp_dir().join(format!("rmc-test-datapacks-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&datapacks).expect("建不了临时目录");
        let rules = RulesDir::new();
        let game = Game::new(mods, rules.path()).expect("建不了测试世界");
        let commands = match jar {
            None => Commands::new(Some(datapacks.clone()), &game.hooks),
            Some(j) => Commands::with_packs(Packs::open(Some(datapacks.clone()), None).with_jar(Some(j.to_path_buf())), &game.hooks),
        };
        let host = TestHost { game, items: [const { None }; MAIN_SLOTS], chat: Vec::new(), titles: Vec::new(), drops: Vec::new(), next_drop: 0, clock_part: 0.0, riding: None, world_spawn: None, respawn: None, terrain: None, debug: datapacks.with_extension("debug"), more_usage: Vec::new() };
        Self { commands, host, datapacks, _rules: rules }
    }

    /// 同 [`Self::new`]，原版的战利品表、谓词从官方 jar 里读。
    pub fn with_jar(jar: &std::path::Path) -> Self {
        Self::with_mods(&[], Some(jar))
    }

    /// 同 [`Self::new`]，用专用服务器的命令树。
    pub fn dedicated() -> Self {
        let mut c = Self::new();
        c.commands.set_dedicated(true);
        c.reload();
        c
    }

    /// 玩家以 2 级权限执行一行（不带斜杠）。
    pub fn run(&mut self, line: &str) -> Outcome {
        self.run_as(PermissionLevel::Gamemasters, line)
    }

    pub fn run_as(&mut self, level: PermissionLevel, line: &str) -> Outcome {
        self.commands.execute(&mut self.host, line, level)
    }

    /// 执行一行，要成功，得到返回值（多个执行者的加起来）。
    pub fn ok(&mut self, line: &str) -> i32 {
        let o = self.run(line);
        assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
        assert!(o.results.iter().any(|r| r.0), "{line} 没有成功：{o:?}");
        o.results.iter().map(|r| r.1).sum()
    }

    /// 执行一行，要报错，得到错误的语言键。
    pub fn fail(&mut self, line: &str) -> String {
        let o = self.run(line);
        o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results)).key().unwrap_or("").to_string()
    }

    /// 执行一行，得到反馈翻译成的字（`键(参数…)`）。
    pub fn feedback(&mut self, line: &str) -> Vec<String> {
        let o = self.run(line);
        o.feedback.iter().map(text).collect()
    }

    /// 分数；没有是 None。生物用 [`Self::mob_name`] 得到的名字。
    pub fn score(&self, holder: &str, objective: &str) -> Option<i32> {
        self.commands.scoreboard.get(holder, objective)
    }

    /// 命令存储的 SNBT；没有写过是 None。
    pub fn storage(&self, id: &str) -> Option<String> {
        self.commands.storage(id).map(|t| t.to_string())
    }

    /// 放一只生物，得到编号。
    pub fn mob(&mut self, kind: Kind, pos: DVec3) -> u32 {
        self.host.game.mobs.spawn(kind, pos, false, false)
    }

    /// 生物在记分板里的名字（它的 UUID；还没有就给一个）。
    pub fn mob_name(&mut self, id: u32) -> String {
        self.commands.scoreboard_name(&mut self.host, EntityId::Mob(id))
    }

    /// 放一个掉落物，得到编号。
    pub fn drop_item(&mut self, name: &str, count: u8, pos: DVec3) -> u32 {
        let stack = Stack::named(name, count).unwrap_or_else(|| panic!("没有物品 {name}"));
        self.host.add_item(ItemView { id: 0, pos, vel: DVec3::ZERO, stack, age: 0, pickup_delay: 0, on_ground: true }).expect("放不了掉落物")
    }

    /// 存档再读回来：命令引擎的数据走一遍 json，生物、掉落物换成新的编号（和真的读档一样，编号不保留）。
    pub fn save_and_load(&mut self) {
        let mobs: Vec<u32> = self.host.game.mobs.list.iter().map(|m| m.id).collect();
        let items: Vec<u32> = self.host.drops.iter().map(|d| d.id).collect();
        let now = self.host.game.lv.time;
        let saved = self.commands.save(&mobs, &items, now);
        // 编号全部往后挪，认错了就对不上
        let mut new_mobs = Vec::new();
        for m in &mut self.host.game.mobs.list {
            m.id += 1000;
            new_mobs.push(m.id);
        }
        let mut new_items = Vec::new();
        for d in &mut self.host.drops {
            d.id += 1000;
            new_items.push(d.id);
        }
        self.host.next_drop += 1000;
        self.host.riding = self.host.riding.map(|r| r + 1000);
        let packs = sim::commands::packs::Packs::open(Some(self.datapacks.clone()), saved.get("datapacks"));
        let mut fresh = Commands::with_packs(packs, &self.host.game.hooks);
        fresh.restore(&saved, &new_mobs, &new_items, now);
        self.commands = fresh;
    }

    pub fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        View::block(&self.host.game.world, IVec3::new(x, y, z))
    }

    /// 那一格是不是这种方块（不看属性）。
    pub fn is(&self, x: i32, y: i32, z: i32, name: &str) -> bool {
        world::blocks::reg().same_block(self.block(x, y, z), block(name))
    }

    /// 在数据包 `test` 里写一个文件，路径从包的根目录起（`data/…`）；写完要 [`Self::reload`] 才读。
    pub fn write(&self, path: &str, content: &str) {
        self.write_pack("test", path, content);
    }

    /// 在名字是 `pack` 的数据包里写一个文件；数据包按名字排，后面的盖掉前面的。
    pub fn write_pack(&self, pack: &str, path: &str, content: &str) {
        let root = self.datapacks.join(pack);
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap_or(&root)).expect("建不了目录");
        std::fs::write(root.join("pack.mcmeta"), r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#).expect("写不了 pack.mcmeta");
        std::fs::write(file, content).expect("写不了文件");
    }

    /// 从数据包 `test` 里删掉一个文件。
    pub fn remove(&self, path: &str) {
        std::fs::remove_file(self.datapacks.join("test").join(path)).expect("删不掉文件");
    }

    /// 写一个函数：`id` 是 `命名空间:路径`。
    pub fn write_function(&self, id: &str, lines: &str) {
        let (ns, path) = id.split_once(':').expect("要写命名空间");
        self.write(&format!("data/{ns}/function/{path}.mcfunction"), lines);
    }

    pub fn reload(&mut self) {
        self.commands.reload(&self.host.game.hooks);
    }

    /// 重开世界时那样从头读数据包：对话框、伤害种类、附魔的定义只在这时候读。命令引擎的别的数据都是新的，世界不动。
    pub fn reopen(&mut self) {
        let jar = self.commands.packs().jar().map(std::path::Path::to_path_buf);
        self.commands = Commands::with_packs(Packs::open(Some(self.datapacks.clone()), None).with_jar(jar), &self.host.game.hooks);
    }

    /// 走 `n` 刻：每刻先跑命令引擎的，再更新世界。照 `MinecraftServer.tickServer`：刻速先走一步，冻结着（`tick freeze`）
    /// 又没在走刻时世界不动，函数照跑。
    pub fn tick(&mut self, n: u32) {
        for _ in 0..n {
            self.host.game.lv.tick.tick();
            self.commands.tick(&mut self.host);
            if self.host.game.lv.tick.runs() {
                self.host.game.before_world();
                self.host.game.lv.begin_tick();
                self.commands.tick_schedule(&mut self.host);
                self.host.game.tick_world();
                self.commands.ride_tick(&mut self.host);
                // 时刻走一刻（客户端是 `Game::pass_time`）
                let lv = &mut self.host.game.lv;
                if lv.game_rules.on(sim::gamerules::Rule::ADVANCE_TIME) {
                    let t = self.host.clock_part + lv.clock_rate;
                    lv.clock += t.floor() as i64;
                    self.host.clock_part = t.fract();
                }
                for d in &mut self.host.drops {
                    d.age += 1;
                    d.pickup_delay = d.pickup_delay.saturating_sub(1);
                }
            }
        }
    }

    /// 放粒子、放声音这些事件，取出来清空。
    pub fn events(&mut self) -> Vec<sim::level::Event> {
        std::mem::take(&mut self.host.game.lv.events)
    }
}

impl Drop for CommandGame {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.datapacks);
        let _ = std::fs::remove_dir_all(&self.host.debug);
    }
}

fn plain(key: &str, args: &[String]) -> String {
    if args.is_empty() { key.to_string() } else { format!("{key}({})", args.join(", ")) }
}

/// 一条反馈的字，不翻译。
pub fn text(f: &Feedback) -> String {
    let (Feedback::Success(t) | Feedback::Failure(t)) = f;
    t.render(&plain)
}

/// 错误的各个参数，不翻译；要翻译的写成 `键(参数, 参数)`。
pub fn error_args(e: &CommandError) -> Vec<String> {
    fn of(t: &Text) -> Vec<String> {
        match t {
            Text::Translatable { args, .. } => args.clone(),
            Text::TranslatableWith { args, .. } => args.iter().map(|a| a.render(&plain)).collect(),
            Text::Styled { text, .. } => of(text),
            _ => Vec::new(),
        }
    }
    of(&e.message)
}

impl Host for TestHost {
    fn level(&self) -> &Level {
        &self.game.lv
    }
    fn level_mut(&mut self) -> &mut Level {
        &mut self.game.lv
    }
    fn view(&self) -> &dyn View {
        &self.game.world
    }
    fn terrain(&self) -> Option<&world::terrain_gen::Terrain> {
        self.terrain.as_deref()
    }
    fn player(&self) -> &Player {
        &self.game.player
    }
    fn player_mut(&mut self) -> &mut Player {
        &mut self.game.player
    }
    fn mobs(&self) -> &Mobs {
        &self.game.mobs
    }
    fn with_mobs(&mut self, f: &mut dyn FnMut(&mut Mobs, &dyn View)) {
        f(&mut self.game.mobs, &self.game.world)
    }
    fn edit(&mut self, f: &mut dyn FnMut(&mut Edits)) {
        self.game.edit(|e, _| f(e));
    }
    fn clock(&self) -> i64 {
        self.game.lv.clock
    }
    fn set_clock(&mut self, t: i64) {
        (self.game.lv.clock, self.clock_part) = (t, 0.0);
    }
    fn slot(&self, i: usize) -> Slot {
        match i {
            OFFHAND_SLOT => self.game.offhand.clone(),
            // Game 的盔甲是脚、腿、胸、头的次序（同 client 的 Inventory::armor）
            ARMOR_SLOT.. => self.game.armor[ARMOR_SLOT + 3 - i].clone(),
            _ => self.items[i].clone(),
        }
    }
    fn set_slot(&mut self, i: usize, s: Slot) {
        match i {
            OFFHAND_SLOT => self.game.offhand = s,
            ARMOR_SLOT.. => self.game.armor[ARMOR_SLOT + 3 - i] = s,
            _ => self.items[i] = s,
        }
        self.game.held = self.items[0].clone();
    }
    fn selected(&self) -> usize {
        0
    }
    fn give(&mut self, s: Stack) -> u8 {
        let left = sim::item::insert(&mut self.items, s);
        self.game.held = self.items[0].clone();
        left
    }
    fn message(&mut self, text: Text) {
        self.chat.push((text.render(&plain), text.outer_color()));
    }
    fn title(&mut self, t: Titled) {
        self.titles.push(t.shown(|t| (t.render(&plain), t.outer_color())));
    }
    fn translate(&self, key: &str, args: &[String]) -> String {
        plain(key, args)
    }
    fn item_name(&self, id: BlockId) -> Text {
        Text::Literal(world::blocks::reg().item_ident(id).map_or(String::new(), |i| i.as_str().to_string()))
    }
    fn more_usage(&self, _: PermissionLevel) -> Vec<(String, Vec<String>)> {
        self.more_usage.clone()
    }
    fn debug_dir(&self) -> Option<PathBuf> {
        Some(self.debug.clone())
    }
    fn spawn_point(&self) -> DVec3 {
        self.world_spawn.map_or(DVec3::new(0.5, 64.0, 0.5), |(p, ..)| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))
    }
    fn set_world_spawn(&mut self, pos: IVec3, yaw: f32, pitch: f32) {
        self.world_spawn = Some((pos, yaw, pitch));
    }
    fn set_respawn(&mut self, pos: IVec3, yaw: f32, pitch: f32) {
        self.respawn = Some((pos, yaw, pitch));
    }
    fn items(&self) -> Vec<ItemView> {
        self.drops.clone()
    }
    fn set_item(&mut self, v: &ItemView) {
        if let Some(d) = self.drops.iter_mut().find(|d| d.id == v.id) {
            *d = v.clone();
        }
    }
    fn add_item(&mut self, v: ItemView) -> Option<u32> {
        self.next_drop += 1;
        self.drops.push(ItemView { id: self.next_drop, ..v });
        Some(self.next_drop)
    }
    fn remove_item(&mut self, id: u32) {
        self.drops.retain(|d| d.id != id);
    }
    fn riding(&self) -> Option<u32> {
        self.riding
    }
    fn unmount(&mut self) {
        self.riding = None;
    }
}
