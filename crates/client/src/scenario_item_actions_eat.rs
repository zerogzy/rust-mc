//! mod-item-actions 能力在 client 层的场景测试（openspec 变更 mod-item-actions，specs/mod-item-actions/spec.md）：
//! 「吃完的完整语义」全部、「物品的提示文字」全部、「模组方块的旋转和镜像」的"轻松建造镜像时用行为"。由子代理写。
//!
//! 约定：
//! - 测试物品和方块在 `crates/modtest/src/testaction.rs`；每个测试都用 `with_test_mods` 在子进程里先装测试模组；
//! - 吃东西走真实的按键和计时：按住使用键，每刻调 `Interact::tick`；
//! - 测试模组没有语言文件，提示文字的测试在临时目录 `rmc-test-item-actions-*` 里现场拼一个只有 `en_us.json` 的
//!   `rmc_test_a` jar，在子进程里 `modjar::install`，译文和翻译键不同，才看得出真的翻译了；
//! - 期望值一律来自规格。

use crate::effortless::pattern::Axis;
use crate::effortless::{Snapshot, Transform};
use crate::gui::Gui;
use crate::gui::screen::stack_lines;
use crate::testkit::Interact;
use crate::inventory::{Inventory, Slot, Stack};
use crate::testkit::{Flat, nobody, with_test_mods};
use glam::{DVec3, IVec3};
use modtest::testaction::{action_calls, clear_action_calls};
use sim::level::Level;
use sim::mob::Mobs;
use sim::player::{GameMode, Player};
use std::io::Write;
use std::path::PathBuf;
use world::BlockId;
use world::blocks::reg;

// ---------------- 吃东西的测试台 ----------------

fn stack(full: &str, n: u8) -> Stack {
    Stack::named(full, n).unwrap_or_else(|| panic!("没有物品 {full}"))
}

/// 一个玩家、物品栏、测试世界（y < 64 是石头）、Level 和交互状态。
struct Rig {
    p: Player,
    inv: Inventory,
    w: Flat,
    lv: Level,
    it: Interact,
}

impl Rig {
    /// 饥饿值 10、饱和 0 的生存玩家，抬头看天（右键打不到方块），手里（快捷栏第 0 格）是 `hand`。
    fn new(hand: Stack) -> Self {
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, -90.0, true);
        (p.vitals.food, p.vitals.saturation) = (10, 0.0);
        let mut inv = Inventory::default();
        inv.selected = 0;
        inv.items[0] = Some(hand);
        Self { p, inv, w: Flat::default(), lv: Level::new(1), it: Interact::default() }
    }

    fn tick(&mut self) {
        self.it.tick(&mut self.p, false, &mut self.inv, &mut self.w, &mut self.lv, &mut nobody(&mut Mobs::new(1)));
    }

    fn hand(&self) -> Slot {
        self.inv.items[self.inv.selected]
    }

    /// 按住使用键吃完一个就松开，返回吃完的那一刻（从 1 数）；80 刻内没吃完时 panic。
    ///
    /// 吃完的标志是：键一直按着、手里的物品没被换走，"正在吃"却结束了（剩余刻数没了，或者又从头数起）。
    /// 不看手里有没有变，所以吃完什么都不变的物品也认得出来。
    fn eat_one(&mut self) -> u32 {
        self.it.use_down = true;
        let mut prev: Option<u32> = None;
        for t in 1..=80 {
            self.tick();
            let now = self.it.hands.eating.map(|e| e.left);
            if let Some(l) = prev
                && now.is_none_or(|n| n > l)
            {
                self.it.use_down = false;
                self.tick();
                return t;
            }
            prev = now;
        }
        panic!("按住 80 刻没吃完，手里是 {:?}，正在吃：{:?}", self.hand(), self.it.hands.eating);
    }
}

// ---------------- 吃完的完整语义 ----------------

// mod-item-actions / 吃完的完整语义 / 换掉返回的物品
#[test]
fn gilded_replaces_whole_stack_with_ingot() {
    with_test_mods(concat!(module_path!(), "::gilded_replaces_whole_stack_with_ingot"), || {
        let mut r = Rig::new(stack("rmc_test_a:gilded", 3));
        r.eat_one();
        assert_eq!(r.hand(), Some(stack("minecraft:gold_ingot", 1)), "手里应是 1 个金锭");
        assert_eq!(r.p.vitals.food, 14);
    });
}

