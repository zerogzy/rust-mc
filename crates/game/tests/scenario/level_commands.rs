//! 多世界命令场景。沿用 level_set 的内存平地，每个维度独立记录方块、高度和已加载的列。

use game::Game;
use game::access::EditWorld;
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::commands::{Commands, Outcome};
use sim::commands::{EntityId, ThingKind};
use sim::gamerules::Rule;
use sim::hooks::command::{CommandError, PermissionLevel};
use sim::level::Level;
use sim::mob::Kind;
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

impl Rig {
    #[track_caller]
    fn summon_cow(&mut self, dimension: Identifier, pos: DVec3) -> u32 {
        self.in_level(dimension, |g, w| {
            // 直接在牛所在的世界召唤，不用被测的选择器布置场景。
            let line = format!("summon cow {} {} {}", pos.x, pos.y, pos.z);
            let out = g.execute(&line, PermissionLevel::Owners, w);
            assert_eq!(out.results, [(true, 1)], "前提：{dimension} 召唤牛：{out:?}");
            let [cow] = g.mobs.list.as_slice() else {
                panic!("前提：{dimension} 恰有一头牛");
            };
            assert!(cow.kind == Kind::Cow && cow.alive(), "前提：{dimension} 的牛活着");
            assert_eq!(cow.pos, pos, "前提：{dimension} 牛的位置");
            cow.id
        })
    }
}

fn has_tag(g: &Game, id: EntityId, tag: &str) -> bool {
    g.cmd.engine.tags(id).is_some_and(|tags| tags.contains(tag))
}

// 能力 level-commands / 执行地点和实体所在地 / 空间条件
#[test]
fn spatial_selector_options_stay_in_the_execution_world() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    let pos = DVec3::new(4.5, 64.0, 4.5);
    let main = EntityId::Mob(rig.summon_cow(overworld(), pos));
    let underground = EntityId::Mob(rig.summon_cow(cave(), pos));

    let out = rig.in_level(cave(), |g, w| g.execute("tag @e[type=cow] add unbounded", PermissionLevel::Owners, w));
    assert_eq!(out.results, [(true, 2)], "{out:?}");
    assert!(rig.in_level(overworld(), |g, _| has_tag(g, main, "unbounded")));
    assert!(rig.in_level(cave(), |g, _| has_tag(g, underground, "unbounded")));

    // 每次只加一个条件；两头牛的坐标相同，每个条件都包含这个位置。
    for (option, tag) in [
        ("distance=0..", "by_distance"),
        ("x=4.5", "by_x"),
        ("y=64", "by_y"),
        ("z=4.5", "by_z"),
        ("dx=0", "by_dx"),
        ("dy=0", "by_dy"),
        ("dz=0", "by_dz"),
    ] {
        let line = format!("execute positioned 4.5 64 4.5 run tag @e[type=cow,{option}] add {tag}");
        let out = rig.in_level(cave(), |g, w| g.execute(&line, PermissionLevel::Owners, w));
        assert_eq!(out.results, [(true, 1)], "{line}: {out:?}");
        assert!(rig.in_level(cave(), |g, _| has_tag(g, underground, tag)), "洞穴的牛应有 {tag}");
        assert!(!rig.in_level(overworld(), |g, _| has_tag(g, main, tag)), "主世界的牛不应有 {tag}");
    }
}

// 能力 level-commands / 执行地点和实体所在地 / 跨世界取最近一个
#[test]
fn nearest_cow_is_chosen_across_worlds_and_killed_there() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    let origin = rig.game.player.pos;
    let main = rig.summon_cow(overworld(), origin + DVec3::X * 10.0);
    let underground = rig.summon_cow(cave(), origin + DVec3::X);

    assert_eq!(rig.ok("tag @e[type=cow,sort=nearest,limit=1] add nearest").results, [(true, 1)]);
    assert!(rig.in_level(cave(), |g, _| has_tag(g, EntityId::Mob(underground), "nearest")));
    assert!(!rig.in_level(overworld(), |g, _| has_tag(g, EntityId::Mob(main), "nearest")));

    assert_eq!(rig.ok("kill @e[type=cow,tag=nearest]").results, [(true, 1)]);
    assert!(rig.in_level(overworld(), |g, _| g.mobs.get(main).is_some_and(|cow| cow.alive())), "主世界的牛应仍活着");
    assert!(!rig.in_level(cave(), |g, _| g.mobs.get(underground).is_some_and(|cow| cow.alive())), "洞穴的牛应已死亡");
}

