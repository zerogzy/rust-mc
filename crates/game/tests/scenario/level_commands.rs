//! 多世界命令场景。沿用 level_set 的内存平地，每个维度独立记录方块、高度和已加载的列。

use game::Game;
use game::access::EditWorld;
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::commands::{Commands, Outcome};
use sim::commands::{EntityId, ThingKind};
use sim::gamerules::Rule;
use sim::hooks::command::{CommandError, PermissionLevel};
use sim::level::{Event, Level};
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
    refuse_once: Option<Identifier>,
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
        if self.refuse_once == Some(dimension) {
            self.refuse_once = None;
            return false;
        }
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
        Self { game, worlds: Worlds { active: overworld(), lands, panic_on_edit: false, refuse_once: None } }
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

#[test]
fn selector_refused_dimension_does_not_report_partial_success() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.ok("summon marker 1 64 1");
    rig.worlds.lands.remove(&cave());
    let out = rig.execute("tag @e[type=marker] add partial");
    assert_eq!(out.error.as_ref().and_then(CommandError::key), Some("argument.dimension.invalid"), "{out:?}");
    let marker = EntityId::Thing(rig.game.cmd.engine.things()[0].id);
    assert!(!has_tag(&rig.game, marker, "partial"));
}

#[test]
fn removed_executor_uses_the_position_at_removal() {
    let packs = Datapacks::new("level-commands-moved");
    std::fs::write(packs.0.join("level_commands/data/rmc_test/function/place.mcfunction"),
        "data merge entity @s {Pos:[8.0d,65.0d,9.0d]}\nkill @s\nexecute at @s run setblock ~ ~ ~ stone\n").unwrap();
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.game.cmd.engine = Commands::new(Some(packs.0.clone()), &rig.game.lv.hooks);
    rig.ok("execute in rmc_test:cave run summon marker 6 64 7");
    rig.ok("execute as @e[type=marker] run function rmc_test:place");
    assert!(rig.in_level(cave(), |g, _| g.cmd.engine.things().is_empty()));
    rig.blocks_are(IVec3::new(6, 64, 7), AIR, AIR);
    rig.blocks_are(IVec3::new(8, 65, 9), AIR, STONE);
}

#[test]
fn nested_as_self_keeps_the_position_at_removal() {
    let packs = Datapacks::new("level-commands-nested");
    std::fs::write(packs.0.join("level_commands/data/rmc_test/function/place.mcfunction"),
        "data merge entity @s {Pos:[8.0d,65.0d,9.0d]}\nexecute as @s run kill @s\nexecute at @s run setblock ~ ~ ~ stone\n").unwrap();
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.game.cmd.engine = Commands::new(Some(packs.0.clone()), &rig.game.lv.hooks);
    rig.ok("execute in rmc_test:cave run summon marker 6 64 7");
    rig.ok("execute as @e[type=marker] run function rmc_test:place");
    assert!(rig.in_level(cave(), |g, _| g.cmd.engine.things().is_empty()));
    rig.blocks_are(IVec3::new(6, 64, 7), AIR, AIR);
    rig.blocks_are(IVec3::new(8, 65, 9), AIR, STONE);
}

#[test]
fn removed_executor_keeps_its_world_and_position_for_at() {
    let packs = Datapacks::new("level-commands-left");
    std::fs::write(packs.0.join("level_commands/data/rmc_test/function/place.mcfunction"),
        "kill @s\nexecute at @s run setblock ~ ~ ~ stone\n").unwrap();
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.game.cmd.engine = Commands::new(Some(packs.0.clone()), &rig.game.lv.hooks);
    rig.ok("execute in rmc_test:cave run summon marker 6 64 7");
    rig.ok("execute as @e[type=marker] run function rmc_test:place");
    assert!(rig.in_level(cave(), |g, _| g.cmd.engine.things().is_empty()));
    rig.blocks_are(IVec3::new(6, 64, 7), AIR, STONE);
}

#[test]
fn selector_shuffle_does_not_advance_the_level_rng() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.ok("summon marker 1 64 1");
    rig.ok("summon marker 2 64 2");
    let mut expected = Level::new(1);
    rig.game.lv = Level::new(1);
    rig.ok("execute if entity @e[type=marker,sort=random,limit=1]");
    assert_eq!(rig.game.lv.random(), expected.random());
}

#[test]
fn selector_shuffle_replays_the_same_sequence() {
    let run = || {
        let mut rig = Rig::with_columns(&[(0, 0)]);
        rig.ok("summon marker 1 64 1");
        rig.ok("summon marker 2 64 2");
        // 直接读两个标记的标签，不用选择器反查（标记的包围盒是零尺寸，distance=0 框不住它）。
        let ids: Vec<EntityId> = rig.game.cmd.engine.things().iter().map(|t| EntityId::Thing(t.id)).collect();
        let [one, two] = ids[..] else { panic!("前提：恰有两个标记：{ids:?}") };
        (0..16).map(|_| {
            rig.ok("tag @e[type=marker,sort=random,limit=1] add picked");
            let first = has_tag(&rig.game, one, "picked");
            assert_ne!(first, has_tag(&rig.game, two, "picked"), "每次恰好选中一个");
            assert_eq!(rig.ok("tag @e[tag=picked] remove picked").results, [(true, 1)]);
            first
        }).collect::<Vec<_>>()
    };
    let first = run();
    assert!(first.contains(&true) && first.contains(&false));
    assert_eq!(first, run());
}

