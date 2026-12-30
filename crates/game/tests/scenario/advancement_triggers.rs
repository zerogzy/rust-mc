//! 场景测试：玩家真实的动作触发进度的条件（openspec 变更 advancements，specs/advancements/spec.md「起作用的触发器」）。
//! 只用权威 crate：动作由 `Game::act` 收，走刻用 `Game::tick`。别的触发器、命令、存档在 `crates/sim/tests/scenario/advancements.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::access::{EditWorld, Sight};
use game::menu::{ContainerInput, SlotRef};
use game::{Action, Game, NoHost, PlayerAct, Pointed};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Commands;
use sim::item::{Slot, Stack};
use sim::mob::Kind;
use sim::player::GameMode;
use sim::vitals::Cause;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use world::{AIR, BlockId, STONE};

// ---------------- 世界和数据包 ----------------

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 临时的 `datapacks` 目录，测完删。
struct Packs(PathBuf);

impl Packs {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("rmc-test-advancement-triggers-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(dir.join("test")).expect("建不了临时目录");
        std::fs::write(dir.join("test/pack.mcmeta"), r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#).expect("写不了 pack.mcmeta");
        Self(dir)
    }

    fn write(&self, path: &str, json: &str) {
        let file = self.0.join("test").join(path);
        std::fs::create_dir_all(file.parent().expect("有上一级")).expect("建不了目录");
        std::fs::write(file, json).expect("写不了文件");
    }
}

impl Drop for Packs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 一局：生存玩家站在 (0.5, 64, 0.5) 的石头地上，两手空着。
struct Play {
    g: Game,
    w: Flat,
    packs: Packs,
}

impl Play {
    /// 进度 `t:<名字>`，各一条条件：(名字, 触发器, `conditions` 的 json)。
    fn new(list: &[(&str, &str, &str)]) -> Self {
        let packs = Packs::new();
        for (id, trigger, conditions) in list {
            packs.write(&format!("data/t/advancement/{id}.json"), &format!(r#"{{"criteria":{{"x":{{"trigger":"minecraft:{trigger}","conditions":{conditions}}}}}}}"#));
        }
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        g.player.on_ground = true;
        g.player.flying = false;
        (g.inv.items, g.inv.armor, g.inv.offhand) = ([const { None }; 36], [const { None }; 4], None);
        let mut p = Self { g, w: Flat::default(), packs };
        p.load();
        for (id, ..) in list {
            assert!(!p.done(id), "还没做就完成了：{id}");
        }
        p
    }

    /// 读数据包，走一刻：引擎就知道该听什么。
    fn load(&mut self) {
        self.g.cmd.engine = Commands::new(Some(self.packs.0.clone()), &self.g.lv.hooks.clone());
        assert!(self.g.cmd.engine.failed().is_empty(), "前提：都写得对：{:?}", self.g.cmd.engine.failed());
        self.tick(1);
    }

    fn tick(&mut self, n: u32) {
        for _ in 0..n {
            self.g.tick(&mut self.w, &mut NoHost::default());
        }
    }

    fn done(&self, id: &str) -> bool {
        self.g.cmd.engine.advancement_done(&format!("t:{id}")).unwrap_or_else(|| panic!("没有进度 t:{id}"))
    }

    fn set(&mut self, p: IVec3, name: &str) {
        self.w.apply(&[(p.to_array(), id(name))]);
    }

    fn is(&self, p: IVec3, name: &str) -> bool {
        world::reg().same_block(self.w.block(p.x, p.y, p.z), id(name))
    }

    /// 手里（快捷栏第 0 格）换成这个。
    fn hold(&mut self, s: Slot) {
        self.g.inv.items[0] = s;
    }

    /// 右键点 `pos` 的顶面，再走一刻。
    fn use_on(&mut self, pos: IVec3) {
        let hit = BlockHit { pos, normal: IVec3::Y, point: pos.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
        self.g.act(Action::UseItemOn { hit }, &mut self.w);
        self.tick(1);
    }

    /// 右键点这只生物，再走一刻。
    fn touch(&mut self, mob: u32) {
        let location = self.g.mobs.get(mob).expect("前提：生物还在").pos;
        self.g.act(Action::Interact { entity: Pointed::Mob(mob), location }, &mut self.w);
        self.tick(1);
    }

    /// 点自己物品栏的一格。
    fn click(&mut self, r: SlotRef, button_num: u8) {
        let slot_num = self.g.menu.slots.iter().position(|&s| s == r).unwrap_or_else(|| panic!("容器里应有 {r:?}")) as i16;
        let container_id = self.g.menu.id;
        self.g.act(Action::ContainerClick { container_id, slot_num, button_num, input: ContainerInput::Pickup }, &mut self.w);
    }
}

fn id(name: &str) -> BlockId {
    world::id_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "没有物品 {name}");
    s
}

// ---------------- 点方块、放方块 ----------------

/// 那一格是去皮橡木原木、手里是铁斧（原版 `ItemUsedOnLocationTrigger.itemUsedOnBlock` 的写法）。
const STRIPPED: &str = r#"{"location":{"type":"minecraft:all_of","terms":[
    {"type":"minecraft:location_check","predicate":{"block":{"blocks":"minecraft:stripped_oak_log"}}},
    {"type":"minecraft:match_tool","predicate":{"items":"minecraft:iron_axe"}}]}}"#;