// 能力 level-commands / 执行地点和实体所在地 / 分叉和执行者
#[test]
fn as_preserves_execution_location_and_at_uses_each_cows_location() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    let dirt = id_of("dirt").expect("前提：有泥土方块");
    let player = (rig.game.id, rig.game.player.pos);
    let origin = player.1.floor().as_ivec3();
    let main_feet = IVec3::new(4, 64, 4);
    let cave_feet = IVec3::new(7, 64, 6);
    let center = DVec3::new(0.5, 0.0, 0.5);
    let main = EntityId::Mob(rig.summon_cow(overworld(), main_feet.as_dvec3() + center));
    let underground = EntityId::Mob(rig.summon_cow(cave(), cave_feet.as_dvec3() + center));
    for pos in [origin, main_feet, cave_feet] {
        rig.blocks_are(pos, AIR, AIR);
    }

    assert_eq!(rig.ok("execute as @e[type=cow] run tag @s add branched").results, [(true, 1), (true, 1)]);
    assert!(rig.in_level(overworld(), |g, _| has_tag(g, main, "branched")));
    assert!(rig.in_level(cave(), |g, _| has_tag(g, underground, "branched")));
    assert!(!rig.in_level(overworld(), |g, _| has_tag(g, EntityId::Player(player.0), "branched")));

    // 两条分支都从玩家原处放泥土，第二次放同一块不会改变方块。
    rig.ok("execute as @e[type=cow] run setblock ~ ~ ~ dirt");
    rig.blocks_are(origin, dirt, AIR);
    rig.blocks_are(main_feet, AIR, AIR);
    rig.blocks_are(cave_feet, AIR, AIR);

    assert_eq!(rig.ok("execute as @e[type=cow] at @s run setblock ~ ~ ~ stone").results, [(true, 1), (true, 1)]);
    rig.blocks_are(origin, dirt, AIR);
    rig.blocks_are(main_feet, STONE, AIR);
    rig.blocks_are(cave_feet, AIR, STONE);
    assert_eq!((rig.game.lv.dimension, rig.worlds.active), (overworld(), overworld()));
    assert!(rig.game.present);
    assert_eq!((rig.game.id, rig.game.player.pos), player);
}

// 能力 level-commands / 执行地点和实体所在地 / 跨世界看自己
#[test]
fn self_selector_keeps_the_player_when_spatial_player_selector_cannot_see_them() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    let player = rig.game.id;
    let id = EntityId::Player(player);
    assert_eq!(rig.game.player.pos, DVec3::new(0.5, 64.0, 0.5));
    assert_eq!(rig.ok("execute if entity @a[distance=0..]").results, [(true, 1)]);

    // 进洞穴后把执行坐标设回和玩家相同的位置，单独检查维度隔离。
    assert_eq!(
        rig.ok("execute in rmc_test:cave positioned 0.5 64 0.5 run tag @s add cross_world_self").results,
        [(true, 1)],
    );
    let out = rig.execute("execute in rmc_test:cave positioned 0.5 64 0.5 run tag @a[distance=0..] add spatial_player");
    assert_eq!(out.results, [(false, 0)], "{out:?}");

    rig.in_level(overworld(), |g, _| {
        assert_eq!(g.ids(), [player]);
        let tags = g.cmd.engine.tags(id).expect("玩家应有 @s 加的标签");
        assert_eq!(tags.len(), 1);
        assert!(tags.contains("cross_world_self"));
    });
    assert!(rig.in_level(cave(), |g, _| g.ids().is_empty()), "洞穴里不应有玩家");
}

// 能力 level-commands / 执行地点和实体所在地 / 标记实体的空间隔离
#[test]
fn marker_selectors_and_at_use_the_markers_world() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    let feet = IVec3::new(6, 64, 7);
    let origin = rig.game.player.pos.floor().as_ivec3();
    let marker = rig.in_level(cave(), |g, w| {
        let out = g.execute("summon minecraft:marker 6.5 64 7.5", PermissionLevel::Owners, w);
        assert_eq!(out.results, [(true, 1)], "前提：洞穴召唤标记实体：{out:?}");
        let [marker] = g.cmd.engine.things() else {
            panic!("前提：恰有一个命令实体");
        };
        assert_eq!(marker.kind, ThingKind::Marker);
        assert_eq!(marker.pos, DVec3::new(6.5, 64.0, 7.5));
        EntityId::Thing(marker.id)
    });
    rig.blocks_are(feet, AIR, AIR);
    rig.blocks_are(origin, AIR, AIR);

    let bounded = "execute positioned 6.5 64 7.5 run tag @e[type=marker,distance=0..] add in_cave";
    let out = rig.in_level(cave(), |g, w| g.execute(bounded, PermissionLevel::Owners, w));
    assert_eq!(out.results, [(true, 1)], "{out:?}");
    assert!(rig.in_level(cave(), |g, _| has_tag(g, marker, "in_cave")));
    // 主世界从同一坐标查找时选不到标记，去掉距离条件后跨两个世界只查到这一个。
    assert_eq!(rig.ok("execute positioned 6.5 64 7.5 unless entity @e[type=marker,distance=0..]").results, [(true, 1)]);
    assert_eq!(rig.ok("execute if entity @e[type=marker]").results, [(true, 1)]);

    assert_eq!(rig.ok("execute as @e[type=marker] at @s run setblock ~ ~ ~ stone").results, [(true, 1)]);
    rig.blocks_are(feet, AIR, STONE);
    rig.blocks_are(origin, AIR, AIR);

    let saved = rig.game.cmd.engine.save(&[], &[], 0);
    rig.game.cmd.engine = Commands::default();
    rig.game.cmd.engine.restore(&saved, &[], &[], 0);
    assert!(rig.game.cmd.engine.things().is_empty());
    rig.in_level(cave(), |g, _| {
        assert_eq!(g.cmd.engine.things().len(), 1);
        assert_eq!(g.cmd.engine.things()[0].pos, DVec3::new(6.5, 64.0, 7.5));
        assert!(has_tag(g, marker, "in_cave"));
    });
}
