//! 场景测试 entity-types（刷怪蛋、物品页、存档），由测试子代理写。
//!
//! 规格：`openspec/specs/entity-types/spec.md` 的需求「刷怪蛋和物品页」「存档里的名字」；
//! 设计：`openspec/changes/archive/2026-12-24-mod-entities/design.md` D3、D6、D7、D14。
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 测试模组 `rmc_test_e`（[`TEST_E`]）注册类型 `critter`（属性 `AttributeSupplier::animal()`）和刷怪蛋 `critter_egg`，
//!   把蛋加到 `minecraft:spawn_eggs`。要全局注册表（类型表、物品注册表）的测试用 `testkit::with_mods` 在子进程里装它，
//!   子进程里的事件总线就是 `crate::hooks::shared()`，`Level`、`Mobs` 都装上它；
//! - 右键走真实的 `Interact`：按下右键、走一刻（和 `scenario_mod_events.rs` 的写法一样），玩家站在 (0.5,64,0.5) 的石头上朝 +Z；
//! - "刷怪蛋物品页"是注册表里装着 `cow_spawn_egg` 的那一页，"原来页里的物品"取 `Builder::vanilla()` 的注册表里同一页；
//! - "不会自然消失"看生物身上的 `flag::KEEP`（"走远也留着"）；
//! - 存档：`WorldData::capture` 后用 `save::testkit::write` 写进 `rmc-test-*` 临时目录（和游戏保存同一条路），
//!   看 `world.json` 里的 `mobs[].kind`，再用 `save::open` 读档、`restore_mobs` 放回一份新的 `Mobs`；临时目录测完删掉（断言失败也删）；
//! - 期望值一律来自规格。

use crate::interact::{EditWorld};
use crate::testkit::Interact;
use crate::inventory::{Inventory, Stack};
use crate::save::{self, LevelData, PlayerData, WorldData};
use crate::testkit::{Flat, nobody, with_mods};
use glam::{DVec3, IVec3};
use sim::hooks::{Env, MobSpawn, ModDef, Prio, Registrar, Why, build_all};
use sim::level::Level;
use sim::mob::types::{AttributeSupplier, EntityClass, EntityTypeBuilder, MobCategory};
use sim::mob::{Kind, Mob, Mobs};
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use world::BlockId;
use world::blocks::{Builder, ItemProps, reg};

// ---------------- 测试模组 ----------------

const CRITTER: &str = "rmc_test_e:critter";
const EGG: &str = "rmc_test_e:critter_egg";

/// 注册 `critter` 和它的刷怪蛋；蛋加到物品页 `tab`。
fn register_critter(r: &mut Registrar, tab: &str) {
    let critter = r.entity_type("critter", EntityTypeBuilder::of(EntityClass::animal().should_drop_loot(false), MobCategory::Creature));
    r.entity_attributes(critter, AttributeSupplier::animal());
    let egg = r.spawn_egg_item("critter_egg", ItemProps::of(), critter);
    r.creative_tab_accept(tab, egg);
}

fn init_e(r: &mut Registrar) {
    register_critter(r, "minecraft:spawn_eggs");
}

/// 测试模组 `rmc_test_e`：类型 `critter`、刷怪蛋 `critter_egg`（在刷怪蛋物品页末尾）。
static TEST_E: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_e };

fn init_e_combat(r: &mut Registrar) {
    register_critter(r, "minecraft:combat");
}

/// 同一个模组，只是把蛋加到 `minecraft:combat`（「别的页名」用，不装）。
static TEST_E_COMBAT: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_e_combat };

/// 生物生成事件收到的 (种类全名, 原因)。
static SPAWNS: Mutex<Vec<(String, Why)>> = Mutex::new(Vec::new());

fn init_cancel(r: &mut Registrar) {
    r.on::<MobSpawn>(Prio::Normal, |ev, _| {
        SPAWNS.lock().unwrap_or_else(|e| e.into_inner()).push((ev.kind.spec().name.to_string(), ev.why));
        if Kind::named(CRITTER) == Some(ev.kind) {
            ev.cancel = true;
        }
    });
}

