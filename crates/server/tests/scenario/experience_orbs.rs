//! 场景测试：经验球存档（openspec 变更 experience-orbs，specs/experience-orbs/spec.md「经验球怎么动」）。
//!
//! 走存档里那一份世界数据：`LevelData::capture` → JSON → `LevelData::restore`。

use std::collections::HashMap;

use glam::DVec3;
use server::world::save::LevelData;
use sim::level::Level;
use sim::orb::Orb;

/// 写成 JSON 再读回来，放进一个新的世界。
fn load(json: &str) -> Level {
    let data: LevelData = serde_json::from_str(json).unwrap_or_else(|e| panic!("读不出世界数据：{e}\n{json}"));
    let mut lv = Level::new(1);
    data.restore(&mut lv, &HashMap::new());
    lv
}

/// experience-orbs / 经验球怎么动 / 存和读
#[test]
fn orb_survives_save_and_load() {
    let mut lv = Level::new(1);
    // 坐标和速度取二进制里能精确表示的数
    let mut o = Orb::new(DVec3::new(1.5, 70.25, -3.5), DVec3::new(0.125, -0.25, 0.0625), 17);
    (o.count, o.age, o.health) = (3, 1200, 4);
    lv.orbs.push(o.clone());
    let json = serde_json::to_string(&LevelData::capture(&lv, None)).expect("写不出世界数据");

    let back = load(&json);
    assert_eq!(back.orbs.len(), 1, "应读回一个球：{json}");
    let b = &back.orbs[0];
    assert_eq!((b.pos, b.delta), (o.pos, o.delta), "位置、速度");
    assert_eq!((b.value, b.count, b.age, b.health), (17, 3, 1200, 4), "点数、个数、年龄、血");
}

