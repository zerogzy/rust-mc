//! 多世界命令场景。沿用 level_set 的内存平地，每个维度独立记录方块、高度和已加载的列。

use game::Game;
use game::access::EditWorld;
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::commands::{Commands, Outcome};
use sim::gamerules::Rule;
use sim::hooks::command::{CommandError, PermissionLevel};
use sim::level::Level;
use sim::player::GameMode;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use world::dimension::{DimensionType, overworld};
use world::{AIR, BlockId, Identifier, LevelHeight, STONE, id_of};

fn cave() -> Identifier {
    Identifier::parse("rmc_test:cave").unwrap()
}

struct Land {
    height: LevelHeight,
    blocks: HashMap<[i32; 3], BlockId>,
    loaded: HashSet<(i32, i32)>,
}

struct Worlds {
    active: Identifier,
    lands: HashMap<Identifier, Land>,
    panic_on_edit: bool,
}

impl Blocks for Worlds {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        let land = &self.lands[&self.active];
        if !land.height.contains(y) {
            return AIR;
        }
        land.blocks.get(&[x, y, z]).copied().unwrap_or(if y < 8 { STONE } else { AIR })
    }

    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.lands[&self.active].loaded.contains(&(x.div_euclid(16), z.div_euclid(16)))
    }

    fn height(&self) -> LevelHeight {
        self.lands[&self.active].height
    }
}

impl EditWorld for Worlds {
    fn apply(&mut self, changes: &[([i32; 3], BlockId)]) -> bool {
        assert!(!self.panic_on_edit, "测试：在换世界期间中断编辑");
        self.lands.get_mut(&self.active).unwrap().blocks.extend(changes.iter().copied());
        !changes.is_empty()
    }

    fn turn_to(&mut self, dimension: Identifier) -> bool {
        if !self.lands.contains_key(&dimension) {
            return false;
        }
        self.active = dimension;
        true
    }
}

struct Rig {
    game: Game,
    worlds: Worlds,
}