/// 订阅生物生成事件：记下种类和原因，遇到 `critter` 就取消。
static TEST_E_CANCEL: ModDef = ModDef { id: "rmc_test_e_cancel", deps: &[], init: init_cancel };

// ---------------- 辅助 ----------------

fn critter() -> Kind {
    Kind::named(CRITTER).unwrap_or_else(|| panic!("类型表里应有 {CRITTER}"))
}

fn egg_id() -> BlockId {
    reg().item(EGG).unwrap_or_else(|| panic!("物品注册表里应有 {EGG}"))
}

fn eggs(n: u8) -> Stack {
    Stack::new(egg_id(), n)
}

fn block(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 某种生物（活着的）。
fn of_kind(mobs: &Mobs, k: Kind) -> Vec<&Mob> {
    mobs.list.iter().filter(|m| m.kind == k && m.alive()).collect()
}

/// 一个玩家、物品栏、测试世界（y < 64 是石头）、Level、Mobs 和交互状态；Level、Mobs 装上子进程里的事件总线。
struct Rig {
    p: Player,
    inv: Inventory,
    w: Flat,
    lv: Level,
    mobs: Mobs,
    it: Interact,
}

impl Rig {
    /// 玩家站在 (0.5,64,0.5) 的石头上，朝 +Z（y_rot = 0）。
    fn new(mode: GameMode) -> Self {
        let h = crate::hooks::shared();
        let mut lv = Level::new(1);
        lv.set_hooks(h.clone());
        let mut mobs = Mobs::new(1);
        mobs.set_hooks(h);
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), mode);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, 0.0, true);
        Self { p, inv: Inventory::default(), w: Flat::default(), lv, mobs, it: Interact::default() }
    }

    /// 俯仰对准 `target`（偏航不变，目标都在 x = 0.5 上）。
    fn aim(&mut self, target: DVec3) {
        let d = target - (self.p.pos + DVec3::Y * self.p.eye_height_target() as f64);
        self.p.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
    }

    /// 按下一次右键，走一刻交互。
    fn right_click(&mut self) {
        self.it.press_use();
        self.it.tick(&mut self.p, false, &mut self.inv, &mut self.w, &mut self.lv, &mut nobody(&mut self.mobs));
        self.it.ready_use();
    }

    /// 物品栏里刷怪蛋 `critter_egg` 的总数。
    fn eggs_held(&self) -> u32 {
        let id = egg_id();
        self.inv.items.iter().flatten().filter(|s| s.id == id).map(|s| s.count as u32).sum()
    }

    /// (0,63,1) 换成草方块，对准它顶面的中心。
    fn aim_grass(&mut self) {
        self.w.apply(&[([0, 63, 1], block("grass_block"))]);
        self.aim(DVec3::new(0.5, 64.0, 1.5));
    }

    /// 在 (0.5,64,2.5) 放一只成体 `kind`，对准它身体的中间；返回编号。
    fn mob_ahead(&mut self, kind: Kind) -> u32 {
        let id = self.mobs.spawn(kind, DVec3::new(0.5, 64.0, 2.5), false, false);
        let m = self.mobs.list.iter().find(|m| m.id == id).expect("刚放的生物应在列表里");
        assert!(!m.baby(), "前提：放的是成体");
        let h = m.height();
        self.aim(DVec3::new(0.5, 64.0 + h / 2.0, 2.5));
        id
    }
}

/// 临时存档根目录 `rmc-test-<tag>-*` 和其中的世界；丢掉时（断言失败也算）整个删掉。
struct TempWorld {
    root: PathBuf,
}

/// 世界目录名。
const NAME: &str = "rmc-test-world";

impl TempWorld {
    fn new(tag: &str) -> Self {
        Self { root: save::testkit::temp_root(tag) }
    }