#[test]
fn refused_predicate_visit_never_runs_unless() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.worlds.refuse_once = Some(overworld());
    let out = rig.execute(r#"execute in rmc_test:cave unless predicate {type:"entity_properties",entity:"this",predicate:{entity_type:"minecraft:player"}} run setblock 1 64 1 stone"#);
    assert_eq!(rig.worlds.refuse_once, None);
    assert!(!out.results.iter().any(|r| r.0), "{out:?}");
    rig.blocks_are(IVec3::new(1, 64, 1), AIR, AIR);
}

#[test]
fn refused_nested_player_visit_reports_error() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.worlds.refuse_once = Some(overworld());
    let out = rig.execute("execute in rmc_test:cave run gamemode survival");
    assert_eq!(out.error.as_ref().and_then(CommandError::key), Some("argument.dimension.invalid"), "{out:?}");
    assert_eq!(rig.game.player.mode, GameMode::Creative);
    assert_eq!((rig.game.lv.dimension, rig.worlds.active), (overworld(), overworld()));
}

#[test]
fn panic_restores_player_after_nested_clone() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.game.set_me(sim::commands::Me::new("Alice", 1));
    let mut bob = game::Someone::new(sim::commands::Me::new("Bob", 2), GameMode::Survival);
    bob.player = sim::player::Player::new(DVec3::new(3.0, 64.0, 3.0), GameMode::Survival);
    bob.spawned = true;
    rig.game.join(bob);
    rig.ok("tag @s add kept");
    rig.ok("setblock 1 64 1 stone");
    let player = rig.game.id;
    rig.worlds.panic_on_edit = true;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rig.execute("execute as Bob run clone 1 64 1 1 64 1 to rmc_test:cave 2 64 2");
    }));
    rig.worlds.panic_on_edit = false;
    assert!(result.is_err());
    assert_eq!((rig.worlds.active, rig.game.lv.dimension, rig.game.id), (overworld(), overworld(), player));
    assert_eq!(rig.ok("tag @s remove kept").results, [(true, 1)]);
}

// 两个世界的随机数状态相同时，用 UUID 也要能找到各自的实体。
#[test]
fn selector_uuid_is_unique_across_equal_seeds() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.game.lv = Level::new(1);
    let ids = [overworld(), cave()].map(|dim| rig.in_level(dim, |g, w| {
        for line in ["summon marker 1 64 1", "data get entity @e[type=marker,distance=0..,limit=1] UUID"] {
            let out = g.execute(line, PermissionLevel::Owners, w);
            assert!(out.results.iter().any(|r| r.0), "{line}：{out:?}");
        }
        let id = EntityId::Thing(g.cmd.engine.things()[0].id);
        (id, g.cmd.engine.uuid_of(id).unwrap())
    }));
    assert_ne!(ids[0].1, ids[1].1);
    for (id, uuid) in ids {
        assert_eq!(rig.game.cmd.engine.by_uuid(uuid), Some(id));
    }
}

/// 照 commands_world_rules 的做法放箱子，直接还原第 5 格的泥土。
fn put_clone_chest(g: &mut Game, w: &mut Worlds, pos: IVec3, count: u8) -> BlockId {
    let chest = id_of("chest").expect("前提：有箱子方块");
    assert!(w.apply(&[(pos.to_array(), chest)]));
    let mut items = vec![None; sim::level::slot_count(chest)];
    items[4] = Some(sim::item::Stack::named("dirt", count).expect("前提：有泥土物品"));
    g.lv.restore(pos, sim::level::kind(chest), sim::level::BlockEntity { items, ..Default::default() });
    chest
}

/// 读出所有非空槽位；没有方块实体时返回 None。
fn clone_chest_items(g: &Game, pos: IVec3) -> Option<Vec<(usize, &'static str, u8)>> {
    let chest = g.lv.entities.get(&pos)?;
    Some(chest.items.iter().enumerate().filter_map(|(slot, stack)| {
        stack.as_ref().map(|stack| (slot, stack.name(), stack.count))
    }).collect())
}

#[test]
fn clone_preserves_hive_guests_on_copy_and_move() {
    use sim::mob::bee::{Guest, Hive};
    let mut rig = Rig::with_columns(&[(0, 0)]);
    let p = IVec3::new(3, 64, 3);
    let q = IVec3::new(4, 64, 3);
    let hive = Hive { bees: vec![Guest { ticks: 100, min: 600, nectar: true, ..Default::default() }] };
    rig.ok("setblock 3 64 3 beehive");
    rig.game.mobs.hives.insert(p, hive.clone());
    rig.ok("clone 3 64 3 3 64 3 to rmc_test:cave 3 64 3");
    assert_eq!(rig.game.mobs.hives.get(&p), Some(&hive));
    rig.in_level(cave(), |g, _| assert_eq!(g.mobs.hives.get(&p), Some(&hive)));
    rig.ok("clone from rmc_test:cave 3 64 3 3 64 3 4 64 3 replace move");
    assert_eq!(rig.game.mobs.hives.get(&q), Some(&hive));
    rig.in_level(cave(), |g, _| assert!(!g.mobs.hives.contains_key(&p)));
    rig.ok("clone 1 64 1 1 64 1 4 64 3");
    assert!(!rig.game.mobs.hives.contains_key(&q));
    assert_eq!(rig.game.mobs.hives.get(&p), Some(&hive));
}