impl Rig {
    /// 调用方可用维度类型设置各自的比例和默认钟，也可以不设默认钟。
    fn new(main_type: DimensionType, cave_type: DimensionType) -> Self {
        let mut game = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
        game.spawned = true;
        let lands = [(overworld(), main_type.height), (cave(), cave_type.height)];
        game.lv.kind = Arc::new(main_type);
        assert!(game.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
        let mut level = Level::new(1);
        level.dimension = cave();
        level.kind = Arc::new(cave_type);
        game.add_level(level);
        let lands = lands.into_iter().map(|(id, height)| (id, Land { height, blocks: HashMap::new(), loaded: HashSet::new() })).collect();
        Self { game, worlds: Worlds { active: overworld(), lands, panic_on_edit: false } }
    }

    fn with_columns(columns: &[(i32, i32)]) -> Self {
        let main = DimensionType::overworld();
        let mut underground = DimensionType::new(cave(), 0, 128).unwrap();
        underground.has_skylight = false;
        underground.coordinate_scale = 8.0;
        let mut rig = Self::new(main, underground);
        for dimension in [overworld(), cave()] {
            for &column in columns {
                rig.set_column_loaded(dimension, column, true);
            }
        }
        rig
    }

    fn set_column_loaded(&mut self, dimension: Identifier, column: (i32, i32), loaded: bool) {
        let columns = &mut self.worlds.lands.get_mut(&dimension).unwrap().loaded;
        if loaded {
            columns.insert(column);
        } else {
            columns.remove(&column);
        }
    }

    fn in_level<R>(&mut self, dimension: Identifier, f: impl FnOnce(&mut Game, &mut Worlds) -> R) -> R {
        self.game.in_level(dimension, &mut self.worlds, f).unwrap_or_else(|| panic!("前提：{dimension} 已打开"))
    }

    fn execute(&mut self, line: &str) -> Outcome {
        self.game.execute(line, PermissionLevel::Owners, &mut self.worlds)
    }

    #[track_caller]
    fn ok(&mut self, line: &str) -> Outcome {
        let out = self.execute(line);
        assert!(out.error.is_none(), "{line}: {out:?}");
        out
    }

    #[track_caller]
    fn blocks_are(&mut self, pos: IVec3, main: BlockId, underground: BlockId) {
        for (dimension, expected) in [(overworld(), main), (cave(), underground)] {
            self.in_level(dimension, |_, w| {
                assert!(w.column_loaded(pos.x, pos.z), "前提：{dimension} 的 {pos} 已加载");
                assert_eq!(w.block(pos.x, pos.y, pos.z), expected, "{dimension} 的 {pos}");
            });
        }
    }
}

// 能力 level-commands / 命令在哪个世界执行 / 换算后放方块
#[test]
fn scaled_position_places_block_in_cave() {
    let mut rig = Rig::with_columns(&[(0, 0), (1, -1), (0, -1)]);
    let original = IVec3::new(17, 64, -9);
    let scaled = IVec3::new(2, 64, -2);
    for pos in [original, scaled] {
        rig.blocks_are(pos, AIR, AIR);
    }
    let player = (rig.game.id, rig.game.player.pos);

    let out = rig.ok("execute positioned 17 64 -9 in rmc_test:cave run setblock ~ ~ ~ stone");
    assert_eq!(out.results, [(true, 1)]);
    assert_eq!((rig.game.lv.dimension, rig.worlds.active), (overworld(), overworld()));
    assert!(rig.game.present);
    assert_eq!((rig.game.id, rig.game.player.pos), player);
    assert!(!rig.in_level(cave(), |g, _| g.present), "洞穴里没有玩家");
    rig.blocks_are(scaled, AIR, STONE);
    rig.blocks_are(original, AIR, AIR);
}

// 能力 level-commands / 命令在哪个世界执行 / 维度条件和返回
#[test]
fn conditions_follow_the_execution_dimension() {
    let mut rig = Rig::with_columns(&[(0, 0), (1, 2)]);
    let dirt = id_of("dirt").expect("前提：有泥土方块");
    let stones = [IVec3::new(1, 64, 1), IVec3::new(2, 64, 1)];
    let cave_origin = IVec3::new(3, 64, 4);
    let returned = IVec3::new(24, 64, 32);
    let ordinary = IVec3::new(4, 64, 1);
    for pos in stones.into_iter().chain([cave_origin, returned, ordinary]) {
        rig.blocks_are(pos, AIR, AIR);
    }

    rig.ok("execute in rmc_test:cave if dimension rmc_test:cave run setblock 1 64 1 stone");
    rig.ok("execute in rmc_test:cave unless dimension minecraft:overworld run setblock 2 64 1 stone");
    // 把条件里的维度对调，两条命令都不能放方块。
    rig.ok("execute in rmc_test:cave if dimension minecraft:overworld run setblock 3 64 4 stone");
    rig.ok("execute in rmc_test:cave unless dimension rmc_test:cave run setblock 3 64 4 stone");
    rig.ok("execute in rmc_test:cave positioned 3.0 64 4.0 in minecraft:overworld run setblock ~ ~ ~ dirt");
    assert_eq!(rig.ok("setblock 4 64 1 stone").results, [(true, 1)]);

    for pos in stones {
        rig.blocks_are(pos, AIR, STONE);
    }
    rig.blocks_are(cave_origin, AIR, AIR);
    rig.blocks_are(returned, dirt, AIR);
    rig.blocks_are(ordinary, STONE, AIR);
}

// 能力 level-commands / 命令在哪个世界执行 / 缺少维度
#[test]
fn missing_dimension_reports_error_without_running_tail() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    assert!(rig.game.in_level(Identifier::parse("rmc_test:void").unwrap(), &mut rig.worlds, |_, _| ()).is_none());
    let pos = IVec3::new(1, 64, 1);
    rig.blocks_are(pos, AIR, AIR);

    for form in ["in", "if dimension", "unless dimension"] {
        let tail = if form == "in" { " run setblock 1 64 1 stone" } else { "" };
        let line = format!("execute {form} rmc_test:void{tail}");
        let out = rig.execute(&line);
        assert_eq!(out.error.as_ref().and_then(CommandError::key), Some("argument.dimension.invalid"), "{line}: {out:?}");
        rig.blocks_are(pos, AIR, AIR);
    }
    // BuildContexts 和 CommandSourceStack.handleError：条件接 run 时已经分叉，失败不向聊天栏报错。
    for form in ["if dimension", "unless dimension"] {
        let out = rig.ok(&format!("execute {form} rmc_test:void run setblock 1 64 1 stone"));
        assert!(out.feedback.is_empty(), "{out:?}");
        assert_eq!(out.results, [(false, 0)]);
        rig.blocks_are(pos, AIR, AIR);
    }

