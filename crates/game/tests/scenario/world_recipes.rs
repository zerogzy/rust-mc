//! 场景测试：world-recipes / 世界里的制作和结算（第 2 组）。
//! 数据包走服务端命令加载，菜单走玩家动作，机器随同一个 Game 走刻。

use game::access::{EditWorld, edit};
use game::menu::{ContainerInput, SlotRef};
use game::{Action, Game};
use glam::{DVec3, IVec3};
use serde_json::{Value, json};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Commands;
use sim::hooks::command::PermissionLevel;
use sim::item::{Slot, Stack};
use sim::level::{BlockEntity, kind};
use sim::player::GameMode;
use sim::uses::Menu;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use world::{AIR, BlockId, STONE};

const AT: IVec3 = IVec3::new(0, 64, 2);
const PACK: &str = "file/test";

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
    fn apply(&mut self, changes: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(changes.iter().copied());
        !changes.is_empty()
    }
}

struct Packs(PathBuf);

impl Packs {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-{}-world-menu-{n}", std::process::id()));
        std::fs::create_dir(&dir).expect("创建本场景的临时目录");
        let packs = Self(dir);
        packs.write("pack.mcmeta", json!({"pack":{"description":"场景配方","min_format":107,"max_format":107}}));
        packs
    }

    fn write(&self, path: &str, data: Value) {
        let path = self.0.join("test").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).expect("创建数据包目录");
        std::fs::write(path, data.to_string()).expect("写入数据包资源");
    }

    fn recipe(&self, name: &str, data: Value) {
        self.write(&format!("data/world_test/recipe/{name}.json"), data);
    }

    fn dirt_pair(&self, output: &str) {
        self.recipe("dirt_pair", json!({
            "type":"minecraft:crafting_shaped", "pattern":["DD"],
            "key":{"D":"minecraft:dirt"}, "result":{"id":output}
        }));
    }
}

impl Drop for Packs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn game(packs: &Packs) -> (Game, Flat) {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.inv = Default::default();
    g.spawned = true;
    g.cmd.engine = Commands::new(Some(packs.0.clone()), &g.lv.hooks);
    let mut w = Flat::default();
    run(&mut g, &mut w, "reload");
    g.command_tick(&mut w);
    assert!(g.cmd.engine.packs().is_enabled(PACK), "前提：世界启用了测试包");
    (g, w)
}

fn run(g: &mut Game, w: &mut Flat, line: &str) {
    let outcome = g.execute(line, PermissionLevel::Gamemasters, w);
    assert!(outcome.error.is_none(), "{line} 报错：{:?}", outcome.error);
    assert!(outcome.results.iter().any(|&(ok, _)| ok), "{line} 没有执行成功：{:?}", outcome.feedback);
}