// 能力 level-commands / 在两个世界之间复制 / 同坐标复制
#[test]
fn clone_copies_same_coordinates_across_worlds() {
    let mut rig = Rig::with_columns(&[(0, 0), (1, 0)]);
    let chest_pos = IVec3::new(16, 64, 8);
    let button_pos = IVec3::new(17, 64, 8);
    let button = id_of("stone_button[face=floor,powered=true]").expect("前提：有按下的地面石按钮");
    let scheduled = (15, -1, button_pos, false, sim::level::TICK_VANILLA);
    let items = Some(vec![(4, "dirt", 3)]);

    let (main_scale, chest) = rig.game.in_level(overworld(), &mut rig.worlds, |g, w| {
        let chest = put_clone_chest(g, w, chest_pos, 3);
        assert!(w.apply(&[((button_pos - IVec3::Y).to_array(), STONE), (button_pos.to_array(), button)]));
        g.lv.time = 100;
        g.lv.schedule(button_pos, scheduled.0, scheduled.1, false);
        assert_eq!(clone_chest_items(g, chest_pos), items);
        assert_eq!(g.lv.waiting(), [scheduled]);
        (g.lv.kind.coordinate_scale, chest)
    }).unwrap();
    rig.game.in_level(cave(), &mut rig.worlds, |g, w| {
        assert_ne!(g.lv.kind.coordinate_scale, main_scale, "前提：两边坐标比例不同");
        assert_eq!(w.block(16, 64, 8), AIR);
        assert_eq!(w.block(17, 64, 8), AIR);
        assert!(w.apply(&[((button_pos - IVec3::Y).to_array(), STONE)]));
        // 游戏刻由各维度共用，切换不能改变到期时间。
        assert_eq!(g.lv.time, 100);
        assert_eq!(clone_chest_items(g, chest_pos), None);
        assert!(g.lv.waiting().is_empty());
    }).unwrap();

    // 两端都从同一命令源解相对坐标，洞穴的目标不能按八倍比例缩放。
    let out = rig.ok("execute positioned 16 64 8 run clone from minecraft:overworld ~ ~ ~ ~1 ~ ~ to rmc_test:cave ~ ~ ~");
    assert_eq!(out.results, [(true, 2)]);
    for dimension in [overworld(), cave()] {
        rig.game.in_level(dimension, &mut rig.worlds, |g, w| {
            assert_eq!(w.block(16, 64, 8), chest, "{dimension} 的箱子");
            assert_eq!(w.block(17, 64, 8), button, "{dimension} 的按钮");
            assert_eq!(clone_chest_items(g, chest_pos), items, "{dimension} 的箱子内容");
            assert_eq!(g.lv.waiting(), [scheduled], "{dimension} 的方块计划刻");
        }).unwrap();
    }

    rig.game.in_level(cave(), &mut rig.worlds, |g, _| {
        let stack = g.lv.entities.get_mut(&chest_pos).unwrap().items[4].take().unwrap();
        assert_eq!((stack.name(), stack.count), ("dirt", 3));
        assert_eq!(clone_chest_items(g, chest_pos), Some(vec![]));
    }).unwrap();
    rig.game.in_level(overworld(), &mut rig.worlds, |g, _| {
        assert_eq!(clone_chest_items(g, chest_pos), items, "主世界的箱子仍有三个泥土");
    }).unwrap();
}

// 能力 level-commands / 在两个世界之间复制 / 省略一端并移动
#[test]
fn clone_defaults_each_omitted_dimension_to_the_command_source() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    let dirt = id_of("dirt").expect("前提：有泥土方块");
    let cells = [1, 2, 5, 6, 9];
    let blocks = |w: &Worlds| cells.map(|x| w.block(x, 64, 5));
    rig.game.in_level(overworld(), &mut rig.worlds, |_, w| {
        assert!(w.apply(&[([1, 64, 5], STONE)]));
        assert_eq!(blocks(w), [STONE, AIR, AIR, AIR, AIR]);
    }).unwrap();
    rig.game.in_level(cave(), &mut rig.worlds, |_, w| {
        assert!(w.apply(&[([5, 64, 5], dirt), ([6, 64, 5], dirt)]));
        assert_eq!(blocks(w), [AIR, AIR, dirt, dirt, AIR]);
    }).unwrap();

    // 命令源在洞穴，省略 to 时把石头移过去，空气不能盖掉第二格泥土。
    let out = rig.ok("execute in rmc_test:cave run clone from minecraft:overworld 1 64 5 2 64 5 5 64 5 masked move");
    assert_eq!(out.results, [(true, 1)]);
    for (dimension, expected) in [(overworld(), [AIR; 5]), (cave(), [AIR, AIR, STONE, dirt, AIR])] {
        rig.game.in_level(dimension, &mut rig.worlds, |_, w| {
            assert_eq!(blocks(w), expected, "移动后 {dimension} 的方块");
        }).unwrap();
    }

    // 命令源仍在洞穴，省略 from 时从洞穴读石头，复制回主世界另一处。
    let out = rig.ok("execute in rmc_test:cave run clone 5 64 5 5 64 5 to minecraft:overworld 9 64 5");
    assert_eq!(out.results, [(true, 1)]);
    for (dimension, expected) in [(overworld(), [AIR, AIR, AIR, AIR, STONE]), (cave(), [AIR, AIR, STONE, dirt, AIR])] {
        rig.game.in_level(dimension, &mut rig.worlds, |_, w| {
            assert_eq!(blocks(w), expected, "复制后 {dimension} 的方块");
        }).unwrap();
    }
}