// advancements / 起作用的触发器 / 用物品点方块
#[test]
fn 用物品点方块() {
    let mut p = Play::new(&[("item", "item_used_on_block", STRIPPED), ("any", "any_block_use", STRIPPED), ("bare", "default_block_use", "{}"), ("every", "item_used_on_block", "{}")]);
    let (dirt, log) = (IVec3::new(1, 64, 2), IVec3::new(-1, 64, 2));
    p.set(dirt, "dirt");
    p.set(log, "oak_log");
    p.hold(st("iron_axe", 1));
    p.use_on(dirt);
    assert!(p.is(dirt, "dirt"), "前提：什么也没发生");
    assert!(!p.done("item") && !p.done("any") && !p.done("every"), "点泥土不算");
    p.use_on(log);
    assert!(p.is(log, "stripped_oak_log"), "前提：去了皮");
    assert!(p.done("item"));
    assert!(p.done("any"));
    assert!(p.done("every"));
    assert!(!p.done("bare"), "不是方块自己的反应");
}

// advancements / 起作用的触发器 / 放方块
#[test]
fn 放方块() {
    let mut p = Play::new(&[("a", "placed_block", r#"{"location":{"type":"minecraft:match_block","blocks":"minecraft:stone"}}"#)]);
    p.hold(st("dirt", 1));
    p.use_on(IVec3::new(-1, 63, 2));
    assert!(p.is(IVec3::new(-1, 64, 2), "dirt"), "前提：泥土放下了");
    assert!(!p.done("a"), "泥土不算");
    p.hold(st("stone", 1));
    p.use_on(IVec3::new(1, 63, 2));
    assert!(p.is(IVec3::new(1, 64, 2), "stone"), "前提：石头放下了");
    assert!(p.done("a"));
}

// advancements / 起作用的触发器（方块自己的反应：空手拉拉杆）
#[test]
fn 空手拉拉杆() {
    // 判断的是拉过以后的样子
    let on = r#"{"location":{"type":"minecraft:match_block","blocks":"minecraft:lever","state":{"powered":"true"}}}"#;
    let mut p = Play::new(&[("bare", "default_block_use", on), ("any", "any_block_use", on), ("item", "item_used_on_block", "{}")]);
    let at = IVec3::new(0, 64, 2);
    let r = world::reg();
    p.w.apply(&[(at.to_array(), r.with(r.with(id("lever"), "face", "floor"), "powered", "false"))]);
    p.use_on(IVec3::new(2, 63, 2));
    assert!(!p.done("bare") && !p.done("any"), "点石头没有反应");
    p.use_on(at);
    assert_eq!(r.get(p.w.block(0, 64, 2), "powered"), Some("true"), "前提：拉下来了");
    assert!(p.done("bare"));
    assert!(p.done("any"));
    assert!(!p.done("item"), "没用物品");
}

// ---------------- 拿走酿好的药水 ----------------

/// 子进程的标记。
const CHILD: &str = "RMC_TEST_BREWED_POTION_CHILD";

/// 药水和酿造台是 `vanilla_extra` 的，注册表一个进程只装一次，所以在装了它的子进程里跑 `body`；`test` 是调它的测试函数的名字。
fn with_brewing(test: &str, body: fn()) {
    if std::env::var_os(CHILD).is_some() {
        modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
        return body();
    }
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([format!("advancement_triggers::{test}").as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("跑不起子进程");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    print!("{stdout}");
    eprint!("{stderr}");
    assert!(stdout.contains("1 passed") || stdout.contains("1 failed"), "子进程里没有跑到测试 {test}");
    assert!(out.status.success(), "测试 {test} 在子进程里失败了（输出见上）");
}

// advancements / 起作用的触发器（vanilla-extra-brewing 加的 `brewed_potion`：`BrewedPotionTrigger`、`PotionsPredicate`）
#[test]
fn brewed_potion_checks_which_potion() {
    with_brewing("brewed_potion_checks_which_potion", || {
        use sim::hooks::{Env, build};
        use sim::uses::Menu;
        let list = [
            ("any", "brewed_potion", "{}"),
            ("open", "brewed_potion", r#"{"potion":{}}"#),
            ("one", "brewed_potion", r#"{"potion":{"potions":"minecraft:strength"}}"#),
            ("some", "brewed_potion", r#"{"potion":{"potions":["minecraft:strength","minecraft:swiftness"]}}"#),
        ];
        let rules = modtest::RulesDir::new();
        // 从酿造台里拿走一瓶 `potion`，完成了哪几个
        let take = |potion: &str| -> Vec<&str> {
            let mut p = Play::new(&list);
            // 数据包自己的药水标签
            p.packs.write("data/t/tags/potion/quick.json", r#"{"values":["minecraft:swiftness","minecraft:long_swiftness"]}"#);
            p.packs.write("data/t/advancement/tag.json", r##"{"criteria":{"x":{"trigger":"minecraft:brewed_potion","conditions":{"potion":{"potions":"#t:quick"}}}}}"##);
            p.load();
            p.g.lv.set_hooks(std::sync::Arc::new(build(&[&vanilla_extra::MOD], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("应通过启动检查：{e}"))));
            let bottle = sim::alchemy::Potion::parse(&format!("minecraft:{potion}")).unwrap_or_else(|| panic!("没有药水 {potion}")).stack(world::reg().item("potion").expect("有药水瓶"), 1);
            let (at, stand) = (IVec3::new(0, 64, 2), id("brewing_stand"));
            game::access::edit(&mut p.w, &mut p.g.lv, |e| {
                e.set(at, stand);
                e.entity(at).items[0] = Some(bottle.clone());
            });
            let key = sim::menu::MenuTypes::of(&p.g.lv.hooks).by_name("minecraft:brewing_stand").expect("酿造台有菜单");
            p.g.open_menu(Menu::Mod(at, key), stand, &mut p.w);
            p.click(SlotRef::Box(0), 0);
            assert_eq!(p.g.inv.carried, Some(bottle), "前提：拿到手上了");
            p.tick(1);
            list.iter().map(|l| l.0).chain(["tag"]).filter(|id| p.done(id)).collect()
        };
        assert_eq!(take("strength"), ["any", "open", "one", "some"]);
        assert_eq!(take("swiftness"), ["any", "open", "some", "tag"]);
        assert_eq!(take("long_strength"), ["any", "open"], "加长的是另一种药水");
    });
}

// advancements / 读进度文件（`PotionsPredicate.CODEC`：只收 `{potions: …}`，药水要认得）
#[test]
fn brewed_potion_rejects_malformed_conditions() {
    with_brewing("brewed_potion_rejects_malformed_conditions", || {
        let mut p = Play::new(&[]);
        for (id, potion) in [
            ("good", r#"{"potions":"minecraft:strength"}"#),
            ("bare", r#""minecraft:strength""#),
            ("unknown", r#"{"potions":"minecraft:nosuch"}"#),
            ("unknown_in_list", r#"{"potions":["minecraft:strength","minecraft:nosuch"]}"#),
        ] {
            p.packs.write(&format!("data/t/advancement/{id}.json"), &format!(r#"{{"criteria":{{"x":{{"trigger":"minecraft:brewed_potion","conditions":{{"potion":{potion}}}}}}}}}"#));
        }
        p.g.cmd.engine = Commands::new(Some(p.packs.0.clone()), &p.g.lv.hooks.clone());
        let engine = &p.g.cmd.engine;
        assert_eq!(engine.advancement_done("t:good"), Some(false), "写得对的读进来了：{:?}", engine.failed());
        assert_eq!(engine.failed().len(), 3, "{:?}", engine.failed());
        for id in ["bare", "unknown", "unknown_in_list"] {
            assert_eq!(engine.advancement_done(&format!("t:{id}")), None, "{id} 不该读进来");
        }
        for (id, why) in engine.failed().iter().filter(|f| f.0.contains("unknown")) {
            assert!(why.contains("minecraft:nosuch"), "{id} 的原因应说是哪个药水：{why}");
        }
    });
}

// ---------------- 吃 ----------------

// vanilla-extra-shields：举着的时候每刻也触发 using_item（`LivingEntity.updatingUsingItem`）
#[test]
fn 举着也算在用() {
    let mut p = Play::new(&[("using", "using_item", r#"{"item":{"items":"minecraft:stick"}}"#)]);
    let mut stick = st("stick", 1).expect("有木棍");
    sim::components::apply(&mut stick, &[("minecraft:blocks_attacks".to_string(), Some(sim::commands::nbt::Tag::compound()))].into());
    p.hold(Some(stick));
    p.tick(2);
    assert!(!p.done("using"), "还没举");
    p.g.act(Action::UseItem, &mut p.w);
    p.tick(2);
    assert_eq!(p.g.player.holding, 1, "前提：举着");
    assert!(p.done("using"));
}

// advancements / 起作用的触发器 / 吃东西
#[test]
fn 吃东西() {
    let apple = r#"{"item":{"items":"minecraft:apple"}}"#;
    let mut p = Play::new(&[("eat", "consume_item", apple), ("using", "using_item", apple), ("bread", "consume_item", r#"{"item":{"items":"minecraft:bread"}}"#)]);
    p.hold(st("apple", 2));
    p.g.player.vitals.food = 10;

    // 吃到一半停下
    p.g.act(Action::UseItem, &mut p.w);
    assert!(p.g.hands_on.eating.is_some(), "前提：开始吃了");
    p.tick(15);
    p.g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut p.w);
    p.tick(40);
    assert!(p.g.hands_on.eating.is_none(), "前提：停下了");
    assert_eq!(p.g.inv.items[0], st("apple", 2), "前提：没吃掉");
    assert!(!p.done("eat"), "吃到一半不算");
    assert!(p.done("using"), "用着的时候每刻触发 using_item");

    // 吃完
    p.g.act(Action::UseItem, &mut p.w);
    p.tick(31);
    assert!(!p.done("eat"), "第 31 刻还没吃完");
    p.tick(1);
    assert_eq!(p.g.inv.items[0], st("apple", 1), "前提：吃掉了一个");
    assert!(p.done("eat"));
    assert!(!p.done("bread"));
}

// ---------------- 桶 ----------------

// advancements / 起作用的触发器（装桶）
#[test]
fn 装桶() {
    let mut p = Play::new(&[("a", "filled_bucket", r#"{"item":{"items":"minecraft:water_bucket"}}"#)]);
    let pool = IVec3::new(0, 63, 2);
    // 看着那一格：眼睛高 1.62，水面在下面 1.7 左右，前面 2 格
    (p.g.player.y_rot, p.g.player.x_rot) = (0.0, 41.0);
    let scoop =|p: &mut Play, what: &str| {
        p.set(pool, what);
        p.hold(st("bucket", 1));
        // 准星不停在水上，点到的是池底
        p.use_on(pool - IVec3::Y);
    };
    scoop(&mut p, "lava");
    assert_eq!(p.g.inv.items[0], st("lava_bucket", 1), "前提：舀起了岩浆");
    assert!(!p.done("a"), "岩浆桶不算");
    scoop(&mut p, "water");
    assert_eq!(p.g.inv.items[0], st("water_bucket", 1), "前提：舀起了水");
    assert!(p.done("a"));
}

// advancements / 起作用的触发器（倒桶算放方块：`BucketItem.use`）
#[test]
fn 倒桶() {
    let mut p = Play::new(&[
        ("a", "placed_block", r#"{"location":{"type":"minecraft:all_of","terms":[{"type":"minecraft:match_block","blocks":"minecraft:water"},{"type":"minecraft:match_tool","predicate":{"items":"minecraft:water_bucket"}}]}}"#),
        ("fill", "filled_bucket", "{}"),
    ]);
    p.hold(st("stone", 1));
    p.use_on(IVec3::new(-2, 63, 2));
    assert!(p.is(IVec3::new(-2, 64, 2), "stone"), "前提：石头放下了");
    assert!(!p.done("a"), "放石头不算");
    p.hold(st("water_bucket", 1));
    p.use_on(IVec3::new(0, 63, 3));
    assert!(p.is(IVec3::new(0, 64, 3), "water"), "前提：水倒出来了");
    assert_eq!(p.g.inv.items[0], st("bucket", 1), "前提：剩空桶");
    assert!(p.done("a"));
    assert!(!p.done("fill"), "倒出去不算装桶");
}

// ---------------- 合成 ----------------

// advancements / 起作用的触发器（合成）
#[test]
fn 合成一次() {
    let mut p = Play::new(&[
        ("a", "recipe_crafted", r#"{"recipes":"minecraft:oak_planks","ingredients":[{"items":"minecraft:oak_log"}]}"#),
        ("birch", "recipe_crafted", r#"{"recipes":"minecraft:oak_planks","ingredients":[{"items":"minecraft:birch_log"}]}"#),
        ("learn", "recipe_unlocked", r#"{"recipes":"minecraft:oak_planks"}"#),
    ]);
    p.g.open_own();
    let knows = |p: &Play, id: &str| p.g.cmd.engine.knows_recipe(id);
    assert!(!knows(&p, "minecraft:stick") && !knows(&p, "minecraft:oak_planks"));

    // 竖着两块木板：木棍
    p.g.inv.carried = st("oak_planks", 2);
    p.click(SlotRef::Craft(0), 1);
    p.click(SlotRef::Craft(2), 1);
    p.click(SlotRef::Result, 0);
    assert_eq!(p.g.inv.carried, st("stick", 4), "前提：合成了木棍");
    p.tick(1);
    assert!(knows(&p, "minecraft:stick"), "合成过就学会了");
    assert!(!knows(&p, "minecraft:oak_planks"));
    assert!(!p.done("a") && !p.done("learn"), "别的配方不算");

    p.g.inv.carried = st("oak_log", 1);
    p.click(SlotRef::Craft(0), 0);
    p.tick(1);
    assert!(!p.done("a"), "放进去还没拿");
    p.click(SlotRef::Result, 0);
    assert_eq!(p.g.inv.carried, st("oak_planks", 4), "前提：合成了木板");
    p.tick(1);
    assert!(p.done("a"));
    assert!(!p.done("birch"), "用掉的不是白桦原木");
    assert!(knows(&p, "minecraft:oak_planks"));
    assert!(p.done("learn"), "学会配方也触发");
}

// ---------------- 生物 ----------------

// advancements / 起作用的触发器（摸生物：喂、剪毛）
#[test]
fn 摸生物() {
    let mut p = Play::new(&[
        ("shear", "player_interacted_with_entity", r#"{"item":{"items":"minecraft:shears"},"entity":{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:type_specific/sheep":{"sheared":true}}}}"#),
        ("feed", "player_interacted_with_entity", r#"{"item":{"items":"minecraft:wheat"},"entity":{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:entity_type":"minecraft:cow"}}}"#),
    ]);
    let cow = p.g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 2.5), false, false);
    let sheep = p.g.mobs.spawn(Kind::Sheep, DVec3::new(2.5, 64.0, 0.5), false, false);
    p.hold(st("stick", 1));
    p.touch(cow);
    assert!(!p.done("feed") && !p.done("shear"), "拿木棍点牛没有反应");
    p.hold(st("wheat", 2));
    p.touch(cow);
    assert_eq!(p.g.inv.items[0], st("wheat", 1), "前提：喂了一个");
    assert!(p.done("feed"));
    assert!(!p.done("shear"));
    p.hold(st("shears", 1));
    p.touch(sheep);
    assert_eq!(p.g.inv.items[0].clone().map(|s| s.damage), Some(1), "前提：剪了毛");
    assert!(p.done("shear"));
}

// advancements / 起作用的触发器（被生物打伤）
#[test]
fn 被生物打伤() {
    let packs = [
        // 26.3 的 `TagPredicate.id` 是 holderSet，标签要带 `#`
        ("tag", "entity_hurt_player", r##"{"damage":{"type":{"tags":[{"id":"#t:bites","expected":true}]}}}"##),
        ("wolf", "entity_hurt_player", r#"{"damage":{"source_entity":{"minecraft:entity_type":"minecraft:wolf"}}}"#),
        ("cow", "entity_hurt_player", r#"{"damage":{"source_entity":{"minecraft:entity_type":"minecraft:cow"}}}"#),
        ("any", "entity_hurt_player", "{}"),
    ];
    // 标签要先在，进度才读得进来
    let mut p = Play::new(&[]);
    p.packs.write("data/t/tags/damage_type/bites.json", r#"{"values":["minecraft:mob_attack"]}"#);
    for (id, trigger, conditions) in packs {
        p.packs.write(&format!("data/t/advancement/{id}.json"), &format!(r#"{{"criteria":{{"x":{{"trigger":"minecraft:{trigger}","conditions":{conditions}}}}}}}"#));
    }
    p.load();
    assert!(packs.iter().all(|(id, ..)| !p.done(id)));

    // 摔的：没有谁打，也不是咬
    assert!(p.g.player.hurt_in(&Sight(&p.w), Cause::Fall, 1.0), "前提：受伤了");
    p.tick(2);
    assert!(p.done("any"));
    assert!(!p.done("tag") && !p.done("wolf"), "摔伤不算");

    // 打狼一下，它会还手
    let wolf = p.g.mobs.spawn(Kind::Wolf, DVec3::new(0.5, 64.0, 2.5), false, false);
    p.tick(20);
    let health = p.g.player.vitals.health;
    p.g.act(Action::Attack { entity: Pointed::Mob(wolf) }, &mut p.w);
    assert!(p.g.mobs.get(wolf).is_some_and(|m| m.alive()), "前提：狼还活着");
    let mut n = 0;
    while p.g.player.vitals.health >= health {
        assert!(!p.done("tag") && !p.done("wolf"), "还没咬到");
        p.tick(1);
        n += 1;
        assert!(n < 200, "200 刻还没还手");
    }
    p.tick(1);
    assert!(p.done("tag"));
    assert!(p.done("wolf"));
    assert!(!p.done("cow"));
}
