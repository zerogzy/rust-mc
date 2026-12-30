//! 场景测试：规则 `limited_crafting` 和合成格（openspec 变更 commands-items，specs/commands-items/spec.md「recipe 命令」）。
//! 只用权威 crate：配方由命令 `recipe` 学会，`Game::command_tick` 告诉合成格，`Container::calc` 算结果格。

use game::Game;
use game::access::EditWorld;
use glam::DVec3;
use sim::Blocks;
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::player::GameMode;
use world::{AIR, BlockId, STONE};

/// y < 64 是石头，改不了。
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

/// 生存玩家开着物品栏，2×2 的合成格里竖着摆两块橡木木板。
fn game() -> Game {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.inv = Default::default();
    g.open_own();
    (g.inv.craft[0], g.inv.craft[2]) = (Stack::named("oak_planks", 1), Stack::named("oak_planks", 1));
    assert!(g.inv.craft[0].is_some(), "前提：有橡木木板");
    g
}

fn run(g: &mut Game, line: &str) {
    let o = g.execute(line, PermissionLevel::Gamemasters, &mut Flat);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
}

/// 走一刻命令，再看结果格：(名字, 个数)。
fn made(g: &mut Game) -> Option<(&'static str, u8)> {
    g.command_tick(&mut Flat);
    g.menu.calc(&g.inv);
    g.menu.result.clone().map(|s| (s.name(), s.count))
}

/// 能力 commands-items / recipe 命令 / 只能合成学会的
#[test]
fn only_learned_recipes_craft() {
    let mut g = game();
    assert_eq!(made(&mut g), Some(("stick", 4)), "规则关着时不用学");

    run(&mut g, "gamerule limited_crafting true");
    assert_eq!(made(&mut g), None, "没学会");
    run(&mut g, "recipe give @s stick");
    assert_eq!(made(&mut g), Some(("stick", 4)), "学会了");
    run(&mut g, "recipe take @s stick");
    assert_eq!(made(&mut g), None, "又忘了");

    run(&mut g, "gamerule limited_crafting false");
    assert_eq!(made(&mut g), Some(("stick", 4)), "规则关上以后");
}

/// 能力 commands-items / recipe 命令 / 只能合成学会的（看的是哪个配方，不是哪种产物：`RecipeCraftingHolder.setRecipeUsed`）
#[test]
fn another_recipe_of_the_same_item_does_not_count() {
    let mut g = game();
    run(&mut g, "gamerule limited_crafting true");
    // 两根竹子做一根木棍，和两块木板做四根是两个配方
    run(&mut g, "recipe give @s stick_from_bamboo_item");
    assert_eq!(made(&mut g), None, "没学会 `stick`");
}
