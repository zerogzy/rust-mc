//! 场景测试：content-registry 的「装模组不改原版和老模块的编号」（openspec 变更 mod-registry，任务 10.2，
//! 规格 `openspec/changes/mod-registry/specs/content-registry/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//! 其余 content-registry 场景在 world / modtest / client 里测。
//!
//! 两份注册表都用 `modapi::build_all` 建（取 `Built::registry`），不装全局注册表，所以同一个进程里能建两次。
//! 期望值来自规格：两次里同一个名字的编号相同。

use modapi::{BlockId, Env, ModDef, build_all};
use modtest::RulesDir;

/// 规格里要比的几个编号。
#[derive(Debug, PartialEq, Eq)]
struct Ids {
    stone: BlockId,
    oak_log_x: BlockId,
    workbench: BlockId,
    diamond: BlockId,
}

/// 用这组模组建一份注册表（不装），取出规格里那几个编号；查不到的直接失败。
fn ids(mods: &[&ModDef], what: &str) -> Ids {
    let rules = RulesDir::new();
    let built = build_all(mods, &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("用{what}建注册表失败：{e}"));
    let r = &built.registry;
    let block = |name: &str| r.parse(name).unwrap_or_else(|| panic!("用{what}建的注册表里查不到方块 {name}"));
    let oak_log_x = block("minecraft:oak_log[axis=x]");
    assert_eq!(r.get(oak_log_x, "axis"), Some("x"), "用{what}建的注册表里 minecraft:oak_log[axis=x] 应解析成 axis=x 的状态");
    assert_eq!(r.block_ident(oak_log_x).as_str(), "minecraft:oak_log");
    let workbench = block("immersiveengineering:workbench");
    assert_eq!(r.block_ident(workbench).as_str(), "immersiveengineering:workbench", "用{what}建的注册表里 immersiveengineering:workbench 应查到它自己");
    Ids {
        stone: block("minecraft:stone"),
        oak_log_x,
        workbench,
        diamond: r.item("minecraft:diamond").unwrap_or_else(|| panic!("用{what}建的注册表里查不到物品 minecraft:diamond")),
    }
}

// content-registry / 注册顺序和编号 / 装模组不改原版和老模块的编号
#[test]
fn 装模组不改原版和老模块的编号() {
    let none = ids(&[], "空的模组列表");
    let with = ids(&[&mcwwindows::MOD], "只有 mcwwindows 的模组列表");
    assert_eq!(with.stone, none.stone, "minecraft:stone 的方块编号应相同");
    assert_eq!(with.oak_log_x, none.oak_log_x, "minecraft:oak_log[axis=x] 的方块编号应相同");
    assert_eq!(with.workbench, none.workbench, "immersiveengineering:workbench 的方块编号应相同");
    assert_eq!(with.diamond, none.diamond, "minecraft:diamond 的物品编号应相同");
}
