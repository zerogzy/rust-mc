//! 场景测试：mcwwindows 能力里只靠注册就能验证的场景（openspec 变更 mod-registry，任务 10.2，
//! 规格 `openspec/changes/mod-registry/specs/mcwwindows/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖：「方块和物品」的"数量"，「平开窗的外形」的"开着能穿过"、"关着穿不过"。
//! "创造模式物品页"在 `crates/client/src/scenario_mcwwindows.rs`；其余场景在第 12 组补进本文件。
//!
//! 约定：
//! - 全局注册表由 [`install`] 在本测试二进制里装一次，只装窗户模组（`modtest::install_mods(&[&mcwwindows::MOD])`）。
//!   所以不能用会先装测试模组的 `modtest::Game::new`、`modtest::block`、`modtest::stack`；
//!   一局用 [`game`] 照 `Game::with_seed` 的样子直接拼（`Game` 的字段都是公开的），方块状态用 `reg().parse("名字[属性=值,…]")` 取；
//! - 测试世界是 `modtest::Flat`：y < 64 是石头，其余空气；
//! - 期望值一律来自规格。

use modapi::{BlockId, DVec3, Env, IVec3, reg};
use modtest::sim::level::Level;
use modtest::sim::mob::Mobs;
use modtest::sim::player::{GameMode, Keys, Player};
use modtest::{Flat, Game, RulesDir};
use std::sync::Arc;

// ---------------- 辅助 ----------------

/// 装上只有窗户模组的全局注册表，一个进程只装一次；装不上时 panic。
fn install() {
    static DONE: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    if let Err(e) = DONE.get_or_init(|| modtest::install_mods(&[&mcwwindows::MOD])) {
        panic!("装不上窗户模组：{e}");
    }
}

/// 建一局（照 `Game::with_seed`，种子 1），事件总线用只有窗户模组的列表建。规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    install();
    let rules = RulesDir::new();
    let hooks = Arc::new(modapi::build(&[&mcwwindows::MOD], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("建事件总线失败：{e}")));
    let mut lv = Level::new(1);
    lv.set_hooks(hooks.clone());
    lv.clock = 6000;
    let mut mobs = Mobs::new(1);
    mobs.set_hooks(hooks.clone());
    let player = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let g = Game { world: Flat::default(), lv, mobs, hooks, player, held: None, offhand: None, armor: [None; 4], sneaking: false };
    (g, rules)
}

/// 按 "名字[属性=值,…]" 取方块状态，并检查每个属性确实是这个值（`parse` 遇到没有的属性会原样跳过）。
fn state(spec: &str) -> BlockId {
    install();
    let r = reg();
    let id = r.parse(spec).unwrap_or_else(|| panic!("注册表里查不到方块 {spec}"));
    let (name, rest) = spec.split_once('[').unwrap_or((spec, ""));
    assert_eq!(r.block_ident(id).as_str(), name, "{spec} 应解析成方块 {name}");
    for kv in rest.trim_end_matches(']').split(',').filter(|s| !s.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap();
        assert_eq!(r.get(id, k), Some(v), "{spec} 的属性 {k} 应是 {v}");
    }
    id
}

/// 玩家站在 (0.5,64,0.5)，朝 +x（原版 yaw 约定：0 朝 +z，-90 朝 +x）。
fn face_east(g: &mut Game) {
    let spawn = DVec3::new(0.5, 64.0, 0.5);
    g.player.pos = spawn;
    g.player.old_pos = spawn;
    g.player.y_rot = -90.0;
}

/// 只按着"前进"。
fn forward() -> Keys {
    Keys { forward: true, ..Default::default() }
}

// ---------------- 方块和物品 ----------------

// mcwwindows / 方块和物品 / 数量
#[test]
fn 数量() {
    install();
    let r = reg();
    let blocks = r.blocks.iter().filter(|b| b.ident.namespace() == "mcwwindows").count();
    let items = r.items.iter().filter(|i| i.ident.namespace() == "mcwwindows").count();
    assert_eq!(blocks, 346, "命名空间 mcwwindows 的方块应有 346 个");
    assert_eq!(items, 351, "命名空间 mcwwindows 的物品应有 351 个");
}

// ---------------- 平开窗的外形 ----------------

// mcwwindows / 平开窗的外形 / 开着能穿过
#[test]
fn 开着能穿过() {
    let (mut g, _r) = game();
    g.world.set(IVec3::new(1, 64, 0), state("mcwwindows:oak_window2[facing=east,windowstate=open_left]"));
    face_east(&mut g);
    g.walk(forward(), 40);
    assert!(g.player.pos.x > 2.0, "窗开着，玩家应走过了 x=2，实际 x = {}", g.player.pos.x);
}

// mcwwindows / 平开窗的外形 / 关着穿不过
#[test]
fn 关着穿不过() {
    let (mut g, _r) = game();
    g.world.set(IVec3::new(1, 64, 0), state("mcwwindows:oak_window2[facing=east,windowstate=closed]"));
    face_east(&mut g);
    for t in 0..40 {
        g.walk(forward(), 1);
        assert!(g.player.pos.x <= 1.1375, "第 {t} 刻玩家的 x 应不大于 1.1375（窗的薄板从 x=1.4375 开始，玩家半宽 0.3），实际是 {}", g.player.pos.x);
    }
    // 排除"根本没走"：玩家应往 +x 走到了贴着窗的地方附近
    assert!(g.player.pos.x > 0.6, "玩家应往 +x 走了，实际 x = {}", g.player.pos.x);
}
