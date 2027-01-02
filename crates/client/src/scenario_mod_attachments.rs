//! client 层的数据附件场景测试（openspec 变更 mod-registry，任务 8.2，
//! 规格 `openspec/specs/mod-attachments/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖：「附件随存档保存」4 个（存档在 client）、「玩家死后的附件」1 个（重生在 client 的 `Controller::respawn`）。
//! 其余场景在 `crates/sim/tests/scenario/mod_attachments.rs`。
//!
//! 约定（design.md D7、D13）：
//! - 要用测试模组 `rmc_test_a` 的附件类型（和箱子以外的测试方块），测试本体用 `testkit::with_test_mods` 在子进程里跑；
//! - 附件类型登记在每份 `Hooks` 里：建一局时模组列表里放 `modtest::TEST_A`，键用 `modtest::counter(&hooks)` 取；
//! - 保存走 `LevelData::capture` / `PlayerData::capture` / `WorldData::capture` 加 `save::testkit::write`（和游戏里保存同一条路），
//!   读档走 `save::open` 加 `LevelData::restore` / `PlayerData::restore_attachments`。`LevelData::restore` 不带事件总线，
//!   世界和方块实体的附件按 `Level` 上装的那份认，所以读档时先 `set_hooks` 再 `restore`；
//! - 世界目录建在系统临时目录下的 `rmc-test-*`（`save::testkit::temp_root`），由 `Root` 守卫在测试结束（包括断言失败）时删掉；
//! - 期望值一律来自规格。

use crate::inventory::Inventory;
use crate::save::testkit::{self, put, temp_root};
use crate::save::{self, LevelData, PlayerData, WorldData};
use crate::testkit::with_test_mods;
use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, TEST_A, TEST_B, counter, scratch, stack};
use sim::hooks::{Attachments, Env, Hooks, build};
use sim::level::{Level, View};
use sim::place::Edits;
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use world::blocks::reg;

// ---------------- 辅助 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);

/// 临时世界根目录；丢掉时整个删掉（断言失败时也删）。
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 用 `rmc_test_a` 建一局；玩家挪到 (2.5,64,2.5)，不挡着要放箱子的 (0,64,0)（规格没说玩家站在哪）。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_A], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    let stand = DVec3::new(2.5, 64.0, 2.5);
    g.player.pos = stand;
    g.player.old_pos = stand;
    (g, rules)
}

/// 玩家在 (0,63,0) 石头的顶面上放一个箱子，放在 (0,64,0)。
fn place_chest(g: &mut Game) {
    let chest = stack("minecraft:chest", 1);
    assert_eq!(g.place(chest.id, IVec3::new(0, 63, 0)).map(|(p, _)| p), Some(P0), "箱子应放在 (0,64,0)");
    assert_eq!(reg().block(g.world.block(P0)).name, reg().block(chest.id).name, "(0,64,0) 应是箱子");
}

/// 对 `p` 这一格的方块实体的附件做 `f`（方块实体用 `Edits::entity` 取：箱子这一格还没建时建一个新的，照 `getBlockEntity`）。
fn on_entity<R>(g: &mut Game, p: IVec3, f: impl FnOnce(&mut Attachments) -> R) -> R {
    let mut e = Edits::new(&g.world, &mut g.lv);
    f(&mut e.entity(p).attachments)
}

/// 把这一局的世界、玩家、(0,64,0) 那一格（有方块时）保存成 `root/name`。
fn save_game(g: &Game, root: &Path, name: &str) {
    let mut edits = HashMap::new();
    let at = g.world.block(P0);
    if at != world::AIR {
        put(&mut edits, P0, at);
    }
    save_level(&g.lv, &g.player, &edits, root, name);
}

/// 保存一个 `Level` 和玩家。
fn save_level(lv: &Level, p: &Player, edits: &HashMap<(i32, i32), Arc<world::stream::ColumnEdits>>, root: &Path, name: &str) {
    let world = WorldData::capture("rmc-test", 7, 0.0, PlayerData::capture(p, &Inventory::default()), &crate::game::Drops::new(), LevelData::capture(lv, None), &sim::mob::Mobs::new(7));
    testkit::write(root, name, edits, world).unwrap_or_else(|e| panic!("保存失败：{e}"));
}

/// 重新读档：新建 `Level`，先装上 `hooks`（附件按它认），再 restore；玩家的附件也按 `hooks` 恢复。
fn load(root: &Path, name: &str, hooks: &Arc<Hooks>) -> (Level, Player) {
    let l = save::open(root, name).unwrap_or_else(|e| panic!("读存档失败：{e}"));
    let w = l.world.as_ref().expect("存档里应该有 world.json");
    let mut lv = Level::new(w.seed as u64);
    lv.set_hooks(hooks.clone());
    w.overworld.level.restore(&mut lv, &l.edits);
    let mut p = Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Survival);
    w.player.as_ref().expect("应有房主").restore_attachments(&mut p, hooks);
    drop(l);
    (lv, p)
}

/// 主世界的 `level.json` 和 `world.json` 的原文。
fn save_text(root: &Path, name: &str) -> [String; 2] {
    [testkit::overworld_dir(root, name).join("level.json"), root.join(name).join("world.json")].map(|p| fs::read_to_string(&p).unwrap_or_else(|e| panic!("读不到 {}：{e}", p.display())))
}

// ---------------- 附件随存档保存 ----------------

