//! 场景测试：world-recipes 的世界选用的配方。

use modjar::pack::Pack;
use modtest::commandhost::CommandGame;
use sim::item::{Slot, Stack};
use world::log::Capture;

fn write_recipe(game: &CommandGame, pack: &str, id: &str, json: &str) {
    let (namespace, path) = id.split_once(':').expect("配方名要带命名空间");
    game.write_pack(pack, &format!("data/{namespace}/recipe/{path}.json"), json);
}

fn write_dirt_pair(game: &CommandGame, pack: &str, output: &str) {
    write_recipe(
        game,
        pack,
        "world_test:dirt_pair",
        &format!(r#"{{"type":"minecraft:crafting_shaped","pattern":["DD"],"key":{{"D":"minecraft:dirt"}},"result":{{"id":"minecraft:{output}"}}}}"#),
    );
}

fn write_shapeless(game: &CommandGame, pack: &str, id: &str, input: &str, output: &str) {
    write_recipe(
        game,
        pack,
        id,
        &format!(r#"{{"type":"minecraft:crafting_shapeless","ingredients":["minecraft:{input}"],"result":{{"id":"minecraft:{output}"}}}}"#),
    );
}

fn ingredient(name: &str) -> Slot {
    Some(Stack::named(name, 1).unwrap_or_else(|| panic!("未登记材料 {name}")))
}

fn assert_craft(game: &CommandGame, grid: &[Slot], width: usize, expected: Option<(&str, u8)>) {
    let actual = game.commands.world_rules().craft_all(grid, width, &Default::default());
    let actual: Vec<_> = actual.iter().map(|stack| (stack.id, stack.count)).collect();
    let expected: Vec<_> = expected
        .into_iter()
        .map(|(name, count)| (ingredient(name).unwrap().id, count))
        .collect();
    assert_eq!(actual, expected, "合成格：{grid:?}");
}

// world-recipes / 世界选用的配方 / 存档互不影响
#[test]
fn saves_are_isolated() {
    let mut first = CommandGame::new();
    let second = CommandGame::new();
    let dirt = [ingredient("dirt"), ingredient("dirt")];

    write_dirt_pair(&first, "rmc-test-isolated", "stone");
    first.reopen();
    assert_craft(&first, &dirt, 2, Some(("stone", 1)));
    assert_craft(&second, &dirt, 2, None);

    first.save_and_load();
    assert_craft(&first, &dirt, 2, Some(("stone", 1)));
    assert_craft(&second, &dirt, 2, None);
}

// world-recipes / 世界选用的配方 / 包顺序和重载
#[test]
fn pack_order_reload_and_toggle() {
    const BASE: &str = "rmc-test-z-base";
    const OVERRIDE: &str = "rmc-test-a-override";
    let mut game = CommandGame::new();
    let dirt = [ingredient("dirt"), ingredient("dirt")];

    write_dirt_pair(&game, BASE, "stone");
    game.reload();
    // 新包接在已有包之后，目录名字的排序与启用顺序相反。
    write_dirt_pair(&game, OVERRIDE, "glass");
    write_shapeless(&game, OVERRIDE, "world_test:override_only", "gravel", "glass");
    game.ok("reload");
    assert_craft(&game, &dirt, 2, Some(("glass", 1)));
    assert_eq!(game.ok("recipe give @s world_test:dirt_pair"), 1);
    assert_eq!(game.ok("recipe take @s world_test:dirt_pair"), 1);
    assert_eq!(game.ok("recipe give @s world_test:override_only"), 1);
    assert_eq!(game.ok("recipe take @s world_test:override_only"), 1);

    write_dirt_pair(&game, OVERRIDE, "sand");
    game.ok("reload");
    assert_craft(&game, &dirt, 2, Some(("sand", 1)));

    game.ok(&format!(r#"datapack disable "file/{OVERRIDE}""#));
    assert_craft(&game, &dirt, 2, Some(("stone", 1)));
    assert_eq!(game.ok("recipe give @s world_test:dirt_pair"), 1);
    assert_eq!(game.ok("recipe take @s world_test:dirt_pair"), 1);
    assert_eq!(game.fail("recipe give @s world_test:override_only"), "recipe.notFound");

    game.ok(&format!(r#"datapack enable "file/{OVERRIDE}" last"#));
    assert_craft(&game, &dirt, 2, Some(("sand", 1)));
    assert_eq!(game.ok("recipe give @s world_test:dirt_pair"), 1);
    assert_eq!(game.ok("recipe give @s world_test:override_only"), 1);
}

// world-recipes / 世界选用的配方 / 精确覆盖
#[test]
fn overrides_only_the_full_recipe_id() {
    const MOD: &str = "rmc-test-mod-recipes";
    const OVERRIDE: &str = "rmc-test-replacements";
    let mut game = CommandGame::new();
    let planks = [ingredient("oak_planks"), ingredient("oak_planks")];
    let bamboo = [ingredient("bamboo"), ingredient("bamboo")];
    let clay_ball = [ingredient("clay_ball")];
    let brick = [ingredient("brick")];
    let gravel = [ingredient("gravel")];

    // 用低优先级包提供模组配方，同路径的另一命名空间也产出木棍。
    write_shapeless(&game, MOD, "rmc_test_a:stick", "clay_ball", "stick");
    write_shapeless(&game, MOD, "world_test:stick", "brick", "stick");
    let mod_path = game.datapacks.join(MOD);
    let mod_pack = || Pack::open(&mod_path).expect("打开模拟模组包");
    game.commands.load_packs(vec![mod_pack()], &game.host.game.hooks);
    assert_craft(&game, &planks, 1, Some(("stick", 4)));
    assert_craft(&game, &bamboo, 1, Some(("stick", 1)));
    assert_craft(&game, &clay_ball, 1, Some(("stick", 1)));
    assert_craft(&game, &brick, 1, Some(("stick", 1)));

    write_shapeless(&game, OVERRIDE, "minecraft:stick", "gravel", "stone");
    write_shapeless(&game, OVERRIDE, "rmc_test_a:stick", "clay_ball", "glass");
    let replacement = Pack::open(&game.datapacks.join(OVERRIDE)).expect("打开覆盖包");
    game.commands.load_packs(vec![mod_pack(), replacement], &game.host.game.hooks);
    assert_craft(&game, &planks, 1, None);
    assert_craft(&game, &gravel, 1, Some(("stone", 1)));
    assert_craft(&game, &clay_ball, 1, Some(("glass", 1)));
    assert_craft(&game, &bamboo, 1, Some(("stick", 1)));
    assert_craft(&game, &brick, 1, Some(("stick", 1)));
}

// world-recipes / 世界选用的配方 / 包顺序和重载（原版也参与排序）
#[test]
fn vanilla_priority_and_disable() {
    let mut game = CommandGame::new();
    let planks = [ingredient("oak_planks"), ingredient("oak_planks")];
    write_shapeless(&game, "rmc-test-order", "minecraft:stick", "gravel", "stone");
    game.reload();
    game.ok(r#"datapack disable "file/rmc-test-order""#);
    game.ok(r#"datapack enable "file/rmc-test-order" first"#);
    assert_craft(&game, &planks, 1, Some(("stick", 4)));
    assert_craft(&game, &[ingredient("gravel")], 1, None);
    game.ok("datapack disable vanilla");
    assert_craft(&game, &planks, 1, None);
    assert_craft(&game, &[ingredient("gravel")], 1, Some(("stone", 1)));
    assert_eq!(game.fail("recipe give @s minecraft:clock"), "recipe.notFound");
    game.ok("datapack enable vanilla last");
    assert_craft(&game, &planks, 1, Some(("stick", 4)));
    assert_eq!(game.ok("recipe give @s minecraft:clock"), 1);
}

// world-recipes / 世界选用的配方 / 包顺序和重载（原版标签按包位置追加）
#[test]
fn vanilla_tag_priority() {
    let mut game = CommandGame::new();
    game.write_pack("rmc-test-tags", "data/minecraft/tags/item/planks.json",
        r#"{"replace":true,"values":["minecraft:gravel"]}"#);
    let planks = [ingredient("oak_planks"), ingredient("oak_planks")];
    let gravel = [ingredient("gravel"), ingredient("gravel")];
    game.reload();
    assert_craft(&game, &planks, 1, None);
    assert_craft(&game, &gravel, 1, Some(("stick", 4)));
    game.ok(r#"datapack disable "file/rmc-test-tags""#);
    game.ok(r#"datapack enable "file/rmc-test-tags" first"#);
    assert_craft(&game, &planks, 1, Some(("stick", 4)));
    assert_craft(&game, &gravel, 1, Some(("stick", 4)));
}

// world-recipes / 世界选用的配方 / 精确覆盖（手写补项和炉种）
#[test]
fn supplemental_ids_and_station_tags() {
    let mut game = CommandGame::new();
    let rocket = |g: &CommandGame| g.commands.world_rules().book.iter().any(|r| r.out.name() == "firework_rocket");
    assert!(rocket(&game));
    write_shapeless(&game, "rmc-test-rocket", "minecraft:firework_rocket_simple", "gravel", "stone");
    game.reload();
    assert!(!rocket(&game));
    let mut other = CommandGame::new();
    other.write_pack("rmc-test-tag", "data/minecraft/tags/item/smelts_to_glass.json", r#"{"values":["minecraft:raw_iron_block"]}"#);
    other.reload();
    let table = other.commands.world_rules();
    let raw = ingredient("raw_iron_block").unwrap().id;
    assert_eq!(table.cook_in("furnace", raw).unwrap().0.name(), "glass");
    assert!(table.cook_in("blast_furnace", raw).is_none());
}

// world-recipes / 世界选用的配方 / 精确覆盖（炉种分开）
#[test]
fn replacing_smelting_keeps_smoking() {
    let mut game = CommandGame::new();
    let beef = ingredient("beef").unwrap().id;
    let cooked = ingredient("cooked_beef").unwrap();
    write_shapeless(&game, "rmc-test-oven", "minecraft:cooked_beef", "gravel", "stone");
    game.reload();
    let table = game.commands.world_rules();
    assert_eq!(table.cook_in("furnace", beef), None);
    assert_eq!(table.cook_in("smoker", beef), Some((cooked, 100)));
    write_shapeless(&game, "rmc-test-oven", "minecraft:cooked_beef_from_smoking", "clay_ball", "stone");
    game.reload();
    assert_eq!(game.commands.world_rules().cook_in("smoker", beef), None);
}

// world-recipes / 世界选用的配方 / 坏配方（界面同步上限）
#[test]
fn oversized_group_is_not_published() {
    let mut game = CommandGame::new();
    write_dirt_pair(&game, "rmc-test-length", "stone");
    let json = serde_json::json!({
        "type":"minecraft:crafting_shapeless", "ingredients":["minecraft:gravel"],
        "result":{"id":"minecraft:glass"}, "group":"x".repeat(32768),
    });
    write_recipe(&game, "rmc-test-length", "world_test:long", &json.to_string());
    game.reload();
    assert_eq!(game.fail("recipe give @s world_test:long"), "recipe.notFound");
    assert_craft(&game, &[ingredient("gravel")], 1, None);
    let rules = game.commands.world_rules();
    let remote = sim::rules::WorldRules::decode_recipes(rules.recipe_bytes().unwrap()).unwrap();
    assert_eq!(remote.book.len(), rules.book.len());
    assert_craft(&game, &[ingredient("dirt"), ingredient("dirt")], 2, Some(("stone", 1)));
}

// world-recipes / 世界选用的配方 / 坏配方
#[test]
fn malformed_recipe_is_reported_without_losing_valid_recipe() {
    const PACK: &str = "rmc-test-malformed";
    const BAD: &str = "world_test:broken_ingredients";
    let mut game = CommandGame::new();
    // JSON 能读，配方的材料格式有误。
    write_recipe(
        &game,
        PACK,
        BAD,
        r#"{"type":"minecraft:crafting_shapeless","ingredients":"minecraft:gravel","result":{"id":"minecraft:stone"}}"#,
    );
    write_recipe(
        &game,
        PACK,
        "world_test:valid_shapeless",
        r#"{"type":"minecraft:crafting_shapeless","ingredients":["minecraft:dirt","minecraft:gravel"],"result":{"id":"minecraft:glass","count":2}}"#,
    );
    let warnings = Capture::start();
    game.ok("reload");

    assert!(warnings.has(BAD), "日志没有指出坏配方 {BAD}：{:?}", warnings.lines());
    assert!(warnings.lines().iter().any(|line| line.contains(BAD) && line.contains(PACK)));
    let reversed = [ingredient("gravel"), ingredient("dirt")];
    assert_craft(&game, &reversed, 2, Some(("glass", 2)));
    assert_eq!(game.ok("recipe give @s world_test:valid_shapeless"), 1);
    assert_eq!(game.fail(&format!("recipe give @s {BAD}")), "recipe.notFound");
    write_shapeless(&game, PACK, BAD, "dirt", "glass");
    game.ok("reload");
    assert_eq!(game.ok(&format!("recipe give @s {BAD}")), 1);
}