#[test]
fn clone_checks_interior_columns_with_reversed_corners() {
    let mut rig = Rig::with_columns(&[(0, 0), (1, 0), (2, 0)]);
    rig.ok("setblock 32 64 0 stone");
    rig.ok("execute in rmc_test:cave run setblock 17 64 0 stone");
    rig.set_column_loaded(overworld(), (1, 0), false);
    let out = rig.execute("clone 32 64 0 0 64 0 to rmc_test:cave 0 64 0 replace move");
    assert_eq!(out.error.as_ref().and_then(CommandError::key), Some("argument.pos.unloaded"), "{out:?}");
    rig.set_column_loaded(overworld(), (1, 0), true);
    rig.blocks_are(IVec3::new(32, 64, 0), STONE, AIR);
    rig.blocks_are(IVec3::new(17, 64, 0), AIR, STONE);
}

// 能力 level-commands / 在两个世界之间复制 / 写前检查
#[test]
fn clone_validates_both_worlds_before_writing() {
    let mut rig = Rig::with_columns(&[(0, 0), (1, 0)]);
    let dirt = id_of("dirt").expect("前提：有泥土方块");
    rig.game.in_level(overworld(), &mut rig.worlds, |g, w| {
        put_clone_chest(g, w, IVec3::new(14, 64, 5), 3);
        assert!(w.apply(&[([15, 64, 5], STONE)]));
        g.lv.schedule(IVec3::new(15, 64, 5), 15, 0, false);
    }).unwrap();
    rig.game.in_level(cave(), &mut rig.worlds, |g, w| {
        put_clone_chest(g, w, IVec3::new(15, 64, 5), 7);
        assert!(w.apply(&[([16, 64, 5], dirt)]));
    }).unwrap();

    // 内存地形即使列未加载也能读取，直接核对两个世界的方块、箱子和计划刻。
    let snapshot = |rig: &mut Rig| [overworld(), cave()].map(|dimension| {
        rig.game.in_level(dimension, &mut rig.worlds, |g, w| {
            let cells = [14, 15, 16].map(|x| (w.block(x, 64, 5), clone_chest_items(g, IVec3::new(x, 64, 5))));
            (cells, g.lv.waiting())
        }).unwrap()
    });
    let before = snapshot(&mut rig);
    assert_eq!(before[0].0[0].1, Some(vec![(4, "dirt", 3)]));
    assert_eq!(before[1].0[1].1, Some(vec![(4, "dirt", 7)]));

    for (line, key, unloaded) in [
        ("clone from rmc_test:void 14 64 5 15 64 5 to rmc_test:cave 15 64 5 replace move", "argument.dimension.invalid", None),
        ("clone from minecraft:overworld 14 64 5 15 64 5 to rmc_test:cave 15 64 5 replace move", "argument.pos.unloaded", Some((overworld(), (0, 0)))),
        // 目标起点 x=15 已加载，只有目标范围另一端 x=16 未加载。
        ("clone from minecraft:overworld 14 64 5 15 64 5 to rmc_test:cave 15 64 5 replace move", "argument.pos.unloaded", Some((cave(), (1, 0)))),
        ("clone from minecraft:overworld 14 64 5 15 64 5 to minecraft:overworld 15 64 5 replace normal", "commands.clone.overlap", None),
    ] {
        if let Some((dimension, column)) = unloaded {
            rig.set_column_loaded(dimension, column, false);
        }
        let out = rig.execute(line);
        assert_eq!(out.error.as_ref().and_then(CommandError::key), Some(key), "{line}：{out:?}");
        assert_eq!(snapshot(&mut rig), before, "{line}：报错时两边都不能改动");
        if let Some((dimension, column)) = unloaded {
            rig.set_column_loaded(dimension, column, true);
        }
    }
}

// 能力 level-commands / 各世界的管理命令 / 选钟
#[test]
fn time_set_uses_the_execution_dimensions_default_clock() {
    let mut cave_type = DimensionType::new(cave(), 0, 128).unwrap();
    cave_type.default_clock = Some(Identifier::parse("minecraft:the_end").unwrap());
    let mut rig = Rig::new(DimensionType::overworld(), cave_type);

    // 给两个钟设不同的初值，且都不同于洞穴命令要写入的值。
    assert_eq!(rig.ok("time of minecraft:overworld set 37").results, [(true, 37)]);
    assert_eq!(rig.ok("time of minecraft:the_end set 59").results, [(true, 59)]);
    assert_eq!(rig.ok("execute in rmc_test:cave run time set 100").results, [(true, 100)]);

    assert_eq!(rig.ok("time of minecraft:the_end query time").results, [(true, 100)]);
    assert_eq!(rig.ok("time of minecraft:overworld query time").results, [(true, 37)]);
}

// 能力 level-commands / 各世界的管理命令 / 没有默认钟
#[test]
fn time_reports_a_missing_default_clock_but_allows_explicit_clock_and_gametime() {
    // 维度名和类型名不同，报错时必须指出维度类型。
    let cave_type_id = Identifier::parse("rmc_test:clockless").unwrap();
    let mut cave_type = DimensionType::new(cave_type_id, 0, 128).unwrap();
    cave_type.default_clock = None;
    let mut rig = Rig::new(DimensionType::overworld(), cave_type);
    rig.game.lv.time = 321;
    assert_eq!(rig.ok("time of minecraft:overworld set 37").results, [(true, 37)]);

    let out = rig.execute("execute in rmc_test:cave run time set 100");
    let error = out.error.as_ref().expect("没有默认钟时应报错");
    assert_eq!(error.key(), Some("commands.time.no_default_clock"));
    assert_eq!(error.args(), [cave_type_id.as_str()]);
    assert_eq!(out.results, [(false, 0)]);
    assert_eq!(rig.ok("time of minecraft:overworld query time").results, [(true, 37)]);

    let out = rig.ok("execute in rmc_test:cave run time of minecraft:overworld set 200");
    assert_eq!(out.results, [(true, 200)]);
    assert_eq!(rig.ok("time of minecraft:overworld query time").results, [(true, 200)]);

    // 游戏刻与刚设定的钟值不同，查询时无需默认钟。
    assert_eq!(rig.ok("execute in rmc_test:cave run time query gametime").results, [(true, 321)]);
}