fn disable(g: &mut Game, w: &mut Flat) {
    run(g, w, &format!(r#"datapack disable "{PACK}""#));
    assert!(!g.cmd.engine.packs().is_enabled(PACK), "测试包应已停用");
}

fn st(name: &str, count: u8) -> Slot {
    Some(Stack::named(name, count).unwrap_or_else(|| panic!("物品表里应有 {name}")))
}

fn block(name: &str) -> BlockId {
    world::id_of(name).unwrap_or_else(|| panic!("方块表里应有 {name}"))
}

fn put(g: &mut Game, w: &mut Flat, at: IVec3, state: BlockId, input: &[Slot]) {
    w.apply(&[(at.to_array(), state)]);
    let mut items = vec![None; sim::level::slot_count(state)];
    items[..input.len()].clone_from_slice(input);
    if !items.is_empty() {
        g.lv.restore(at, kind(state), BlockEntity { items, ..Default::default() });
    }
}

fn items(g: &Game, at: IVec3) -> &[Slot] {
    &g.lv.entities[&at].items
}

fn click(g: &mut Game, w: &mut Flat, slot: SlotRef) {
    let slot_num = g.menu.slots.iter().position(|&r| r == slot)
        .unwrap_or_else(|| panic!("当前菜单里应有 {slot:?}")) as i16;
    g.act(Action::ContainerClick {
        container_id: g.menu.id, slot_num, button_num: 0, input: ContainerInput::Pickup,
    }, w);
}

fn fill(g: &mut Game, w: &mut Flat, cell: usize, stack: Slot) {
    g.inv.carried = stack;
    click(g, w, SlotRef::Craft(cell));
    assert_eq!(g.inv.carried, None, "原料应放进合成格 {cell}");
}

fn ticks(g: &mut Game, w: &mut Flat, n: usize) {
    for _ in 0..n {
        g.world_only_tick(w);
    }
}

fn empty_hands_and_bag(g: &Game) {
    assert_eq!(g.inv.carried, None, "鼠标上没有产物");
    assert!(g.inv.items.iter().all(Option::is_none), "物品栏没有多出产物");
    assert!(g.drops.list.is_empty(), "地上没有多出产物");
}

fn craft_menu(bench: bool) {
    let packs = Packs::new();
    packs.dirt_pair("minecraft:stone");
    let (mut g, mut w) = game(&packs);
    if bench {
        let state = block("crafting_table");
        put(&mut g, &mut w, AT, state, &[]);
        g.open_menu(Menu::Craft(AT), state, &mut w);
    } else {
        g.open_own();
    }
    let width = if bench { 3 } else { 2 };
    assert_eq!(g.menu.grid_size(), width * width);

    fill(&mut g, &mut w, 0, st("dirt", 3));
    fill(&mut g, &mut w, width, st("dirt", 3));
    assert_eq!(g.menu.result, None, "竖放没有预览");
    click(&mut g, &mut w, SlotRef::Result);
    empty_hands_and_bag(&g);
    assert_eq!((g.inv.craft[0], g.inv.craft[width]), (st("dirt", 3), st("dirt", 3)));

    click(&mut g, &mut w, SlotRef::Craft(width));
    assert_eq!(g.inv.carried, st("dirt", 3));
    click(&mut g, &mut w, SlotRef::Craft(1));
    assert_eq!(g.menu.result, st("stone", 1), "横放预览一块石头");
    click(&mut g, &mut w, SlotRef::Result);
    assert_eq!(g.inv.carried.take(), st("stone", 1));
    assert_eq!(g.inv.craft[..2], [st("dirt", 2); 2], "每格消耗一块泥土");

    let menu_id = g.menu.id;
    packs.dirt_pair("minecraft:glass");
    run(&mut g, &mut w, "reload");
    g.command_tick(&mut w);
    g.menu.calc(&g.inv);
    assert_eq!(g.menu.id, menu_id, "重载期间保留打开的菜单");
    assert_eq!(g.menu.result, st("glass", 1), "摆法没变，预览跟随重载");
    click(&mut g, &mut w, SlotRef::Result);
    assert_eq!(g.inv.carried.take(), st("glass", 1));
    assert_eq!(g.inv.craft[..2], [st("dirt", 1); 2]);
    assert_eq!(g.menu.result, st("glass", 1), "前提：停包前还有一份预览");

    let inputs = g.inv.craft;
    disable(&mut g, &mut w);
    // 停包后立刻点击，复现服务器还没走下一刻时到达的取物动作。
    assert_eq!(g.menu.id, menu_id);
    click(&mut g, &mut w, SlotRef::Result);
    assert_eq!(g.menu.result, None, "旧预览应清除");
    assert_eq!(g.inv.craft, inputs, "拒绝旧结果时原料应保留");
    empty_hands_and_bag(&g);
}

// world-recipes / 世界里的制作和结算 / 合成和自动合成（物品栏）
#[test]
fn 物品栏合成跟随世界重载() {
    craft_menu(false);
}

// world-recipes / 世界里的制作和结算 / 合成和自动合成（工作台）
#[test]
fn 工作台合成跟随世界重载() {
    craft_menu(true);
}

fn power(g: &mut Game, w: &mut Flat, on: bool) {
    let state = if on { block("redstone_block") } else { AIR };
    edit(w, &mut g.lv, |e| e.set(AT + IVec3::Z, state));
    assert!(world::reg().is(w.block(AT.x, AT.y, AT.z), "triggered", if on { "true" } else { "false" }));
}

// world-recipes / 世界里的制作和结算 / 合成和自动合成（自动合成器）
#[test]
fn 自动合成器按触发时生效的世界配方结算() {
    let packs = Packs::new();
    packs.dirt_pair("minecraft:stone");
    let (mut g, mut w) = game(&packs);
    let reg = world::reg();
    let state = reg.with(reg.with(block("crafter"), "orientation", "east_up"), "triggered", "false");
    let chest = AT + IVec3::X;
    put(&mut g, &mut w, chest, block("chest"), &[]);
    put(&mut g, &mut w, AT, state, &[st("dirt", 2), None, None, st("dirt", 2)]);
    g.open_menu(Menu::Crafter(AT), state, &mut w);
    assert_eq!(g.menu.get(&g.inv, SlotRef::Show), None, "竖放没有预览");
    let vertical = items(&g, AT).to_vec();
    power(&mut g, &mut w, true);
    ticks(&mut g, &mut w, 5);
    assert_eq!(items(&g, AT), vertical.as_slice(), "竖放触发一次不扣料");
    assert!(items(&g, chest).iter().all(Option::is_none));
    power(&mut g, &mut w, false);

    g.lv.entities.get_mut(&AT).unwrap().items.swap(1, 3);
    g.open_menu(Menu::Crafter(AT), state, &mut w);
    assert_eq!(g.menu.get(&g.inv, SlotRef::Show), st("stone", 1));
    power(&mut g, &mut w, true);
    ticks(&mut g, &mut w, 5);
    assert_eq!(items(&g, AT)[..2], [st("dirt", 1); 2]);
    assert_eq!(items(&g, chest).iter().flatten().copied().collect::<Vec<_>>(), [st("stone", 1).unwrap()]);
    // 保持供电，先走完合成动画的计划刻，再断电和触发下一份。
    ticks(&mut g, &mut w, 6);
    power(&mut g, &mut w, false);

    g.open_menu(Menu::Crafter(AT), state, &mut w);
    assert_eq!(g.menu.get(&g.inv, SlotRef::Show), st("stone", 1), "前提：第二份已经预览");
    let (inputs, outputs) = (items(&g, AT).to_vec(), items(&g, chest).to_vec());
    power(&mut g, &mut w, true);
    disable(&mut g, &mut w);
    ticks(&mut g, &mut w, 5);
    assert_eq!(items(&g, AT), inputs.as_slice(), "通电之后、结算之前停包不扣料");
    assert_eq!(items(&g, chest), outputs.as_slice(), "旧配方没有再送出一份");
    g.menu.calc(&g.inv);
    assert_eq!(g.menu.get(&g.inv, SlotRef::Show), None);
    empty_hands_and_bag(&g);
}

fn cooking(kind: &str, ingredient: &str, output: &str, count: u8, time: usize) -> Value {
    json!({"type":kind, "ingredient":ingredient, "result":{"id":output,"count":count}, "cookingtime":time})
}

fn use_on(g: &mut Game, w: &mut Flat, pos: IVec3) {
    let hit = BlockHit { pos, normal: IVec3::Y, point: pos.as_dvec3() + DVec3::new(0.5, 0.45, 0.5), inside: false };
    g.act(Action::UseItemOn { hit }, w);
}

// world-recipes / 世界里的制作和结算 / 炉子和营火
#[test]
fn 熔炉和营火分别按世界配方的炉种数量和时间结算() {
    // 高炉、烟熏炉由 vanilla_extra 登记，注册表和其他场景隔离。
    const CHILD: &str = "RMC_TEST_WORLD_COOKING";
    if std::env::var_os(CHILD).is_none() {
        let test = std::thread::current();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.name().unwrap(), "--nocapture"])
            .env(CHILD, "1")
            .output().unwrap();
        let log = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && log.contains("1 passed"), "{log}\n{}", String::from_utf8_lossy(&out.stderr));
        return;
    }
    modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
    const SMELT: usize = 4;
    const ROAST: usize = 6;
    const BURN: u16 = 8;
    let packs = Packs::new();
    packs.write("data/world_test/tags/item/raw.json", json!({"values":["minecraft:flint"]}));
    // 熔岩桶的 cooking_fuel 引用此原版提供器；测试包把燃烧时间改短。
    packs.write("data/minecraft/context_int_provider/cooking/time_lava_bucket.json", json!({
        "type":"minecraft:constant", "value":BURN
    }));
    packs.recipe("smelt", cooking("minecraft:smelting", "#world_test:raw", "minecraft:glass", 3, SMELT));
    packs.recipe("roast", cooking("minecraft:campfire_cooking", "minecraft:stick", "minecraft:brick", 2, ROAST));
    packs.recipe("blast", cooking("minecraft:blasting", "minecraft:dirt", "minecraft:stone", 2, SMELT));
    packs.recipe("smoke", cooking("minecraft:smoking", "minecraft:gravel", "minecraft:stone", 2, SMELT));
    let (mut g, mut w) = game(&packs);
    for (station, ingredient) in [("blast_furnace", "dirt"), ("smoker", "gravel")] {
        let id = st(ingredient, 1).unwrap().id;
        assert_eq!(g.cmd.engine.world_rules().cook_in(station, id), Some((st("stone", 2).unwrap(), SMELT as i32)),
            "前提：为 {station} 专门加载了 {ingredient} 配方");
    }
    let fast = [(AT - IVec3::X, "blast_furnace", "dirt"), (AT - IVec3::X * 2, "smoker", "gravel")];
    for (pos, station, ingredient) in fast {
        put(&mut g, &mut w, pos, block(station), &[st(ingredient, 1), st("coal", 1), None]);
    }
    let furnace = world::reg().with(block("furnace"), "lit", "false");
    let campfire = IVec3::new(2, 64, 0);
    let fire_state = world::reg().with(block("campfire"), "lit", "true");
    put(&mut g, &mut w, campfire, fire_state, &[]);

    put(&mut g, &mut w, AT, furnace, &[st("flint", 2), st("lava_bucket", 1), None]);
    let controls = [
        (AT + IVec3::X, [st("stick", 1), st("coal", 1), None]),
        (AT + IVec3::X * 2, [st("dirt", 1), st("coal", 1), None]),
        (AT + IVec3::X * 3, [st("gravel", 1), st("coal", 1), None]),
        (AT + IVec3::X * 4, [st("flint", 1), st("dirt", 1), None]),
    ];
    for (at, input) in &controls {
        put(&mut g, &mut w, *at, furnace, input);
    }

    g.inv.items[0] = st("flint", 2);
    use_on(&mut g, &mut w, campfire);
    assert_eq!(g.inv.items[0], st("flint", 2), "熔炉材料不能放上营火");
    assert!(items(&g, campfire).iter().all(Option::is_none));
    g.inv.items[0] = st("stick", 2);
    use_on(&mut g, &mut w, campfire);
    assert_eq!(g.inv.items[0], st("stick", 1), "营火只拿一个原料");
    assert_eq!(items(&g, campfire), &[st("stick", 1), None, None, None]);

    ticks(&mut g, &mut w, SMELT / 2 - 1);
    for (pos, _, ingredient) in fast {
        assert_eq!(items(&g, pos), &[st(ingredient, 1), None, None]);
    }
    ticks(&mut g, &mut w, 1);
    for (pos, _, _) in fast {
        assert_eq!(items(&g, pos), &[None, None, st("stone", 2)], "快速炉种的默认速度为二倍");
    }
    ticks(&mut g, &mut w, SMELT / 2 - 1);
    assert_eq!(items(&g, AT), &[st("flint", 2), st("bucket", 1), None], "只扣燃料并留下空桶，原料尚未烧完");
    assert_eq!(g.lv.entities[&AT].data[1], BURN, "熔岩桶采用当前存档覆盖的燃烧时间");
    assert!(g.drops.list.is_empty(), "营火也还没完成");
    ticks(&mut g, &mut w, 1);
    assert_eq!(items(&g, AT), &[st("flint", 1), st("bucket", 1), st("glass", 3)], "第 4 刻烧完一整份");
    for (pos, _, _) in fast {
        assert_eq!(items(&g, pos), &[None, None, st("stone", 2)]);
    }
    g.open_menu(Menu::Furnace(AT), furnace, &mut w);
    click(&mut g, &mut w, SlotRef::Box(2));
    assert_eq!(g.inv.carried, st("glass", 3), "从实际熔炉结果格拿到整份");
    assert_eq!(items(&g, AT)[2], None);

    ticks(&mut g, &mut w, ROAST - SMELT - 1);
    assert!(g.drops.list.is_empty(), "营火第 5 刻仍没有产物");
    assert_eq!(items(&g, campfire)[0], st("stick", 1));
    ticks(&mut g, &mut w, 1);
    let dropped: Vec<_> = g.drops.list.iter().map(|d| d.stack).collect();
    assert_eq!(dropped, [st("brick", 2).unwrap()], "营火第 6 刻一次烤好，无需燃料");
    assert!(items(&g, campfire).iter().all(Option::is_none));
    assert_eq!(g.inv.items[0], st("stick", 1), "只消耗上架的那一根");
    for (at, input) in controls {
        assert_eq!(items(&g, at), &input, "错误炉种或无效燃料时不扣料：{at}");
        assert_eq!(g.lv.entities[&at].data[0], 0, "对照熔炉没有点燃：{at}");
    }
}