/// experience-orbs / 经验球怎么动 / 存和读（没有经验球数据的旧存档照样能读）
#[test]
fn save_without_orbs_still_loads() {
    let lv = load(r#"{"time":5}"#);
    assert_eq!(lv.time, 5, "别的数据照常读");
    assert!(lv.orbs.is_empty());
}

#[test]
fn bad_values_do_not_create_invisible_orbs() {
    let lv = load(r#"{"orbs":[{"Value":3},{"Value":0},{"Value":-1},{"Value":32768},{"Value":7}]}"#);
    assert_eq!(lv.orbs.iter().map(|o| o.value).collect::<Vec<_>>(), [3, 7]);
}

#[test]
fn bad_death_flag_keeps_inventory_and_progress() {
    use server::world::save::PlayerData;
    let mut g = fresh_game();
    g.inv.items[0] = Stack::named("diamond", 2);
    g.player.give_xp(23);
    let mut player = serde_json::to_value(PlayerData::capture(&g.player, &g.inv)).unwrap();
    for value in [serde_json::json!([]), serde_json::json!("坏"), serde_json::Value::Null] {
        player["death_dropped"] = value;
        let data: PlayerData = serde_json::from_value(player.clone()).unwrap();
        let mut back = fresh_game();
        data.restore_vitals(&mut back.player);
        assert!(data.restore(&mut back.inv).is_empty());
        assert_eq!(back.player.xp.total, 23);
        assert_eq!(back.inv.items[0], g.inv.items[0]);
        assert!(!back.inv.death_dropped);
    }
}

#[test]
fn pickup_and_immediate_save_keep_overflow_and_death_drops_once() {
    use server::world::save::{PlayerData, WorldData};
    use sim::hooks::{Cmd, Env, ModDef, PickupXp, Prio, Registrar, build};
    fn reward(r: &mut Registrar) {
        r.on::<PickupXp>(Prio::Normal, |_, ctx| ctx.cmd(Cmd::Give(Stack::named("diamond", 2).unwrap())));
    }
    fn lethal(r: &mut Registrar) {
        r.on::<PickupXp>(Prio::Normal, |_, ctx| ctx.cmd(Cmd::Damage(1000.0)));
    }
    for dies in [false, true] {
        let (mut g, mut w) = (fresh_game(), Flat::default());
        let m = ModDef { id: "rmc_test_xp", deps: &[], init: if dies { lethal } else { reward } };
        g.lv.set_hooks(Arc::new(build(&[&m], &Env::default()).unwrap()));
        g.inv.items.fill(Stack::named("stone", 64));
        let slots = g.inv.items.len();
        g.lv.add_orb(Orb::new(g.player.pos, DVec3::ZERO, 7));
        g.tick(&mut w, &mut NoHost::default());
        assert_eq!(g.player.alive(), !dies);
        assert_eq!(g.inv.items.iter().flatten().count(), if dies { 0 } else { slots });
        for _ in 0..2 {
            g.settle_pending_xp(&w);
            g.settle_pending_drops();
            let player = PlayerData::capture(&g.player, &g.inv);
            let snapshot = WorldData::capture("rmc-test-orbs", 1, 0.0, player, &g.drops, LevelData::capture(&g.lv, None), &g.mobs);
            let data: WorldData = serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
            let mut back = fresh_game();
            data.restore_drops(&mut back.drops);
            assert_eq!(back.drops.list.len(), if dies { slots } else { 1 });
            for d in &back.drops.list {
                assert_eq!((d.stack.name(), d.stack.count), if dies { ("stone", 64) } else { ("diamond", 2) });
            }
        }
    }
}

#[test]
fn frozen_command_kill_uses_current_rule_and_survives_save() {
    use sim::gamerules::Rule;
    for drops in [true, false] {
        let (mut g, mut w) = (fresh_game(), Flat::default());
        let frozen = g.execute("tick freeze", PermissionLevel::Admins, &mut w);
        assert!(frozen.error.is_none(), "{:?}", frozen.error);
        let mob = g.mobs.spawn(sim::mob::Kind::Cow, DVec3::new(5.5, 64.0, 0.5), false, false);
        let i = g.mobs.find(mob).unwrap();
        assert!(g.mobs.hurt_from(&game::access::Sight(&w), i, 1.0, sim::vitals::Cause::PlayerAttack, g.id, None, 0.0));
        g.mobs.world.drops = !drops;
        assert!(g.lv.game_rules.set(Rule::MOB_DROPS, i32::from(drops)));
        let killed = g.execute("kill @e[type=minecraft:cow]", PermissionLevel::Gamemasters, &mut w);
        assert!(killed.error.is_none(), "{:?}", killed.error);
        assert!(!g.mobs.get(mob).unwrap().alive());
        g.settle_pending_xp(&w);
        let points = |lv: &Level| lv.orbs.iter().map(|o| o.count * o.value).sum::<i32>();
        let n = points(&g.lv);
        assert!(if drops { (1..=3).contains(&n) } else { n == 0 }, "掉落 {drops}，给了 {n}");
        g.settle_pending_xp(&w);
        let back = load(&serde_json::to_string(&LevelData::capture(&g.lv, None)).unwrap());
        assert_eq!(points(&back), n);
    }
}

#[test]
fn reconnect_before_respawn_pays_once() {
    use server::world::save::PlayerData;
    let at = DVec3::new(0.5, 64.0, 0.5);
    let mut g = Game::new(at, GameMode::Survival);
    let w = Flat::default();
    g.player.xp.level = 10;
    g.player.hurt(sim::vitals::Cause::Cactus, 1000.0);
    assert!(!g.player.alive());
    game::bus::settle_death(&mut g.player, &mut g.inv, &w, &mut g.lv);
    for _ in 0..2 {
        let player = serde_json::to_string(&PlayerData::capture(&g.player, &g.inv)).unwrap();
        let world = serde_json::to_string(&LevelData::capture(&g.lv, None)).unwrap();
        let data: PlayerData = serde_json::from_str(&player).unwrap();
        g = Game::new(at, GameMode::Survival);
        g.lv = load(&world);
        data.restore_vitals(&mut g.player);
        assert!(data.restore(&mut g.inv).is_empty());
        assert!(!g.player.alive());
        game::bus::settle_death(&mut g.player, &mut g.inv, &w, &mut g.lv);
        assert_eq!(g.lv.orbs.iter().map(|o| o.count * o.value).sum::<i32>(), 70);
    }
}

// ---------------- 熔炉给经验 ----------------

use game::access::EditWorld;
use game::menu::{ContainerInput, SlotRef};
use game::{Action, Game, NoHost};
use glam::IVec3;
use sim::Blocks;
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::level::{BlockEntity, kind, slot_count};
use sim::player::GameMode;
use sim::uses::Menu;
use std::sync::Arc;
use world::{AIR, BlockId, STONE};

/// y < 64 是石头，改过的格子记在表里。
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
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

const AT: IVec3 = IVec3::new(0, 64, 2);
const IRON: &str = "minecraft:iron_ingot_from_smelting_raw_iron";

fn fresh_game() -> Game {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.player.on_ground = true;
    g.spawned = true;
    g.inv = Default::default();
    g.time.speed = 1.0;
    g.time.paused = false;
    assert!(g.lv.game_rules.set(sim::gamerules::Rule::SPAWN_MOBS, 0));
    g.open_own();
    g
}

/// 熔炉里真的烧好 3 个铁锭。
fn smelted() -> (Game, Flat) {
    let (mut g, mut w) = (fresh_game(), Flat::default());
    let id = world::id_of("furnace").expect("应有熔炉");
    w.apply(&[(AT.to_array(), id)]);
    let mut items = vec![Stack::named("raw_iron", 3), Stack::named("coal", 1)];
    items.resize(slot_count(id), None);
    g.lv.restore(AT, kind(id), BlockEntity { items, ..Default::default() });
    for _ in 0..650 {
        g.tick(&mut w, &mut NoHost::default());
    }
    assert_eq!(g.lv.entities[&AT].items[2], Stack::named("iron_ingot", 3), "前提：烧好了");
    (g, w)
}

/// 世界数据写成的 JSON。
fn saved(g: &Game) -> serde_json::Value {
    serde_json::to_value(LevelData::capture(&g.lv, None)).expect("写不出世界数据")
}

/// 读进一局新的；方块改动只有熔炉那一格。
fn reload(json: serde_json::Value, furnace: BlockId) -> (Game, Flat) {
    let data: LevelData = serde_json::from_str(&json.to_string()).unwrap_or_else(|e| panic!("读不出世界数据：{e}\n{json}"));
    let (mut g, mut w) = (fresh_game(), Flat::default());
    w.apply(&[(AT.to_array(), furnace)]);
    let column = HashMap::from([(world::height::cell(AT.x, AT.y, AT.z), furnace)]);
    data.restore(&mut g.lv, &HashMap::from([((AT.x >> 4, AT.z >> 4), Arc::new(column))]));
    (g, w)
}

/// 打开熔炉、点一下成品格，返回给了多少经验（进了玩家的加上还在球里的）。
fn take(g: &mut Game, w: &mut Flat) -> i32 {
    let id = w.block(AT.x, AT.y, AT.z);
    g.open_menu(Menu::Furnace(AT), id, w);
    let slot_num = g.menu.slots.iter().position(|&s| s == SlotRef::Box(2)).expect("应有成品格") as i16;
    let container_id = g.menu.id;
    g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input: ContainerInput::Pickup }, w);
    assert_eq!(g.inv.carried, Stack::named("iron_ingot", 3), "前提：拿走了");
    g.player.xp.total + g.lv.orbs.iter().map(|o| o.value * o.count).sum::<i32>()
}