// level-commands / 执行地点和实体所在地 / 未命名实体用所在世界的名字
#[test]
fn selector_names_remote_entities() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.summon_cow(cave(), DVec3::new(2.5, 64.0, 2.5));
    rig.ok("execute in rmc_test:cave run summon marker 3 64 3");
    rig.ok(r#"execute in rmc_test:cave run summon item 4 64 4 {Item:{id:"minecraft:apple",count:1}}"#);
    for (ty, name) in [("cow", "entity.minecraft.cow"), ("marker", "entity.minecraft.marker"), ("item", "item.minecraft.apple")] {
        rig.game.cmd.chat.clear();
        rig.ok(&format!(r#"tellraw @s {{selector:"@e[type={ty}]"}}"#));
        let [line] = rig.game.cmd.chat.as_slice() else { panic!("应只发一行") };
        assert_eq!(line.render(&|key, _| key.to_owned()), name);
    }
}

// level-commands / 执行地点和实体所在地 / 同一刻改规则再杀异维度的牛
#[test]
fn kill_uses_current_mob_drops_in_cave() {
    for drops in [true, false] {
        let mut rig = Rig::with_columns(&[(0, 0)]);
        let id = rig.summon_cow(cave(), DVec3::new(2.5, 64.0, 2.5));
        rig.in_level(cave(), |g, _| g.mobs.world.drops = !drops);
        // 规则要真的改一次：先设成反的（本来就是的话这条只报"没变"），再设成要测的
        rig.execute(&format!("gamerule mob_drops {}", !drops));
        rig.ok(&format!("gamerule mob_drops {drops}"));
        assert_eq!(rig.ok("kill @e[type=cow]").results, [(true, 1)]);
        rig.in_level(cave(), |g, _| {
            assert!(!g.mobs.get(id).unwrap().alive());
            assert_eq!(g.mobs.out.events.iter().any(|e| matches!(e, Event::Throw { .. })), drops);
        });
    }
}

// level-commands / 命令在哪个世界执行 / 停声和挥手送到玩家所在世界
#[test]
fn stopsound_and_swing_reach_the_overworld_player() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.ok("execute in rmc_test:cave run stopsound @s");
    rig.ok("execute in rmc_test:cave run swing @s offhand whack 10");
    let events = &rig.game.lv.events;
    assert!(events.iter().any(|e| matches!(e, Event::StopSound { source: None, name: None })));
    assert!(events.iter().any(|e| matches!(e, Event::Swing { offhand: true, ticks: 10 })));
}

// level-commands / 命令在哪个世界执行 / 路标列表报执行维度
#[test]
fn waypoint_list_names_the_execution_dimension() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    let out = rig.ok("execute in rmc_test:cave run waypoint list");
    let [sim::hooks::command::Feedback::Success(line)] = out.feedback.as_slice() else { panic!("{out:?}") };
    assert_eq!(line.render(&|key, args| format!("{key}({})", args.join(", "))), "commands.waypoint.list.empty(rmc_test:cave)");
}

// level-commands / 执行地点和实体所在地 / 传送后看向异维度的实体
#[test]
fn tp_faces_remote_entity_after_moving() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.summon_cow(cave(), DVec3::new(6.5, 68.0, 2.5));
    rig.ok("tp @s 2.5 64 2.5 facing entity @e[type=cow,limit=1] feet");
    assert_eq!((rig.game.player.y_rot, rig.game.player.x_rot), (-90.0, -45.0));
}

// level-commands / 执行地点和实体所在地 / 跨维度传送改任何东西之前就失败
#[test]
fn cross_dimension_teleports_fail_without_writing() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    let pig_at = DVec3::new(2.5, 64.0, 2.5);
    rig.ok("execute in rmc_test:cave run summon pig 2.5 64 2.5");
    rig.ok("execute in rmc_test:cave run summon marker 3 64 3");
    rig.ok("execute in rmc_test:cave run ride @e[type=marker,limit=1] mount @e[type=pig,limit=1]");
    let marker = EntityId::Thing(rig.in_level(cave(), |g, _| g.cmd.engine.things()[0].id));
    let rider = rig.game.cmd.engine.rides(marker);
    assert!(rider.is_some(), "前提：标记骑在猪上");
    let player = rig.game.player.pos;
    for line in [
        "tp @e[type=marker] 0 80 0",
        "tp @e[type=marker] @s",
        "tp @s @e[type=pig,limit=1]",
        "execute in rmc_test:cave run tp @s ~ ~ ~",
        "spreadplayers 0 0 1 8 false @e[type=pig]",
        "gamemode spectator",
        "spectate @e[type=pig,limit=1]",
    ] {
        let out = rig.execute(line);
        if line.starts_with("gamemode") {
            assert!(out.error.is_none(), "{line}: {out:?}");
            continue;
        }
        let Some(error) = out.error else { panic!("{line} 应当失败") };
        assert_eq!(error.message.render(&|key, _| key.to_owned()), "暂不支持跨维度传送", "{line}");
        assert_eq!(rig.game.cmd.engine.rides(marker), rider, "{line}：骑乘关系不动");
        assert_eq!(rig.game.player.pos, player, "{line}：玩家不动");
        rig.in_level(cave(), |g, _| assert_eq!(g.mobs.list[0].pos, pig_at, "{line}：猪不动"));
    }
}