// world-recipes / 世界里的制作和结算 / 炉子和营火
#[test]
fn 长时燃料和中途换配方() {
    let packs = Packs::new();
    packs.write("data/minecraft/context_int_provider/cooking/time_lava_bucket.json", json!({
        "type":"minecraft:constant", "value":80000
    }));
    packs.recipe("long", cooking("minecraft:smelting", "minecraft:flint", "minecraft:glass", 1, 70000));
    let (mut g, mut w) = game(&packs);
    let furnace = block("furnace");
    put(&mut g, &mut w, AT, furnace, &[st("flint", 2), st("lava_bucket", 1), None]);
    ticks(&mut g, &mut w, 2);
    assert_eq!(g.lv.entities[&AT].furnace_times(), [79999, 80000, 2, 70000]);
    g.open_menu(Menu::Furnace(AT), furnace, &mut w);
    assert_eq!(g.menu.data, [79999i32 as u16, 80000i32 as u16, 2, 70000i32 as u16]);
    packs.recipe("long", cooking("minecraft:smelting", "minecraft:flint", "minecraft:stone", 1, 1));
    run(&mut g, &mut w, "reload");
    ticks(&mut g, &mut w, 1);
    assert_eq!(g.lv.entities[&AT].furnace_times(), [79998, 80000, 3, 70000]);
    assert_eq!(items(&g, AT)[2], None);
    disable(&mut g, &mut w);
    ticks(&mut g, &mut w, 1);
    assert_eq!(g.lv.entities[&AT].furnace_times(), [79997, 80000, 3, 70000]);
    assert_eq!(items(&g, AT)[0], st("flint", 2));
}