/// experience-orbs / 熔炉给经验 / 存和读
#[test]
fn furnace_record_survives_save_and_load() {
    let (g, w) = smelted();
    let furnace = w.block(AT.x, AT.y, AT.z);
    let (mut g, mut w) = reload(saved(&g), furnace);

    let line = format!("data get block {} {} {} RecipesUsed.\"{IRON}\"", AT.x, AT.y, AT.z);
    let o = g.execute(&line, PermissionLevel::Gamemasters, &mut w);
    assert!(o.error.is_none(), "{line}：{:?}", o.error);
    assert_eq!(o.results, [(true, 3)], "{line}");

    let n = take(&mut g, &mut w);
    assert!(n == 2 || n == 3, "3 × 0.7：{n}");
    assert!(g.lv.entities[&AT].used.is_empty(), "给过就清空");
}

#[test]
fn furnace_bad_recipe_counts_do_not_break_world() {
    let (g, w) = smelted();
    for bad in [serde_json::json!([]), serde_json::json!({(IRON): "坏"}), serde_json::json!({(IRON): 2147483648_i64})] {
        let mut json = saved(&g);
        json["blocks"][0]["RecipesUsed"] = bad;
        let (g, _) = reload(json, w.block(AT.x, AT.y, AT.z));
        assert_eq!(g.lv.entities[&AT].items[2], Stack::named("iron_ingot", 3));
        assert!(g.lv.entities[&AT].used.is_empty());
    }
}

#[test]
fn keep_valid_counts_beside_bad_recipe() {
    let (g, w) = smelted();
    let mut json = saved(&g);
    json["blocks"][0]["RecipesUsed"] = serde_json::json!({(IRON): 3, "custom:unknown": 4, "custom:bad": "坏"});
    let (g, _) = reload(json, w.block(AT.x, AT.y, AT.z));
    let back = saved(&g);
    assert_eq!(back["blocks"][0]["RecipesUsed"], serde_json::json!({(IRON): 3, "custom:unknown": 4}));
}

#[test]
fn replace_furnace_skips_xp() {
    let (mut g, mut w) = smelted();
    let line = format!("setblock {} {} {} stone replace", AT.x, AT.y, AT.z);
    let o = g.execute(&line, PermissionLevel::Gamemasters, &mut w);
    assert!(o.error.is_none(), "{:?}", o.error);
    assert_eq!(w.block(AT.x, AT.y, AT.z), STONE);
    assert!(g.lv.orbs.is_empty());
}

#[test]
fn furnace_only_recipe_counts_survive() {
    let (mut g, w) = smelted();
    let b = g.lv.entities.get_mut(&AT).unwrap();
    b.items.fill(None);
    b.data.fill(0);
    assert_eq!(b.used.len(), 1);
    let (g, _) = reload(saved(&g), w.block(AT.x, AT.y, AT.z));
    assert_eq!(g.lv.entities[&AT].used, [(IRON.to_owned(), 3)]);
}

/// experience-orbs / 熔炉给经验 / 存和读（没有 `RecipesUsed` 字段的旧存档照样能读，炉里的东西还在）
#[test]
fn furnace_save_without_recipes_used_still_loads() {
    let (g, w) = smelted();
    let furnace = w.block(AT.x, AT.y, AT.z);
    let mut json = saved(&g);
    let block = json["blocks"][0].as_object_mut().expect("应存了熔炉");
    assert!(block.remove("RecipesUsed").is_some(), "前提：新存档里有这个字段，去掉就是旧存档的样子");

    let (mut g, mut w) = reload(json, furnace);
    assert_eq!(g.lv.entities[&AT].items[2], Stack::named("iron_ingot", 3), "炉里的东西还在");
    assert!(g.lv.entities[&AT].used.is_empty());
    assert_eq!(take(&mut g, &mut w), 0, "没有记录就不给");
}