#[test]
fn rotate_writes_remote_angles_and_reads_remote_facing_anchor() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.ok("execute in rmc_test:cave run summon pig 2.0 64 2.0 {Rotation:[0f,0f]}");
    rig.ok("execute in rmc_test:cave run summon marker 6.0 64 2.0 {Tags:[\"cave_anchor\"]}");
    rig.ok("summon marker 2.0 68 6.0 {Tags:[\"main_anchor\"]}");
    let angles = |rig: &mut Rig| rig.in_level(cave(), |g, _| {
        let [pig] = g.mobs.list.as_slice() else { panic!("洞穴应恰有一头猪") };
        (pig.yaw, pig.pitch)
    });
    assert_eq!(angles(&mut rig), (0.0, 0.0));
    assert_eq!(rig.ok("rotate @e[type=pig,limit=1] 90 10").results, [(true, 1)]);
    assert_eq!(angles(&mut rig), (90.0, 10.0));
    assert_eq!(rig.ok("rotate @e[type=pig,limit=1] facing entity @e[tag=cave_anchor,limit=1] feet").results, [(true, 1)]);
    assert_eq!(angles(&mut rig), (-90.0, 0.0));
    assert_eq!(rig.ok("rotate @e[type=pig,limit=1] facing entity @e[tag=main_anchor,limit=1] feet").results, [(true, 1)]);
    assert_eq!(angles(&mut rig), (0.0, -45.0));
    assert_eq!((rig.game.lv.dimension, rig.worlds.active), (overworld(), overworld()));
}

#[test]
fn ride_mounts_remote_mobs_and_rejects_mixed_dimensions() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.summon_cow(overworld(), DVec3::new(3.5, 64.0, 2.5));
    rig.ok("execute in rmc_test:cave run summon chicken 2.0 64 2.0");
    rig.ok("execute in rmc_test:cave run summon pig 6.0 64 2.0");
    let [chicken, pig] = rig.in_level(cave(), |g, _| {
        [Kind::Chicken, Kind::Pig].map(|kind| g.mobs.list.iter().find(|m| m.kind == kind).unwrap().id)
    });
    let rider = EntityId::Mob(chicken);

    let out = rig.execute("ride @e[type=chicken,limit=1] mount @e[type=cow,limit=1]");
    assert_eq!(out.error.as_ref().and_then(CommandError::key), Some("commands.ride.mount.failure.wrong_dimension"), "{out:?}");
    assert_eq!(rig.game.cmd.engine.rides(rider), None);

    assert_eq!(rig.ok("ride @e[type=chicken,limit=1] mount @e[type=pig,limit=1]").results, [(true, 1)]);
    assert_eq!(rig.game.cmd.engine.rides(rider), Some(EntityId::Mob(pig)));
    assert_eq!((rig.game.lv.dimension, rig.worlds.active), (overworld(), overworld()));
    rig.in_level(cave(), |g, _| {
        let rider = g.mobs.get(chicken).unwrap().pos;
        let vehicle = g.mobs.get(pig).unwrap().pos;
        assert_eq!(rider.with_y(vehicle.y), vehicle);
        assert!(rider.y > vehicle.y);
    });
    assert_eq!(rig.ok("ride @e[type=chicken,limit=1] dismount").results, [(true, 1)]);
    assert_eq!(rig.game.cmd.engine.rides(rider), None);
}

#[test]
fn ride_tick_keeps_parked_display_and_marker_passengers_linked() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    let cow = rig.summon_cow(cave(), DVec3::new(8.5, 64.0, 2.5));
    for line in [
        "summon block_display 2.0 64 2.0",
        "summon item_display 4.0 64 2.0",
        "summon marker 6.0 64 2.0",
        "ride @e[type=item_display,limit=1] mount @e[type=block_display,limit=1]",
        "ride @e[type=marker,limit=1] mount @e[type=cow,limit=1]",
    ] {
        assert_eq!(rig.ok(&format!("execute in rmc_test:cave run {line}")).results, [(true, 1)]);
    }
    let [block, item, marker] = rig.in_level(cave(), |g, _| {
        [ThingKind::BlockDisplay, ThingKind::ItemDisplay, ThingKind::Marker].map(|kind| {
            EntityId::Thing(g.cmd.engine.things().iter().find(|t| t.kind == kind).unwrap().id)
        })
    });
    let mounts = |rig: &Rig| [rig.game.cmd.engine.rides(item), rig.game.cmd.engine.rides(marker)];
    let expected = [Some(block), Some(EntityId::Mob(cow))];
    assert_eq!(mounts(&rig), expected);
    assert!(rig.game.cmd.engine.things().is_empty());

    assert!(rig.game.tick(&mut rig.worlds, &mut game::NoHost).ran);

    assert_eq!(mounts(&rig), expected);
    assert_eq!((rig.game.lv.dimension, rig.worlds.active), (overworld(), overworld()));
}