// world-recipes / 世界里的制作和结算 / 炉子和营火
#[test]
fn 点火时才按速度提供器计算总时长() {
    let packs = Packs::new();
    packs.write("data/minecraft/context_float_provider/cooking/speed_default.json", json!({
        "type":"minecraft:constant", "value":2.0
    }));
    packs.recipe("smelt", cooking("minecraft:smelting", "minecraft:flint", "minecraft:glass", 1, 5));
    let (mut g, mut w) = game(&packs);
    put(&mut g, &mut w, AT, block("furnace"), &[st("flint", 2), st("coal", 1), None]);
    let bytes = g.lv.recipes.encode_recipes().unwrap();
    let client = sim::rules::WorldRules::decode_recipes(&bytes).unwrap();
    assert_eq!(client.nominal_time("furnace", 5), 3);
    ticks(&mut g, &mut w, 2);
    assert_eq!(g.lv.entities[&AT].furnace_times()[2..], [2, 3]);
    assert_eq!(items(&g, AT)[2], None);
    ticks(&mut g, &mut w, 1);
    assert_eq!(items(&g, AT)[2], st("glass", 1));
}

// world-recipes / 世界里的制作和结算 / 炉子和营火
#[test]
fn 燃烧时更换原料重算烧制时间() {
    let packs = Packs::new();
    packs.recipe("quick", cooking("minecraft:smelting", "minecraft:flint", "minecraft:glass", 1, 1));
    let (mut g, mut w) = game(&packs);
    put(&mut g, &mut w, AT, block("furnace"), &[st("flint", 1), st("coal", 1), None]);
    ticks(&mut g, &mut w, 1);
    assert_eq!(items(&g, AT)[2], st("glass", 1));
    let be = g.lv.entities.get_mut(&AT).unwrap();
    be.items[2] = None;
    be.items[0] = st("cobblestone", 1);
    ticks(&mut g, &mut w, 2);
    assert_eq!(g.lv.entities[&AT].furnace_times()[2..], [2, 200]);
    assert_eq!(items(&g, AT)[2], None);
    g.lv.entities.get_mut(&AT).unwrap().items[0] = st("flint", 1);
    ticks(&mut g, &mut w, 1);
    assert_eq!(items(&g, AT)[2], st("glass", 1));
}