// mod-attachments / 附件随存档保存 / 三种持有者都读回来
#[test]
fn 三种持有者都读回来() {
    with_test_mods(concat!(module_path!(), "::三种持有者都读回来"), || {
        let (mut g, _rules) = game();
        let k = counter(&g.hooks);
        place_chest(&mut g);
        g.lv.attachments.set_data(k, 1);
        g.player.attachments.set_data(k, 2);
        on_entity(&mut g, P0, |a| a.set_data(k, 3));

        let root = Root(temp_root("att-three"));
        save_game(&g, &root.0, "w");
        let (mut lv, mut p) = load(&root.0, "w", &g.hooks);

        assert_eq!(*lv.attachments.get_data(k), 1, "读档后世界上的 rmc_test_a:counter");
        assert_eq!(*p.attachments.get_data(k), 2, "读档后玩家上的 rmc_test_a:counter");
        let be = lv.entities.get_mut(&P0).expect("读档后 (0,64,0) 的箱子应有方块实体");
        assert_eq!(*be.attachments.get_data(k), 3, "读档后 (0,64,0) 箱子上的 rmc_test_a:counter");
    });
}

// mod-attachments / 附件随存档保存 / 只有附件的方块实体也保存
#[test]
fn 只有附件的方块实体也保存() {
    with_test_mods(concat!(module_path!(), "::只有附件的方块实体也保存"), || {
        let (mut g, _rules) = game();
        let k = counter(&g.hooks);
        place_chest(&mut g);
        on_entity(&mut g, P0, |a| a.set_data(k, 7));
        let be = g.lv.entities.get(&P0).expect("前提：箱子有方块实体");
        assert!(be.items.iter().all(|s| s.is_none()), "前提：箱子是空的");
        assert!(be.title.is_empty(), "前提：箱子没改过名字");

        let root = Root(temp_root("att-only"));
        save_game(&g, &root.0, "w");
        let (mut lv, _p) = load(&root.0, "w", &g.hooks);

        let be = lv.entities.get_mut(&P0).expect("读档后 (0,64,0) 的箱子应有方块实体（只有附件也要保存）");
        assert_eq!(*be.attachments.get_data(k), 7, "读档后箱子上的 rmc_test_a:counter");
    });
}

// mod-attachments / 附件随存档保存 / 不存档的附件
#[test]
fn 不存档的附件() {
    with_test_mods(concat!(module_path!(), "::不存档的附件"), || {
        let (mut g, _rules) = game();
        let s = scratch(&g.hooks);
        g.lv.attachments.set_data(s, 9);
        assert_eq!(g.lv.attachments.get(s).copied(), Some(9), "前提：世界上的 rmc_test_a:scratch 是 9");

        let root = Root(temp_root("att-scratch"));
        save_game(&g, &root.0, "w");
        let (lv, _p) = load(&root.0, "w", &g.hooks);

        assert!(!lv.attachments.has_data(s), "读档后世界上应没有 rmc_test_a:scratch：{:?}", lv.attachments);
    });
}

// mod-attachments / 附件随存档保存 / 认不得的附件类型
#[test]
fn 认不得的附件类型() {
    with_test_mods(concat!(module_path!(), "::认不得的附件类型"), || {
        // 装着 rmc_test_a 的模组列表：世界上有 rmc_test_a:counter，保存
        let (mut g, _rules) = game();
        let k = counter(&g.hooks);
        g.lv.attachments.set_data(k, 1);
        let root = Root(temp_root("att-unknown"));
        save_game(&g, &root.0, "w");
        assert!(save_text(&root.0, "w")[0].contains("rmc_test_a:counter"), "前提：第一次保存的 level.json 里有 rmc_test_a:counter");

        // 不装 rmc_test_a、装着 rmc_test_b 的模组列表读档
        let rules_b = RulesDir::new();
        let hooks_b = Arc::new(build(&[&TEST_B], &Env { rules_dir: rules_b.path().to_path_buf() }).unwrap_or_else(|e| panic!("只装 rmc_test_b 应通过检查：{e}")));
        assert!(hooks_b.attachment_type("rmc_test_a:counter").is_none(), "前提：这份事件总线里认不得 rmc_test_a:counter");
        let log = world::log::Capture::start();
        let (lv, p) = load(&root.0, "w", &hooks_b);
        assert!(log.has("rmc_test_a:counter"), "日志里应有一条含 rmc_test_a:counter 的警告：{:?}", log.lines());

        // 然后保存
        save_level(&lv, &p, &HashMap::new(), &root.0, "w");
        for text in save_text(&root.0, "w") {
            assert!(!text.contains("rmc_test_a:counter"), "新保存的存档里不应有 rmc_test_a:counter：{text}");
        }
    });
}

// ---------------- 玩家死后的附件 ----------------

// mod-attachments / 玩家死后的附件 / 死后保留和不保留
#[test]
fn 死后保留和不保留() {
    with_test_mods(concat!(module_path!(), "::死后保留和不保留"), || {
        let rules = RulesDir::new();
        let hooks = build(&[&TEST_A], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("rmc_test_a 应通过检查：{e}"));
        let (k, s) = (counter(&hooks), scratch(&hooks));
        let mut c = crate::camera::Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.game.player.attachments.set_data(k, 4);
        c.game.player.attachments.set_data(s, 9);

        // 走真实的受伤致死，再点重生（死亡界面的"重生"）
        c.game.player.hurt(sim::vitals::Cause::Magic, f32::MAX);
        assert!(!c.game.player.alive(), "前提：玩家已死");
        c.respawn();

        assert_eq!(c.game.player.attachments.get(k).copied(), Some(4), "重生后标明死后保留的 rmc_test_a:counter 应还是 4");
        assert!(!c.game.player.attachments.has_data(s), "重生后应没有没标明死后保留的 rmc_test_a:scratch");
    });
}