#[test]
fn in_keeps_rotation_and_at_takes_the_targets_rotation() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.ok("execute rotated 90 0 in rmc_test:cave positioned 8.5 64.5 8.5 run setblock ^ ^ ^2 stone");
    rig.blocks_are(IVec3::new(6, 64, 8), AIR, STONE);
    rig.ok("execute in rmc_test:cave run summon marker 8.5 64.5 8.5 {Rotation:[-90f,0f]}");
    rig.ok("execute rotated 90 0 at @e[type=marker] run setblock ^ ^ ^2 stone");
    rig.blocks_are(IVec3::new(10, 64, 8), AIR, STONE);
}

#[test]
fn loot_delivers_the_remote_pigs_table_to_the_overworld_player() {
    let packs = Datapacks::new("level-commands-pork");
    let dir = packs.0.join("level_commands/data/minecraft/loot_table/entities");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("pig.json"), r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:porkchop"}]}]}"#).unwrap();
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.game.cmd.engine = Commands::new(Some(packs.0.clone()), &rig.game.lv.hooks);
    rig.ok("execute in rmc_test:cave run summon pig 3 64 2");
    assert_eq!(rig.ok("loot give @s kill @e[type=pig,limit=1]").results, [(true, 1)]);
    assert_eq!(rig.ok("clear @s porkchop 0").results, [(true, 1)]);
    assert_eq!(rig.ok("execute in rmc_test:cave run loot give @s kill @e[type=pig,limit=1]").results, [(true, 1)]);
    assert_eq!(rig.ok("clear @s porkchop 0").results, [(true, 2)]);
}

#[test]
fn loot_reads_the_remote_target_and_predicate_keeps_the_executor() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.ok("execute in rmc_test:cave run summon pig 3 64 2");
    rig.ok("loot give @s kill @e[type=pig,limit=1]");
    let out = rig.ok(r#"execute in rmc_test:cave if predicate {type:"entity_properties",entity:"this",predicate:{entity_type:"minecraft:player",location:{dimension:"rmc_test:cave"}}}"#);
    assert_eq!(out.results, [(true, 1)]);
    assert_eq!((rig.game.lv.dimension, rig.worlds.active), (overworld(), overworld()));
}

// level-commands / 执行地点和实体所在地 / 文字组件读取异维度标记
#[test]
fn tellraw_reads_remote_marker_nbt() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    assert_eq!(
        rig.ok("execute in rmc_test:cave run summon marker 6.5 64 7.5").results,
        [(true, 1)]
    );
    rig.game.cmd.chat.clear();

    let out = rig.ok(r#"tellraw @s {nbt:"Pos[0]",entity:"@e[type=marker]"}"#);
    assert_eq!(out.results, [(true, 1)]);
    let [line] = rig.game.cmd.chat.as_slice() else {
        panic!("tellraw 应只发一行");
    };
    assert_eq!(line.render(&|key, _| key.to_owned()), "6.5d");
}

// level-commands / 命令在哪个世界执行 / 队伍消息送回发件人所在的维度
#[test]
fn teammsg_reaches_sender_from_an_empty_dimension() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.game.set_me(sim::commands::Me::new("Alice", 42));
    rig.ok("team add red");
    rig.ok("team join red @s");
    rig.game.cmd.chat.clear();

    let out = rig.ok("execute in rmc_test:cave run teammsg hello");
    assert_eq!(out.results, [(true, 1)]);
    let [line] = rig.game.cmd.chat.as_slice() else {
        panic!("发件人应收到一行队伍消息");
    };
    let rendered = line.render(&|key, args| format!("{key}({})", args.join(", ")));
    assert!(rendered.starts_with("chat.type.team.sent("), "{rendered}");
    assert!(rendered.ends_with(", Alice, hello)"), "{rendered}");
}

// level-commands / 命令在哪个世界执行 / 血条从异维度查询在线观众
#[test]
fn bossbar_get_players_reports_remote_viewer() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.game.set_me(sim::commands::Me::new("Alice", 42));
    rig.ok(r#"bossbar add rmc_test:bar "Test""#);
    assert_eq!(rig.ok("bossbar set rmc_test:bar players @s").results, [(true, 1)]);

    let out = rig.ok("execute in rmc_test:cave run bossbar get rmc_test:bar players");
    assert_eq!(out.results, [(true, 1)]);
    let [sim::hooks::command::Feedback::Success(line)] = out.feedback.as_slice() else {
        panic!("查询应返回一行成功反馈：{out:?}");
    };
    let rendered = line.render(&|key, args| format!("{key}({})", args.join(", ")));
    assert!(rendered.starts_with("commands.bossbar.get.players.some("), "{rendered}");
    assert!(rendered.ends_with(", 1, Alice)"), "{rendered}");
}

