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

/// 合成格修东西时哪些附魔是诅咒，看这个世界的（`RepairItemRecipe`）：打开、关上界面那一刻就认，重新读了数据包也跟着换。
#[test]
fn 修理留下的诅咒看这个世界的附魔() {
    use sim::commands::nbt::{Compound, Tag};
    use sim::enchantment::{CURSE, ENCHANTMENTS, Enchantments, read};
    let curse = |id: &str| std::sync::Arc::new(Enchantments::new(Vec::new(), [(CURSE.to_string(), vec![id.to_string()])].into()));
    let list = Compound::from([("t:a".to_string(), Tag::Int(1)), ("t:b".to_string(), Tag::Int(1))]);
    let comps = sim::components::Comps::new([(ENCHANTMENTS.to_string(), Some(Tag::Compound(list)))].into());
    let sword = Stack { damage: 200, ..Stack::named("iron_sword", 1).expect("前提：有铁剑") }.with_comps(comps);
    // 摆上两把，马上算结果
    let kept = |g: &mut Game| {
        (g.inv.craft[0], g.inv.craft[1]) = (Some(sword.clone()), Some(sword.clone()));
        g.menu.calc(&g.inv);
        let s = g.menu.result.as_ref().expect("修得出来");
        read(s, ENCHANTMENTS).into_iter().map(|e| e.0).collect::<Vec<_>>()
    };
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.inv = Default::default();
    g.lv.enchantments = curse("t:a");
    g.open_own();
    assert_eq!(kept(&mut g), ["t:a"], "打开物品栏");

    g.lv.enchantments = curse("t:b");
    g.command_tick(&mut Flat);
    assert_eq!(kept(&mut g), ["t:b"], "换了数据包，格子里的没动过");

    g.lv.enchantments = curse("t:a");
    g.open_menu(sim::uses::Menu::Craft(glam::IVec3::new(0, 64, 2)), world::id_of("crafting_table").unwrap(), &mut Flat);
    assert_eq!(kept(&mut g), ["t:a"], "打开工作台");

    g.lv.enchantments = curse("t:b");
    g.close_container(&mut Flat);
    assert_eq!(kept(&mut g), ["t:b"], "关上工作台");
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
