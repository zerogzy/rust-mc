//! 场景测试：能力 ftb-essentials（openspec 变更 ftb-essentials-mod）的「默认不装 / 没装」。
//!
//! 装模组是进程级的，所以单独一个文件，里面只有这一个测试：照游戏不带 `--mods` 的启动装模组（`modlist::start(None, ..)`），
//! 它必须是进程里第一件碰注册表的事。

use game::Game;
use game::access::EditWorld;
use game::command::RED;
use glam::DVec3;
use sim::Blocks;
use sim::player::GameMode;
use std::sync::Arc;
use world::{AIR, BlockId, STONE};

/// y < 64 是石头，不能改。
struct Flat;

impl Blocks for Flat {
    fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
        if y < 64 { STONE } else { AIR }
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, _: &[([i32; 3], BlockId)]) -> bool {
        false
    }
}

/// 模组有的、和搬走之前写死的指令。
const NAMES: [&str; 28] = [
    "heal", "home", "back", "playerspawn", "spawn", "rtp", "sethome", "delhome", "listhomes", "warp", "setwarp", "delwarp", "listwarps", "jump", "feed", "extinguish", "fly", "god", "speed", "hat", "open", "enderchest",
    "trashcan", "kit", "give_me_kit", "anvil", "crafting", "stonecutter",
];

// ftb-essentials / 默认不装 / 没装
#[test]
fn 没装() {
    let rules = modtest::RulesDir::new();
    let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
    let hooks = Arc::new(modlist::start(None, &env).unwrap_or_else(|e| panic!("不带 --mods 应能启动：{e}")));
    assert!(!hooks.has_mod("ftbessentials"), "默认不装：{:?}", hooks.mod_ids());

    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.lv.set_hooks(hooks.clone());
    g.mobs.set_hooks(hooks);
    g.allow_commands = true;
    let suggested = g.suggest_mod("");
    for name in NAMES {
        let lines = g.command(&format!("/{name}"), &mut Flat, &|key, _| key.to_string());
        assert_eq!(lines.first(), Some(&("command.unknown.command".to_string(), RED)), "/{name}：{lines:?}");
        assert!(!suggested.iter().any(|s| s == name), "补全里不应有 {name}");
    }
}