    assert_eq!(rig.ok("setblock 1 64 1 stone").results, [(true, 1)]);
    rig.blocks_are(pos, STONE, AIR);
}

/// 函数数据包只写到测试专用临时目录，断言失败时也清理。
struct Datapacks(PathBuf);

impl Datapacks {
    fn new(tag: &str) -> Self {
        let packs = Self(std::env::temp_dir().join(format!("rmc-test-{tag}-{}", std::process::id())));
        let pack = packs.0.join("level_commands");
        let functions = pack.join("data/rmc_test/function");
        std::fs::create_dir_all(&functions).expect("建不了测试数据包目录");
        std::fs::write(pack.join("pack.mcmeta"), r#"{"pack":{"description":"","min_format":121,"max_format":121}}"#).expect("写不了 pack.mcmeta");
        std::fs::write(functions.join("place.mcfunction"), "setblock 2 64 1 stone\nreturn 7\n").expect("写不了测试函数");
        packs
    }
}

impl Drop for Datapacks {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// 能力 level-commands / 命令在哪个世界执行 / 函数和结果各用原处
#[test]
fn function_and_result_callback_keep_their_own_dimensions() {
    let packs = Datapacks::new("level-commands-store-return");
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.game.cmd.engine = Commands::new(Some(packs.0.clone()), &rig.game.lv.hooks);
    assert_eq!(rig.game.cmd.engine.functions(), ["rmc_test:place"], "前提：测试函数应载入");
    let stone = IVec3::new(2, 64, 1);
    rig.blocks_are(stone, AIR, AIR);

    // TransferCooldown 是漏斗可读写的数值字段，存放在方块实体的 data[0]。
    let target = IVec3::new(1, 64, 1);
    let cooldown = |g: &Game| g.lv.entities.get(&target).expect("应有漏斗方块实体").data[0];
    for (dimension, initial) in [(overworld(), 2), (cave(), 5)] {
        rig.in_level(dimension, |g, w| {
            let out = g.execute(&format!("setblock 1 64 1 hopper{{TransferCooldown:{initial}}}"), PermissionLevel::Owners, w);
            assert_eq!(out.results, [(true, 1)], "前提：{dimension} 里放上漏斗：{out:?}");
            assert_eq!(cooldown(g), initial);
        });
    }

    rig.ok("execute store result block 1 64 1 TransferCooldown int 1 in rmc_test:cave run function rmc_test:place");

    assert_eq!(rig.in_level(overworld(), |g, _| cooldown(g)), 7, "结果应写回主世界漏斗");
    assert_eq!(rig.in_level(cave(), |g, _| cooldown(g)), 5, "洞穴漏斗不应被写回");
    rig.blocks_are(stone, AIR, STONE);

    // BuildContexts：重定向失败不能把 0 写回原来存放结果的位置。
    rig.ok("execute store success block 1 64 1 TransferCooldown int 1 if dimension rmc_test:void run return 1");
    assert_eq!(rig.in_level(overworld(), |g, _| cooldown(g)), 7);
    assert_eq!(rig.in_level(cave(), |g, _| cooldown(g)), 5);
}

// 能力 level-commands / 命令在哪个世界执行 / 维度条件和返回
#[test]
fn broadcast_and_panic_restore_the_original_player() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.game.set_me(sim::commands::Me::new("Alice", 42));
    rig.ok("execute in rmc_test:cave run say hello");
    assert_eq!(rig.game.cmd.chat.len(), 1);
    assert!(format!("{:?}", rig.game.cmd.chat[0]).contains("Alice"));
    rig.ok("tag @s add kept");
    let player = rig.game.id;
    rig.worlds.panic_on_edit = true;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rig.execute("execute in rmc_test:cave run setblock 3 64 3 stone");
    }));
    rig.worlds.panic_on_edit = false;
    assert!(result.is_err());
    assert_eq!((rig.worlds.active, rig.game.lv.dimension, rig.game.id), (overworld(), overworld(), player));
    assert_eq!(rig.ok("tag @s remove kept").results, [(true, 1)]);
}