    fn json(&self) -> PathBuf {
        self.root.join(NAME).join("world.json")
    }

    /// 把世界（带着 `mobs` 里的生物）写进存档，等写完。
    fn write(&self, mobs: &Mobs) {
        let p = Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Survival);
        let w = WorldData::capture("rmc-test", 7, None, 0.0, PlayerData::capture(&p, &Inventory::default()), &crate::game::Drops::new(), LevelData::default(), mobs, &Default::default());
        save::testkit::write(&self.root, NAME, &HashMap::new(), w).unwrap_or_else(|e| panic!("写存档失败：{e}"));
    }

    /// `world.json` 原样读成 JSON。
    fn read_json(&self) -> serde_json::Value {
        let b = std::fs::read(self.json()).unwrap_or_else(|e| panic!("读不了 world.json：{e}"));
        serde_json::from_slice(&b).unwrap_or_else(|e| panic!("world.json 不是 JSON：{e}"))
    }

    /// 存档里每只生物的种类名。
    fn kinds(&self) -> Vec<String> {
        let v = self.read_json();
        let list = v["mobs"].as_array().unwrap_or_else(|| panic!("world.json 里应有 mobs 列表：{v}"));
        list.iter().map(|m| m["kind"].as_str().unwrap_or_else(|| panic!("生物的 kind 应是字符串：{m}")).to_string()).collect()
    }

    /// 读档（`save::open`），把生物放回一份新的 `Mobs`。
    fn load_mobs(&self) -> Mobs {
        let mut l = save::open(&self.root, NAME).unwrap_or_else(|e| panic!("读存档失败：{e}"));
        let mut mobs = Mobs::new(1);
        l.world.as_ref().expect("存档里应有 world.json").restore_mobs(&mut mobs);
        l.save.finish();
        drop(l);
        mobs
    }
}