// level-commands / 命令实体存档 / 移除后的引用不串到复用编号的实体
#[test]
fn removed_marker_references_do_not_survive_save_or_restore() {
    use serde_json::json;

    let packs = Datapacks::new("level-commands-stale-marker");
    std::fs::write(
        packs.0.join("level_commands/data/rmc_test/function/place.mcfunction"),
        "kill @s\ntag @s add stale\n",
    )
    .unwrap();

    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.game.cmd.engine = Commands::new(Some(packs.0.clone()), &rig.game.lv.hooks);
    rig.ok("summon marker 2.0 64 2.0");
    let number = rig.game.cmd.engine.things()[0].id;
    let marker = EntityId::Thing(number);
    let key = format!("thing:{number}");

    rig.ok("execute as @e[type=marker] run function rmc_test:place");
    assert!(rig.game.cmd.engine.things().is_empty());
    rig.game.cmd.engine.add_tag(marker, "stale");
    assert!(has_tag(&rig.game, marker, "stale"));

    let mut saved = rig.game.cmd.engine.save(&[], &[], 0);
    assert!(saved["tags"].get(&key).is_none());

    // 模拟已经含有悬空引用的旧存档。
    let uuid = [1, 2, 3, 4];
    saved["tags"] = json!({ (key.clone()): ["stale"] });
    saved["uuids"] = json!({ (key.clone()): uuid });
    saved["extra"] = json!({ (key.clone()): "{CustomName:'stale'}" });
    saved["riding"] = json!([[key, "player"]]);

    rig.game.cmd.engine.restore(&saved, &[], &[], 0);
    assert_eq!(rig.game.cmd.engine.by_uuid(uuid), None);
    assert_eq!(rig.game.cmd.engine.rides(marker), None);
    assert!(rig.game.cmd.engine.tags(marker).is_none());
    assert!(rig.game.cmd.engine.named_as(marker).is_none());

    rig.ok("summon marker 4.0 64 2.0");
    assert_eq!(rig.game.cmd.engine.things()[0].id, number);
    assert!(!has_tag(&rig.game, marker, "stale"));
}

// level-commands / 命令实体存档 / 缺少维度期间保留骑乘关系
#[test]
fn riding_survives_a_save_with_the_dimension_unavailable() {
    let mut rig = Rig::with_columns(&[(0, 0)]);
    rig.ok("execute in rmc_test:cave run summon block_display 2.0 64 2.0");
    rig.ok("execute in rmc_test:cave run summon item_display 4.0 64 2.0");
    rig.ok("execute in rmc_test:cave run ride @e[type=item_display,limit=1] mount @e[type=block_display,limit=1]");
    let [vehicle, rider] = rig.in_level(cave(), |g, _| {
        [ThingKind::BlockDisplay, ThingKind::ItemDisplay].map(|kind| {
            EntityId::Thing(g.cmd.engine.things().iter().find(|t| t.kind == kind).unwrap().id)
        })
    });
    assert_eq!(rig.game.cmd.engine.rides(rider), Some(vehicle));
    let saved = rig.game.cmd.engine.save(&[], &[], 0);

    rig.game = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    rig.game.spawned = true;
    assert!(rig.game.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
    assert!(rig.worlds.lands.remove(&cave()).is_some());
    assert!(rig.game.other_levels().is_empty());
    rig.game.cmd.engine.restore(&saved, &[], &[], 0);
    assert!(rig.game.cmd.engine.things().is_empty());
    assert!(rig.game.tick(&mut rig.worlds, &mut game::NoHost).ran);

    let saved_again = rig.game.cmd.engine.save(&[], &[], 0);
    assert_eq!(saved_again["things"], saved["things"]);
    assert_eq!(saved_again["riding"], saved["riding"]);

    let mut reopened = Rig::with_columns(&[(0, 0)]);
    reopened.game.cmd.engine.restore(&saved_again, &[], &[], 0);
    reopened.in_level(cave(), |g, _| {
        assert_eq!(g.cmd.engine.things().len(), 2);
        assert_eq!(g.cmd.engine.rides(rider), Some(vehicle));
    });
}

// level-commands / 实体 UUID / 重复 UUID 的查询、重开和删除次序
#[test]
fn duplicate_uuid_keeps_a_deterministic_survivor() {
    let uuid = [1, 2, 3, 4];
    for (removed, remaining) in [("block_display", 1), ("item_display", 0)] {
        let mut rig = Rig::with_columns(&[(0, 0)]);
        rig.ok(r#"summon block_display 2.0 64 2.0 {UUID:[I;1,2,3,4],Passengers:[{id:"minecraft:item_display",UUID:[I;1,2,3,4]}]}"#);
        let things = rig.game.cmd.engine.things();
        assert_eq!(things.len(), 2);
        let ids = [EntityId::Thing(things[0].id), EntityId::Thing(things[1].id)];
        assert_eq!(rig.game.cmd.engine.rides(ids[1]), Some(ids[0]));
        assert_eq!(rig.game.cmd.engine.by_uuid(uuid), Some(ids[0]));

        let saved = rig.game.cmd.engine.save(&[], &[], 0);
        rig.game.cmd.engine = Commands::default();
        rig.game.cmd.engine.restore(&saved, &[], &[], 0);
        assert_eq!(rig.game.cmd.engine.by_uuid(uuid), Some(ids[0]));

        rig.ok(&format!("kill @e[type={removed},limit=1]"));
        assert_eq!(rig.game.cmd.engine.by_uuid(uuid), Some(ids[remaining]));
        let out = rig.execute("summon marker 5.0 64 2.0 {UUID:[I;1,2,3,4]}");
        assert_eq!(
            out.error.as_ref().and_then(CommandError::key),
            Some("commands.summon.failed.uuid"),
        );

        rig.ok("kill @e[limit=1,type=!player]");
        assert_eq!(rig.game.cmd.engine.by_uuid(uuid), None);
        rig.ok("summon marker 5.0 64 2.0 {UUID:[I;1,2,3,4]}");
        assert_eq!(
            rig.game.cmd.engine.by_uuid(uuid),
            Some(EntityId::Thing(rig.game.cmd.engine.things()[0].id)),
        );
    }
}