// world-recipes / 世界里的制作和结算 / 炉子和营火
#[test]
fn 自动求值拒绝超量燃料提供器() {
    let packs = Packs::new();
    packs.write("data/minecraft/context_int_provider/cooking/time_lava_bucket.json", json!({
        "type":"minecraft:binomial", "n":1000000, "p":1.0
    }));
    let (mut g, mut w) = game(&packs);
    put(&mut g, &mut w, AT, block("furnace"), &[st("cobblestone", 1), st("lava_bucket", 1), None]);
    ticks(&mut g, &mut w, 1);
    assert_eq!(g.lv.entities[&AT].furnace_times()[0], 0);
    assert_eq!(items(&g, AT)[1], st("lava_bucket", 1));
}

// world-recipes / 世界选用的配方 / 坏配方（整表回退时点火也要沿用旧值）
#[test]
fn 超出同步上限保留原燃料提供器() {
    let packs = Packs::new();
    let fuel = |value| packs.write("data/minecraft/context_int_provider/cooking/time_lava_bucket.json",
        json!({"type":"minecraft:constant", "value":value}));
    fuel(37);
    let (mut g, mut w) = game(&packs);
    fuel(99);
    for i in 0..257 {
        packs.recipe(&format!("large_{i}"), json!({
            "type":"minecraft:crafting_shapeless", "ingredients":["minecraft:gravel"],
            "result":{"id":"minecraft:glass"}, "group":"x".repeat(32767),
        }));
    }
    run(&mut g, &mut w, "reload");
    let lava = st("lava_bucket", 1);
    assert_eq!(g.cmd.engine.world_rules().fuel(lava.unwrap().id), 37);
    put(&mut g, &mut w, AT, block("furnace"), &[st("cobblestone", 1), lava, None]);
    ticks(&mut g, &mut w, 1);
    assert_eq!(g.lv.entities[&AT].furnace_times()[1], 37);
}