impl Drop for TempWorld {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

// ---------------- 刷怪蛋和物品页 ----------------

// entity-types / 刷怪蛋和物品页 / 用蛋放一只
#[test]
fn 用蛋放一只() {
    with_mods(concat!(module_path!(), "::用蛋放一只"), &[&TEST_E], || {
        let mut g = Rig::new(GameMode::Creative);
        g.aim_grass();
        g.inv.items[0] = Some(eggs(1));
        assert!(g.mobs.list.is_empty(), "前提：世界里还没有生物");
        g.right_click();
        let found = of_kind(&g.mobs, critter());
        assert_eq!(found.len(), 1, "应多了一只 {CRITTER}，现在的生物：{:?}", g.mobs.list.iter().map(|m| m.kind.spec().name).collect::<Vec<_>>());
        assert_eq!(g.mobs.list.len(), 1, "只应多出这一只");
        let m = found[0];
        assert_eq!(m.pos.floor().as_ivec3(), IVec3::new(0, 64, 1), "应在草方块 (0,63,1) 上方那一格：{}", m.pos);
        assert!(!m.baby(), "放出来的应是成体");
        assert!(m.has(sim::mob::flag::KEEP), "放出来的不会自然消失");
    });
}

// entity-types / 刷怪蛋和物品页 / 生成事件带着类型，能取消
#[test]
fn 生成事件带着类型能取消() {
    with_mods(concat!(module_path!(), "::生成事件带着类型能取消"), &[&TEST_E, &TEST_E_CANCEL], || {
        SPAWNS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let mut g = Rig::new(GameMode::Survival);
        g.aim_grass();
        g.inv.items[0] = Some(eggs(2));
        g.right_click();
        let got = SPAWNS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        assert_eq!(got.len(), 1, "处理器应收到 1 次：{got:?}");
        assert_eq!(got[0], (CRITTER.to_string(), Why::Egg), "种类应是 critter、原因应是刷怪蛋");
        assert!(g.mobs.list.is_empty(), "被取消了，不应生成：{:?}", g.mobs.list.iter().map(|m| m.kind.spec().name).collect::<Vec<_>>());
        assert_eq!(g.eggs_held(), 2, "手里应还是 2 个");
    });
}

// entity-types / 刷怪蛋和物品页 / 蛋点在同类身上
#[test]
fn 蛋点在同类身上() {
    with_mods(concat!(module_path!(), "::蛋点在同类身上"), &[&TEST_E], || {
        let mut g = Rig::new(GameMode::Survival);
        let parent = g.mob_ahead(critter());
        g.inv.items[0] = Some(eggs(2));
        g.right_click();
        let found = of_kind(&g.mobs, critter());
        let babies: Vec<&&Mob> = found.iter().filter(|m| m.baby()).collect();
        assert_eq!(found.len(), 2, "应多了一只 critter（原来 1 只）");
        assert_eq!(babies.len(), 1, "多出来的应是幼体");
        assert_ne!(babies[0].id, parent, "幼体是新的一只");
        assert_eq!(g.eggs_held(), 1, "手里应剩 1 个");
    });
}

// entity-types / 刷怪蛋和物品页 / 蛋点在别的种类身上
#[test]
fn 蛋点在别的种类身上() {
    with_mods(concat!(module_path!(), "::蛋点在别的种类身上"), &[&TEST_E], || {
        let mut g = Rig::new(GameMode::Survival);
        g.mob_ahead(Kind::Cow);
        g.inv.items[0] = Some(eggs(2));
        g.right_click();
        let babies = g.mobs.list.iter().filter(|m| m.alive() && m.baby()).count();
        assert_eq!(babies, 0, "不应多出幼体：{:?}", g.mobs.list.iter().map(|m| (m.kind.spec().name, m.baby())).collect::<Vec<_>>());
        assert_eq!(g.eggs_held(), 2, "手里的蛋不应少");
    });
}

/// 刷怪蛋物品页（装着 `cow_spawn_egg` 的那一页）在注册表 `r` 里的下标。
fn spawn_egg_tab(r: &world::blocks::Registry) -> usize {
    r.tabs.iter().position(|t| t.iter().any(|&k| r.items[k as usize].name == "cow_spawn_egg")).expect("应有一页装着 cow_spawn_egg")
}

/// 注册表 `r` 第 `tab` 页里物品的全名，按页里的顺序。
fn tab_names(r: &world::blocks::Registry, tab: usize) -> Vec<String> {
    r.tabs[tab].iter().map(|&k| r.items[k as usize].ident.to_string()).collect()
}

// entity-types / 刷怪蛋和物品页 / 在刷怪蛋物品页里
#[test]
fn 在刷怪蛋物品页里() {
    with_mods(concat!(module_path!(), "::在刷怪蛋物品页里"), &[&TEST_E], || {
        let vanilla = Builder::vanilla();
        let v = vanilla.registry();
        let original = tab_names(v, spawn_egg_tab(v));
        assert!(original.iter().any(|n| n == "minecraft:cow_spawn_egg"), "前提：原来的刷怪蛋页里有牛刷怪蛋：{original:?}");
        assert!(!original.iter().any(|n| n == EGG), "前提：原来的页里没有 {EGG}");
        let r = reg();
        let now = tab_names(r, spawn_egg_tab(r));
        assert_eq!(now.last().map(String::as_str), Some(EGG), "刷怪蛋物品页的最后一个应是 {EGG}");
        assert_eq!(&now[..now.len() - 1], &original[..], "原来页里的物品和顺序应不变");
    });
}

// entity-types / 刷怪蛋和物品页 / 别的页名
#[test]
fn 别的页名() {
    match build_all(&[&TEST_E_COMBAT], &Env::default()) {
        Ok(_) => panic!("把刷怪蛋加到 minecraft:combat 时启动应失败"),
        Err(e) => assert!(e.contains("minecraft:combat"), "报错里应有 minecraft:combat：{e}"),
    }
}

// ---------------- 存档里的名字 ----------------

// entity-types / 存档里的名字 / 存全名、读得回
#[test]
fn 存全名读得回() {
    with_mods(concat!(module_path!(), "::存全名读得回"), &[&TEST_E], || {
        let mut mobs = Mobs::new(1);
        let id = mobs.spawn(critter(), DVec3::new(3.25, 64.0, -2.75), true, false);
        let m = mobs.list.iter_mut().find(|m| m.id == id).expect("刚放的应在列表里");
        m.health = 5.0;
        assert!(m.baby(), "前提：放的是幼体");
        let pos = m.pos;
        let t = TempWorld::new("entity-types-save");
        t.write(&mobs);
        assert_eq!(t.kinds(), vec![CRITTER.to_string()], "存档里它的种类应是 {CRITTER}");
        let back = t.load_mobs();
        let found = of_kind(&back, critter());
        assert_eq!(found.len(), 1, "读回来的世界里应有一只 {CRITTER}：{:?}", back.list.iter().map(|m| m.kind.spec().name).collect::<Vec<_>>());
        assert_eq!(back.list.len(), 1, "读回来的只有这一只");
        let m = found[0];
        assert!(m.baby(), "读回来的应是幼体");
        assert_eq!(m.health, 5.0, "读回来的血量应是 5");
        assert_eq!(m.pos, pos, "位置应和存的时候一样");
    });
}

// entity-types / 存档里的名字 / 原有的照旧写短名
#[test]
fn 原有的照旧写短名() {
    with_mods(concat!(module_path!(), "::原有的照旧写短名"), &[&TEST_E], || {
        let mut mobs = Mobs::new(1);
        mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 0.5), false, false);
        let t = TempWorld::new("entity-types-cow");
        t.write(&mobs);
        assert_eq!(t.kinds(), vec!["cow".to_string()], "存档里牛的种类应是 cow");
    });
}