// mod-item-actions / 吃完的完整语义 / 跳过默认结算
#[test]
fn mirage_skips_default_settlement() {
    with_test_mods(concat!(module_path!(), "::mirage_skips_default_settlement"), || {
        // 对照：吃法一样（都没写秒数）的普通食物，确认走到了结算，也给出该在哪一刻吃完
        let mut c = Rig::new(stack("rmc_test_a:snack", 3));
        let snack = c.eat_one();
        assert_eq!((c.hand(), c.p.vitals.food), (Some(stack("rmc_test_a:snack", 2)), 14), "前提：普通食物吃完要结算");

        let mut r = Rig::new(stack("rmc_test_a:mirage", 3));
        let mirage = r.eat_one();
        assert_eq!(mirage, snack, "前提：mirage 应和普通食物同一刻吃完，而不是中途断了");
        assert_eq!(r.hand(), Some(stack("rmc_test_a:mirage", 3)), "手里数量不变");
        assert_eq!(r.p.vitals.food, 10);
    });
}

// mod-item-actions / 吃完的完整语义 / 在默认结算之前做事
#[test]
fn taster_sees_food_before_and_after() {
    with_test_mods(concat!(module_path!(), "::taster_sees_food_before_and_after"), || {
        let mut r = Rig::new(stack("rmc_test_a:taster", 3));
        clear_action_calls();
        r.eat_one();
        assert_eq!(action_calls(), ["taster.food 10", "taster.food 14"]);
        assert_eq!(r.p.vitals.food, 14);
    });
}

// mod-item-actions / 吃完的完整语义 / 返回空的时候换成容器
#[test]
fn gulp_returning_empty_becomes_bowl() {
    with_test_mods(concat!(module_path!(), "::gulp_returning_empty_becomes_bowl"), || {
        let mut r = Rig::new(stack("rmc_test_a:gulp", 3));
        r.eat_one();
        assert_eq!(r.hand(), Some(stack("minecraft:bowl", 1)), "手里应是 1 个碗");
        // 做了默认结算：营养 4
        assert_eq!(r.p.vitals.food, 14);
    });
}

// ---------------- 物品的提示文字 ----------------

/// 测试 jar 里的英文语言表。`item.durability` 是原版的键和原版的英文（没有原版 jar 时语言表里没有它）。
const LANG: &str = r#"{
    "item.rmc_test_a.labeled": "Labeled Thing",
    "item.rmc_test_a.pebble": "Test Pebble",
    "rmc_test_a.labeled.desc": "A translated description",
    "item.durability": "Durability: %s / %s"
}"#;

/// 测试 jar 所在的临时目录 `rmc-test-item-actions-<tag>-<测试二进制路径的哈希>`：父进程和子进程算出来的一样，
/// 不同 worktree 的测试二进制不会撞名。丢掉时删目录（子进程里 jar 还开着可能删不掉，父进程等子进程结束后再删一次）。
struct LangJar {
    dir: PathBuf,
}

impl LangJar {
    fn new(tag: &str) -> Self {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        std::env::current_exe().expect("找不到测试二进制").hash(&mut h);
        Self { dir: std::env::temp_dir().join(format!("rmc-test-item-actions-{tag}-{:016x}", h.finish())) }
    }

    /// 在子进程里：拼一个 `rmc_test_a` 的 jar，装成全局的模组 jar 表，再建英文界面。
    fn gui(&self) -> Gui {
        let _ = std::fs::remove_dir_all(&self.dir);
        std::fs::create_dir_all(&self.dir).expect("建临时目录");
        let f = std::fs::File::create(self.dir.join("rmc_test_a.jar")).expect("建测试 jar");
        let mut z = zip::ZipWriter::new(f);
        let opt = zip::write::SimpleFileOptions::default();
        z.start_file("META-INF/neoforge.mods.toml", opt).unwrap();
        z.write_all(b"[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1\"\n").unwrap();
        z.start_file("assets/rmc_test_a/lang/en_us.json", opt).unwrap();
        z.write_all(LANG.as_bytes()).unwrap();
        z.finish().unwrap();
        let jars = modjar::Jars::scan(&self.dir).unwrap_or_else(|e| panic!("扫测试 jar 失败：{e}"));
        modjar::install(jars).unwrap_or_else(|e| panic!("装模组 jar 表失败：{e}"));
        let gui = Gui::new(None, None, "en_us");
        assert_eq!(gui.tr("rmc_test_a.labeled.desc"), "A translated description", "前提：语言表里有测试译文");
        gui
    }
}