fn select_cut(g: &mut Game, w: &mut Flat) {
    g.act(Action::ContainerButtonClick { container_id: g.menu.id, button_id: 0 }, w);
}

// world-recipes / 世界里的制作和结算 / 两种切石界面（切石机）
#[test]
fn 切石机拒绝重载前和停包前的选中结果() {
    let packs = Packs::new();
    let recipe = |output, count| json!({"type":"minecraft:stonecutting", "ingredient":"minecraft:dirt", "result":{"id":output, "count":count}});
    packs.recipe("cut", recipe("minecraft:stone", 3));
    let (mut g, mut w) = game(&packs);
    let state = block("stonecutter");
    put(&mut g, &mut w, AT, state, &[]);
    g.open_menu(Menu::Cutter(AT), state, &mut w);
    fill(&mut g, &mut w, 0, st("dirt", 3));
    let menu_id = g.menu.id;
    select_cut(&mut g, &mut w);
    assert_eq!(g.menu.result, st("stone", 3));
    click(&mut g, &mut w, SlotRef::Result);
    assert_eq!(g.inv.carried.take(), st("stone", 3));
    assert_eq!(g.inv.craft[0], st("dirt", 2), "一块泥土换三份产物");

    select_cut(&mut g, &mut w);
    assert_eq!(g.menu.result, st("stone", 3), "前提：原来的第 0 项已选中");
    packs.recipe("cut", recipe("minecraft:glass", 2));
    run(&mut g, &mut w, "reload");
    assert_eq!(g.menu.id, menu_id);
    click(&mut g, &mut w, SlotRef::Result);
    empty_hands_and_bag(&g);
    assert_eq!(g.inv.craft[0], st("dirt", 2), "重载后旧选择不结算");
    assert_eq!(g.menu.result, None);

    select_cut(&mut g, &mut w);
    assert_eq!(g.menu.result, st("glass", 2), "重新选中第 0 项后才预览新配方");
    click(&mut g, &mut w, SlotRef::Result);
    assert_eq!(g.inv.carried.take(), st("glass", 2));
    assert_eq!(g.inv.craft[0], st("dirt", 1));
    select_cut(&mut g, &mut w);
    assert_eq!(g.menu.result, st("glass", 2), "前提：停包前还有一份预览");

    disable(&mut g, &mut w);
    assert_eq!(g.menu.id, menu_id);
    click(&mut g, &mut w, SlotRef::Result);
    assert_eq!(g.menu.result, None, "停包后不能取走旧结果");
    assert_eq!(g.inv.craft[0], st("dirt", 1), "停包后不能扣掉原料");
    empty_hands_and_bag(&g);
}