// entity-types / 存档里的名字 / 模组卸掉以后
#[test]
fn 模组卸掉以后() {
    with_mods(concat!(module_path!(), "::模组卸掉以后"), &[&TEST_E], || {
        // 先存 3 头牛，再把其中 2 只的种类改成没有对应类型的 gone_mod:thing
        let mut mobs = Mobs::new(1);
        for x in 0..3 {
            mobs.spawn(Kind::Cow, DVec3::new(0.5 + x as f64 * 2.0, 64.0, 0.5), false, false);
        }
        let t = TempWorld::new("entity-types-gone");
        t.write(&mobs);
        let mut v = t.read_json();
        let list = v["mobs"].as_array_mut().expect("world.json 里应有 mobs 列表");
        assert_eq!(list.len(), 3, "前提：存了 3 只");
        for m in &mut list[1..] {
            m["kind"] = "gone_mod:thing".into();
        }
        std::fs::write(t.json(), serde_json::to_vec_pretty(&v).unwrap()).unwrap_or_else(|e| panic!("改不了 world.json：{e}"));
        assert_eq!(t.kinds(), vec!["cow".to_string(), "gone_mod:thing".to_string(), "gone_mod:thing".to_string()], "前提：存档里是 1 头牛和 2 只 gone_mod:thing");

        let log = world::log::Capture::start();
        let back = t.load_mobs();
        assert_eq!(back.list.len(), 1, "读回来的世界里应只有那头牛：{:?}", back.list.iter().map(|m| m.kind.spec().name).collect::<Vec<_>>());
        assert_eq!(back.list[0].kind, Kind::Cow, "留下的应是牛");
        // 一条警告里同时有名字和只数（只数是单独的数字 2，不是别的数字里的 2）
        let lines = log.lines();
        let warned = lines.iter().any(|l| l.contains("gone_mod:thing") && l.replace("gone_mod:thing", " ").split(|c: char| !c.is_ascii_digit()).any(|n| n == "2"));
        assert!(warned, "日志里应有一条警告，里面有 gone_mod:thing 和 2：{lines:?}");
    });
}