impl Drop for LangJar {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// mod-item-actions / 物品的提示文字 / 排在名字和耐久之间
#[test]
fn hover_text_between_name_and_durability() {
    let jar = LangJar::new("labeled");
    with_test_mods(concat!(module_path!(), "::hover_text_between_name_and_durability"), || {
        let gui = jar.gui();
        let s = Stack { damage: 1, ..stack("rmc_test_a:labeled", 1) };
        let lines = stack_lines(&gui, &s);
        let texts: Vec<&str> = lines.iter().map(|l| l.0.as_str()).collect();
        // 耐久 10、损坏 1：剩 9
        assert_eq!(texts, ["Labeled Thing", "A translated description", "第二行", "Durability: 9 / 10"]);
        assert_eq!(lines[1].1, 0xFFAA_AAAA, "翻译键那行应是灰色，实际 {:#010X}", lines[1].1);
        assert_eq!(lines[2].1, 0xFFFF_AA00, "第二行应是金色，实际 {:#010X}", lines[2].1);
    });
}

// mod-item-actions / 物品的提示文字 / 没有提示文字的物品
#[test]
fn pebble_tooltip_is_name_only() {
    let jar = LangJar::new("pebble");
    with_test_mods(concat!(module_path!(), "::pebble_tooltip_is_name_only"), || {
        let gui = jar.gui();
        let lines = stack_lines(&gui, &stack("rmc_test_a:pebble", 1));
        let texts: Vec<&str> = lines.iter().map(|l| l.0.as_str()).collect();
        assert_eq!(texts, ["Test Pebble"]);
    });
}

// ---------------- 模组方块的旋转和镜像 ----------------

/// 快照里方块 `name` 那一格的 `facing`。按方块找，不按位置（镜像以后位置会变）；不是正好一格时 panic。
fn facing_in(s: &Snapshot, name: &str) -> &'static str {
    let r = reg();
    let block = r.find(name).unwrap_or_else(|| panic!("没有方块 {name}"));
    let found: Vec<BlockId> = s.ids.iter().map(|(_, id)| *id).filter(|id| std::ptr::eq(r.block(*id), block)).collect();
    assert_eq!(found.len(), 1, "快照里应正好有一格 {name}：{:?}", s.ids);
    r.get(found[0], "facing").unwrap_or_else(|| panic!("{name} 应有 facing 属性"))
}

// mod-item-actions / 模组方块的旋转和镜像 / 轻松建造镜像时用行为
#[test]
fn effortless_mirror_asks_block_behaviour() {
    with_test_mods(concat!(module_path!(), "::effortless_mirror_asks_block_behaviour"), || {
        let east = |name: &str| {
            let d = reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"));
            reg().with(d, "facing", "east")
        };
        let ids = vec![(IVec3::new(0, 0, 0), east("rmc_test_a:facing")), (IVec3::new(1, 0, 0), east("rmc_test_a:turner"))];
        let mut s = Snapshot::new("test".into(), 0, ids);
        assert_eq!(facing_in(&s, "rmc_test_a:facing"), "east", "前提：镜像前朝东");
        assert_eq!(facing_in(&s, "rmc_test_a:turner"), "east", "前提：镜像前朝东");

        // 东西镜像：沿 X 轴翻
        s.transform(Transform::Mirror(Axis::X));
        assert_eq!(s.ids.len(), 2);
        assert_eq!(facing_in(&s, "rmc_test_a:facing"), "east", "没定义 mirror 的应不变");
        assert_eq!(facing_in(&s, "rmc_test_a:turner"), "west", "定义了 mirror 的应翻过来");
    });
}
