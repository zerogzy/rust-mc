//! 场景测试：精妙背包（openspec 变更 sophisticatedbackpacks-mod，`specs/sophisticatedbackpacks/spec.md`）。
//! 背包界面的三条是从 `crates/game/tests/scenario/menu_actions.rs` 搬来的。

use crate::testkit::{Rig, game, own, st};
use game::{Action, Game, NoHost, PlayerAct, Someone};
use glam::{DVec3, IVec3};
use sim::commands::Me;
use sim::hooks::PayloadTarget;
use sim::player::{GameMode, Player};
use sophisticatedbackpacks::defs::{NS, TIERS, UPGRADES, short};
use sophisticatedbackpacks::menu::{Button, Cell, PackAct, Setting, TARGET_MAX};
use sophisticatedbackpacks::net::{Ask, Tell};
use sophisticatedbackpacks::packs::{Saved, Store, colors, num, with_colors};
use world::blocks::reg;

const RED: u32 = 0xB02E26;
const YELLOW: u32 = 0xFED83D;

/// 站着的那块石头。
const FLOOR: IVec3 = IVec3::new(1, 63, 1);

// world-recipes / 世界里的制作和结算 / 两种切石界面（精妙背包切石升级）
#[test]
fn 背包切石拒绝同序号替换和停包后的旧结果() {
    let packs = modtest::RulesDir::new();
    for (pack, recipe, output, count) in [
        ("a-first", "first_cut", "minecraft:stone", 3),
        ("b-next", "next_cut", "minecraft:glass", 2),
    ] {
        let dir = packs.path().join(pack);
        let recipes = dir.join("data/world_test/recipe");
        std::fs::create_dir_all(&recipes).expect("创建数据包的配方目录");
        std::fs::write(
            dir.join("pack.mcmeta"),
            r#"{"pack":{"description":"背包切石场景","min_format":107,"max_format":107}}"#,
        )
        .expect("写入数据包元数据");
        let data = serde_json::json!({
            "type": "minecraft:stonecutting",
            "ingredient": "minecraft:dirt",
            "result": {"id": output, "count": count},
        });
        std::fs::write(recipes.join(format!("{recipe}.json")), data.to_string()).expect("写入切石配方");
    }

    let mut r = Rig::new(GameMode::Survival);
    r.g.cmd.engine = sim::commands::Commands::new(Some(packs.path().to_path_buf()), &r.hooks);
    let run = |r: &mut Rig, line: &str| {
        let outcome = r.g.execute(line, sim::hooks::command::PermissionLevel::Gamemasters, &mut r.w);
        assert!(outcome.error.is_none(), "{line} 报错：{:?}", outcome.error);
        assert!(outcome.results.iter().any(|&(ok, _)| ok), "{line} 未成功：{:?}", outcome.feedback);
    };
    run(&mut r, "reload");
    let dirt = st("dirt", 1).unwrap().id;
    let stone = st("stone", 3).unwrap();
    let glass = st("glass", 2).unwrap();
    let cuts = |r: &Rig| r.g.cmd.engine.world_rules().cut(dirt).to_vec();
    assert_eq!(cuts(&r), [stone.clone(), glass.clone()], "前提：两条不同配方按包顺序排列");

    let pack = r.pack("backpack", &["stonecutter_upgrade"]);
    act(&mut r, PackAct::Tab(1));
    r.g.inv.items[1] = st("dirt", 3);
    act(&mut r, PackAct::Click(Cell::Inv(1), false));
    act(&mut r, PackAct::Click(Cell::Real(0), false));
    let state = |r: &mut Rig| {
        let store = r.store();
        let lv = store.lock();
        let tab = sophisticatedbackpacks::menu::open_tab(&lv, pack).expect("切石升级页仍开着");
        let upgrade = &lv.upgrades[tab.u];
        (upgrade.slots[0].clone(), upgrade.num(num::RECIPE))
    };
    let select_first = |r: &mut Rig, count, revision| {
        r.send(Ask::Act { seq: 1, revision, act: PackAct::Recipe(1) });
        assert_eq!(state(r), (st("dirt", count), 1), "前提：第 1 项已选中，原料仍在输入格");
        assert_eq!(r.g.inv.carried, None, "前提：光标为空，可以取成品");
    };
    let take = PackAct::Click(Cell::Result, false);

    select_first(&mut r, 3, 0);
    act(&mut r, take.clone());
    assert_eq!(r.g.inv.carried, Some(stone), "旧配方一次给三块石头");
    assert_eq!(state(&mut r).0, st("dirt", 2), "首次取出只扣一块泥土");
    act(&mut r, PackAct::Click(Cell::Inv(1), false));

    select_first(&mut r, 2, 0);
    act(&mut r, PackAct::Tab(0));
    run(&mut r, r#"datapack disable "file/a-first""#);
    act(&mut r, PackAct::Tab(1));
    assert_eq!(state(&mut r), (st("dirt", 2), 0), "收起的切石升级也应清空旧序号");
    assert_eq!(cuts(&r), [glass.clone()], "前提：另一条配方现在占用第 1 项");
    let inventory = r.g.inv.items.clone();
    act(&mut r, take.clone());
    assert_eq!(r.g.inv.carried, None, "旧选择既不能取石头，也不能误取玻璃");
    assert_eq!(r.g.inv.items, inventory);
    assert_eq!(state(&mut r).0, st("dirt", 2), "同序号换配方后，旧操作不扣料");

    act(&mut r, PackAct::Recipe(1));
    assert_eq!(state(&mut r), (st("dirt", 2), 0), "迟到的旧选项不能误选玻璃");
    select_first(&mut r, 2, 1);
    r.send(Ask::Act { seq: 1, revision: 1, act: take.clone() });
    assert_eq!(r.g.inv.carried, Some(glass), "重新选中后一次给两块玻璃");
    assert_eq!(state(&mut r).0, st("dirt", 1), "新配方也只扣一块泥土");
    r.send(Ask::Act { seq: 1, revision: 1, act: PackAct::Click(Cell::Inv(2), false) });

    select_first(&mut r, 1, 1);
    run(&mut r, r#"datapack disable "file/b-next""#);
    assert!(cuts(&r).is_empty(), "前提：停用最后一个包后没有泥土切石配方");
    let inventory = r.g.inv.items.clone();
    r.send(Ask::Act { seq: 1, revision: 1, act: take });
    assert_eq!(r.g.inv.carried, None, "停包前选中的成品不能取出");
    assert_eq!(r.g.inv.items, inventory);
    assert_eq!(state(&mut r).0, st("dirt", 1), "停包后取旧结果不扣料");

    run(&mut r, r#"datapack enable "file/a-first""#);
    select_first(&mut r, 1, 3);
    let card = PackAct::Click(Cell::Up(0), false);
    r.send(Ask::Act { seq: 1, revision: 3, act: card.clone() });
    assert!(r.g.inv.carried.is_some());
    run(&mut r, "reload");
    r.send(Ask::Act { seq: 1, revision: 4, act: card });
    assert_eq!(r.g.inv.carried, None);
    r.send(Ask::Act { seq: 1, revision: 4, act: PackAct::Tab(1) });
    assert_eq!(state(&mut r), (st("dirt", 1), 0), "拆下再装的卡不能沿用上次的序号");
}

fn act(r: &mut Rig, a: PackAct) -> Vec<Tell> {
    r.send(Ask::Act { seq: 1, revision: 0, act: a })
}

// sophisticatedbackpacks / 精妙背包是可选的模组 / 没装
#[test]
fn off_by_default() {
    assert!(modlist::optional("sophisticatedbackpacks"));
    assert!(modlist::selected(None).unwrap().iter().all(|m| m.id != "sophisticatedbackpacks"));
    // 注册表一个进程只有一份，别的测试要装上它，所以换个进程查
    const CHILD: &str = "RMC_TEST_BACKPACKS_OFF";
    if std::env::var_os(CHILD).is_some() {
        modtest::install_test_mods();
        for n in ["backpack", "sophisticatedbackpacks:backpack", "pickup_upgrade", "sophisticatedbackpacks:pickup_upgrade"] {
            assert!(reg().item(n).is_none() && reg().default_of(n).is_none(), "不该有 {n}");
        }
        println!("{CHILD}-DONE");
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["backpacks::off_by_default", "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("起不了子进程");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.contains(&format!("{CHILD}-DONE")), "{text}\n{}", String::from_utf8_lossy(&out.stderr));
}

/// 合成升级里修东西（`RepairItemRecipe`）：诅咒留着，别的附魔没有。附魔是服务端这个世界的。
#[test]
fn 合成升级修理只留诅咒() {
    use sim::commands::nbt::{Compound, Tag};
    use sim::enchantment::{CURSE, ENCHANTMENTS, read};
    let mut r = Rig::new(GameMode::Survival);
    let dir = std::env::temp_dir().join(format!("rmc-test-backpack-curse-{}", std::process::id()));
    let write = |path: &str, text: &str| {
        let file = dir.join("test").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).expect("建不了目录");
        std::fs::write(file, text).expect("写不了文件");
    };
    write("pack.mcmeta", r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#);
    let json = r#"{"description":"x","supported_items":["minecraft:iron_sword"],"weight":1,"max_level":1,"anvil_cost":1,"slots":["any"],
        "min_cost":{"base":1,"per_level_above_first":0},"max_cost":{"base":2,"per_level_above_first":0}}"#;
    write("data/t/enchantment/bad.json", json);
    write("data/minecraft/tags/enchantment/curse.json", r#"{"values":["t:bad"]}"#);
    let engine = sim::commands::Commands::new(Some(dir.clone()), &r.hooks);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(engine.failed().is_empty(), "前提：都写得对：{:?}", engine.failed());
    r.g.cmd.engine = engine;
    let i = r.pack("backpack", &["crafting_upgrade"]);
    act(&mut r, PackAct::Tab(1));
    assert!(r.g.lv.enchantments.has_tag(CURSE, "t:bad"), "前提：世界知道哪个是诅咒");
    let list = Compound::from([("t:bad".to_string(), Tag::Int(1)), ("t:good".to_string(), Tag::Int(3))]);
    let comps = sim::components::Comps::new([(ENCHANTMENTS.to_string(), Some(Tag::Compound(list)))].into());
    let sword = st("iron_sword", 1).expect("前提：有铁剑");
    {
        let store = r.store();
        let mut lv = store.lock();
        let u = sophisticatedbackpacks::packs::upgrade_index(lv.backpacks[i].upgrades[0].unwrap().tag).expect("前提：装着合成升级");
        lv.upgrades[u].slots[0] = Some(sim::item::Stack { comps, damage: 200, ..sword });
        lv.upgrades[u].slots[1] = Some(sim::item::Stack { damage: 200, ..sword });
    }
    act(&mut r, PackAct::Click(Cell::Result, false));
    let out = r.g.inv.carried.expect("修得出来");
    assert_eq!((out.name(), read(&out, ENCHANTMENTS)), ("iron_sword", vec![("t:bad".to_string(), 1)]));
}

// sophisticatedbackpacks / 精妙背包是可选的模组 / 装上
#[test]
fn all_items_and_recipes() {
    for (n, slots, ups) in TIERS {
        let mut s = own(n).unwrap();
        let store = Store::default();
        let mut lv = store.lock();
        let i = lv.pack_of(&mut s).unwrap();
        assert_eq!((lv.backpacks[i].items.len(), lv.backpacks[i].upgrades.len()), (slots as usize, ups as usize), "{n}");
        assert!(reg().default_of(&format!("{NS}{n}")).is_some(), "{n} 是方块");
    }
    assert_eq!(UPGRADES.len(), 48);
    assert!(UPGRADES.iter().all(|(n, _)| own(n).is_some()));
    // 每件都有配方
    let made: std::collections::BTreeSet<&str> = sophisticatedbackpacks::RESOURCES
        .iter()
        .filter(|(p, _)| p.contains("/recipe/"))
        .map(|(p, _)| p.rsplit('/').next().unwrap().trim_end_matches(".json"))
        .collect();
    let without: Vec<&str> = TIERS.iter().map(|t| t.0).chain(UPGRADES.iter().map(|u| u.0)).filter(|n| !made.contains(n)).collect();
    assert!(without.is_empty(), "没有配方：{without:?}");
    let (iron, string) = (st("iron_ingot", 1), st("string", 1));
    let leather = st("leather", 1);
    let grid = [string.clone(), iron.clone(), string.clone(), iron.clone(), leather, iron.clone(), string.clone(), iron, string];
    assert_eq!(sim::rules::rules().craft(&grid, 3).map(|s| s.id), own("upgrade_base").map(|s| s.id));
}

// sophisticatedbackpacks / 内容跟着背包走 / 存下再读
#[test]
fn saved_and_loaded() {
    let store = Store::default();
    let s = {
        let mut lv = store.lock();
        let mut s = with_colors(own("backpack").unwrap(), [RED, YELLOW]);
        let i = lv.pack_of(&mut s).unwrap();
        let mut card = own("stack_upgrade_tier_4").unwrap();
        lv.upgrade_of(&mut card);
        lv.backpacks[i].upgrades[0] = Some(card);
        assert_eq!(lv.backpacks[i].insert(st("stone", 1).unwrap(), 1000), 0);
        assert_eq!(lv.backpacks[i].items[0].clone().unwrap().1, 1000, "前提：都在一格里");
        s
    };
    let back: Store = modapi::serde_json::from_str(&modapi::serde_json::to_string(&store).unwrap()).unwrap();
    let item: Saved = modapi::serde_json::from_str(&modapi::serde_json::to_string(&Saved(s.clone())).unwrap()).unwrap();
    assert_eq!((item.0.clone(), colors(&item.0)), (s, [RED, YELLOW]));
    let lv = back.lock();
    let p = lv.backpack(&item.0).expect("还是那个背包");
    assert_eq!(p.items[0].clone().map(|(s, n)| (s.name(), n)), Some(("stone", 1000)));
    assert_eq!(p.upgrades[0].clone().map(|s| short(s.id)), Some("stack_upgrade_tier_4"));
}

// sophisticatedbackpacks / 内容跟着背包走 / 放下再收回
#[test]
fn put_down_and_pick_up() {
    let mut r = Rig::new(GameMode::Survival);
    let i = r.put("iron_backpack", &[]);
    r.store().lock().backpacks[i].insert(st("diamond", 1).unwrap(), 7);
    let held = r.g.inv.items[0].clone();
    r.use_on(FLOOR, held.clone(), true);
    let up = FLOOR + IVec3::Y;
    assert_eq!((world::blocks::reg().block(r.block(up)).name, r.g.inv.items[0].clone()), ("sophisticatedbackpacks:iron_backpack", None), "放下了");
    assert_eq!(r.g.lv.entities[&up].items[0], held);
    r.use_on(up, None, true);
    assert_eq!((r.block(up), r.g.inv.items[0].clone()), (world::AIR, held), "收回来了");
    assert_eq!(r.store().lock().backpacks[i].count(&st("diamond", 1).unwrap()), 7);
}

// sophisticatedbackpacks / 内容跟着背包走：不潜行右键地上的是打开，走远了界面关掉
#[test]
fn open_the_placed_one() {
    let mut r = Rig::new(GameMode::Survival);
    r.put("backpack", &[]);
    let held = r.g.inv.items[0].clone();
    r.use_on(FLOOR, held, true);
    r.tick();
    r.use_on(FLOOR + IVec3::Y, None, false);
    let t = r.tick();
    assert!(t.iter().any(|t| matches!(t, Tell::Open(_))), "{t:?}");
    r.g.player.pos = DVec3::new(20.5, 64.0, 0.5);
    let t = r.tick();
    assert!(t.contains(&Tell::Close), "{t:?}");
}

// mod-recipes / 产物接着用原料的内容 / 升一档内容还在，sophisticatedbackpacks / 内容跟着背包走 / 升级配方带着内容
#[test]
fn next_tier_keeps_everything() {
    let mut old = with_colors(own("backpack").unwrap(), [RED, YELLOW]);
    let store = Store::default();
    let i = store.lock().pack_of(&mut old).unwrap();
    old.title = sim::item::Name::new("七");
    let c = st("copper_ingot", 1);
    let made = sim::rules::rules().craft(&[c.clone(), c.clone(), c.clone(), c.clone(), Some(old.clone()), c.clone(), c.clone(), c.clone(), c], 3).expect("合得出铜背包");
    assert_eq!(made.id, own("copper_backpack").unwrap().id);
    assert_eq!((made.title.clone(), colors(&made), made.tag), (old.title, [RED, YELLOW], old.tag));
    assert_eq!(made.title.as_str(), "七");
    assert_eq!(store.lock().pack_of(&mut { made }), Some(i), "还是同一份内容");
}

// mod-recipes / 产物接着用原料的内容 / 配方表里没有的摆法
#[test]
fn dye_on_both_sides() {
    const BLUE: u32 = 0x3C44AA;
    let mut grid = [const { None }; 9];
    (grid[3], grid[4], grid[5]) = (st("red_dye", 1), own("backpack"), st("blue_dye", 1));
    let made = sim::rules::rules().craft(&grid, 3).expect("染得上");
    assert_eq!((made.id, colors(&made)), (own("backpack").unwrap().id, [RED, BLUE]));
    // 混进别的东西就不行
    grid[0] = st("stone", 1);
    assert_eq!(sim::rules::rules().craft(&grid, 3), None);
}

// sophisticatedbackpacks / 升级卡干活 / 捡进背包
#[test]
fn pickup_goes_into_the_pack() {
    let mut r = Rig::new(GameMode::Survival);
    // 名单默认是「不许」的，改成「只许」石头
    let i = r.put("backpack", &["pickup_upgrade"]);
    {
        let store = r.store();
        let f = &mut store.lock().upgrades[0].filter;
        (f.allow, f.items[0]) = (true, st("stone", 1));
    }
    r.send(Ask::Open);
    r.g.drops.spawn_item(r.g.player.pos, DVec3::ZERO, st("stone", 64).unwrap(), 0);
    (0..5).for_each(|_| drop(r.tick()));
    assert_eq!(r.store().lock().backpacks[i].count(&st("stone", 1).unwrap()), 64);
    assert!(r.g.inv.items[1..].iter().all(|s| s.is_none()) && r.g.drops.list.is_empty());
    // 不在名单里的照旧进物品栏
    r.g.drops.spawn_item(r.g.player.pos, DVec3::ZERO, st("dirt", 3).unwrap(), 0);
    (0..5).for_each(|_| drop(r.tick()));
    assert!(r.g.inv.items.contains(&st("dirt", 3)));
}

// sophisticatedbackpacks / 升级卡干活 / 挖之前换工具
#[test]
fn tool_swapped_before_digging() {
    let mut r = Rig::new(GameMode::Survival);
    let i = r.put("backpack", &["advanced_tool_swapper_upgrade"]);
    r.store().lock().backpacks[i].insert(st("iron_pickaxe", 1).unwrap(), 1);
    r.g.inv.items[1] = st("iron_sword", 1);
    r.g.inv.selected = 1;
    r.send(Ask::Open);
    act(&mut r, PackAct::Close);
    let hit = PlayerAct::StartDestroyBlock;
    r.g.act(Action::PlayerAction { action: hit, pos: FLOOR, direction: IVec3::Y }, &mut r.w);
    assert_eq!(r.g.inv.items[1].clone().map(|s| s.name()), Some("iron_pickaxe"));
    assert_eq!(r.store().lock().backpacks[i].count(&st("iron_sword", 1).unwrap()), 1, "剑进了背包");
}

/// 把 `b` 放进来，返回他的编号。
fn join(r: &mut Rig, name: &str, uuid: u128, pos: DVec3) -> u32 {
    let mut s = Someone::new(Me::new(name, uuid), GameMode::Survival);
    s.player = Player::new(pos, GameMode::Survival);
    s.player.on_ground = true;
    s.spawned = true;
    s.inv = Default::default();
    r.g.join(s)
}

fn round(r: &mut Rig) -> Vec<(PayloadTarget, Tell)> {
    r.g.tick_all(&mut r.w, &mut [] as &mut [(u32, NoHost)]);
    r.tells()
}

// sophisticatedbackpacks / 联机时也能用 / 联机点格子
#[test]
fn clicks_over_the_network() {
    let mut r = Rig::new(GameMode::Survival);
    r.g.set_me(Me::new("甲", 1));
    let yi = join(&mut r, "乙", 2, DVec3::new(3.5, 64.0, 0.5));
    r.g.as_player(yi, |g| (g.inv.items[0], g.inv.items[1]) = (own("backpack"), st("stone", 64)));
    round(&mut r);
    r.remote(yi, "乙", Ask::Open);
    let to_yi = |t: &[(PayloadTarget, Tell)]| t.iter().filter(|t| t.0 == PayloadTarget::Player("乙".into())).map(|t| t.1.clone()).collect::<Vec<_>>();
    let t = to_yi(&r.tells());
    let Some(Tell::Open(v)) = t.iter().find(|t| matches!(t, Tell::Open(_))) else { panic!("乙的界面应打开：{t:?}") };
    let pack = v.pack;
    let (_, slots, _) = v.unpack().expect("解得开");
    assert_eq!(slots[1], st("stone", 64), "带着他的物品栏");

    r.remote(yi, "乙", Ask::Act { revision: 0, seq: 1, act: PackAct::Click(Cell::Inv(1), false) });
    r.remote(yi, "乙", Ask::Act { revision: 0, seq: 2, act: PackAct::Click(Cell::Pack(0), false) });
    let t = to_yi(&round(&mut r));
    let Some(Tell::View { seq: 2, view }) = t.last() else { panic!("应告诉他算到了第 2 件：{t:?}") };
    let (lv, slots, carried) = view.unpack().unwrap();
    assert_eq!((slots[1].clone(), carried), (None, None));
    assert_eq!(lv.backpacks[pack].items[0].clone().map(|(s, n)| (s.name(), n)), Some(("stone", 64)));
    r.remote(yi, "乙", Ask::Act { revision: 0, seq: 3, act: PackAct::Close });
    assert_eq!(r.store().lock().backpacks[pack].count(&st("stone", 1).unwrap()), 64, "服务器上也是");
    // 关上以后再发来的不算
    r.remote(yi, "乙", Ask::Act { revision: 0, seq: 4, act: PackAct::Click(Cell::Pack(0), false) });
    assert_eq!(r.store().lock().backpacks[pack].count(&st("stone", 1).unwrap()), 64);
}

// sophisticatedbackpacks / 联机时也能用 / 样子发给别人（颜色跟着物品走，储罐由这条消息带）
#[test]
fn looks_reach_everyone() {
    let mut r = Rig::new(GameMode::Survival);
    r.g.set_me(Me::new("甲", 1));
    let i = r.put("backpack", &["tank_upgrade"]);
    round(&mut r);
    {
        let store = r.store();
        let mut lv = store.lock();
        lv.upgrades[0].text = "water".into();
        let n = lv.tank_capacity(i) / 10 * 3;
        lv.upgrades[0].set_num(num::TANK, n);
        lv.refresh_look(i);
    }
    r.g.inv.items[0] = r.g.inv.items[0].clone().map(|s| with_colors(s, [RED, YELLOW]));
    r.ask.send_to_server(Ask::Open);
    let t = round(&mut r);
    let look = t.iter().find_map(|(to, t)| match t {
        Tell::Looks { looks, .. } if *to == PayloadTarget::All => looks.iter().find(|l| l.0 == i as u32).map(|l| l.1.clone()),
        _ => None,
    });
    assert_eq!(look.map(|l| l.tanks), Some([Some((1, 0.3)), None]), "{t:?}");
    // 后来进来的也收得到
    join(&mut r, "乙", 2, DVec3::new(3.5, 64.0, 0.5));
    let t: Vec<_> = (0..3).flat_map(|_| round(&mut r)).collect();
    let got = t.iter().any(|(to, t)| *to == PayloadTarget::Player("乙".into()) && matches!(t, Tell::Looks { reset: true, looks } if looks.iter().any(|l| l.0 == i as u32)));
    assert!(got, "{t:?}");
    let s: Saved = modapi::serde_json::from_str(&modapi::serde_json::to_string(&Saved(r.g.inv.items[0].clone().unwrap())).unwrap()).unwrap();
    assert_eq!(colors(&s.0), [RED, YELLOW]);
}

// ---------------- 界面上的动作（原来在 game-authority「背包界面由动作驱动」） ----------------

// 放进背包
#[test]
fn put_into_the_pack() {
    let mut r = Rig::new(GameMode::Survival);
    let i = r.pack("backpack", &[]);
    r.g.inv.carried = st("stone", 10);
    act(&mut r, PackAct::Click(Cell::Pack(0), false));
    assert_eq!(r.store().lock().backpacks[i].items[0].clone().map(|(s, n)| (s.name(), n)), Some(("stone", 10)));
    assert_eq!(r.g.inv.carried, None);
}

// 不让拿的升级
#[test]
fn upgrade_that_must_stay() {
    let mut r = Rig::new(GameMode::Survival);
    let i = r.pack("backpack", &[]);
    let card = own("stack_upgrade_tier_1");
    r.g.inv.carried = card.clone();
    act(&mut r, PackAct::Click(Cell::Up(0), false));
    let up = |r: &mut Rig| r.store().lock().backpacks[i].upgrades[0].clone().map(|s| s.id);
    assert_eq!((up(&mut r), r.g.inv.carried.clone()), (card.clone().map(|s| s.id), None), "前提：升级装上了");
    let stone = st("stone", 1).unwrap();
    {
        let store = r.store();
        let mut lv = store.lock();
        let full = lv.backpacks[i].stack_limit(stone.id);
        assert!(full > 64, "前提：装了堆叠升级一格超过一组");
        lv.backpacks[i].items[0] = Some((stone, full));
    }
    let t = act(&mut r, PackAct::Click(Cell::Up(0), false));
    assert_eq!((up(&mut r), r.g.inv.carried), (card.map(|s| s.id), None), "升级还在原处");
    assert_eq!(t.iter().filter(|t| matches!(t, Tell::Upgrade(Err(_)))).count(), 1, "应给出一条拒绝的提示：{t:?}");
}

// 拖着分东西时按下的那一格放着别的：原来会被直接盖掉，东西没了
#[test]
fn dragging_does_not_overwrite() {
    let mut r = Rig::new(GameMode::Survival);
    let i = r.pack("backpack", &[]);
    let whole = r.g.inv.items[0].clone();
    r.g.inv.items[1] = st("dirt", 7);
    r.store().lock().backpacks[i].items[0] = Some((st("sand", 1).unwrap(), 9));
    r.g.inv.carried = st("stone", 10);
    // 第一格依次是：物品栏里放着泥土的、背包里放着沙子的、开着的背包自己那格
    for first in [Cell::Inv(1), Cell::Pack(0), Cell::Inv(0)] {
        act(&mut r, PackAct::Spread(0, vec![first, Cell::Inv(5), Cell::Inv(6)]));
        assert_eq!((r.g.inv.items[0].clone(), r.g.inv.items[1].clone()), (whole.clone(), st("dirt", 7)), "从 {first:?} 拖起");
        assert_eq!(r.store().lock().backpacks[i].items[0].clone().map(|(s, n)| (s.name(), n)), Some(("sand", 9)), "从 {first:?} 拖起");
        assert_eq!((r.g.inv.items[5].clone(), r.g.inv.items[6].clone(), r.g.inv.carried), (st("stone", 5), st("stone", 5), None), "从 {first:?} 拖起，放得下的两格平分");
        (r.g.inv.items[5], r.g.inv.items[6], r.g.inv.carried) = (None, None, st("stone", 10));
    }
}

// mod-item-models / 掉落物可以不消失 / 到时间还在（背包装了永恒升级就这么说）
#[test]
fn everlasting_pack_stays() {
    let mut r = Rig::new(GameMode::Survival);
    r.pack("backpack", &["everlasting_upgrade"]);
    act(&mut r, PackAct::Close);
    let s = r.g.inv.items[0].take().unwrap();
    r.tick();
    for (x, s) in [(30.5, s.clone()), (40.5, st("stone", 1).unwrap()), (50.5, own("backpack").unwrap())] {
        r.g.drops.spawn_item(DVec3::new(x, 64.0, 0.5), DVec3::ZERO, s, 0);
    }
    (0..6010).for_each(|_| drop(r.tick()));
    let left: Vec<_> = r.g.drops.list.iter().map(|d| d.stack.clone()).collect();
    assert_eq!(left, [s], "石头和没装升级的背包到时间没了");
}

// sophisticatedbackpacks / 每个世界、每个人各记各的 / 两个世界的背包
#[test]
fn each_world_has_its_own_packs() {
    let mut r = Rig::new(GameMode::Survival);
    let world = |r: &mut Rig, cards: &[&str]| {
        let was = std::mem::replace(&mut r.g, game(GameMode::Survival));
        assert_eq!(r.put("backpack", cards), 0, "前提：第 0 号背包");
        r.store().lock().refresh_look(0);
        let pack = r.g.inv.items[0].take().unwrap();
        r.g.drops.spawn_item(DVec3::new(10.5, 64.0, 10.5), DVec3::ZERO, pack, 0);
        r.g.drops.list[0].age = 5998;
        was
    };
    world(&mut r, &["everlasting_upgrade"]);
    let mut one = world(&mut r, &[]);
    // 两个世界轮着走
    let mut left = [0; 2];
    for k in 0..6 {
        for n in &mut left {
            std::mem::swap(&mut one, &mut r.g);
            r.tick();
            *n = r.g.drops.list.len();
        }
        assert!(k > 0 || left == [1, 1], "前提：还没到 6000 刻");
    }
    assert_eq!(left, [1, 0]);
}

/// 手里一把铁镐，新的背包里一把钻石镐和工具切换升级。
fn miner(g: &mut Game, store: &Store) {
    let mut pack = own("backpack").unwrap();
    let mut lv = store.lock();
    let i = lv.pack_of(&mut pack).expect("前提：是背包");
    let mut card = own("tool_swapper_upgrade").unwrap();
    lv.upgrade_of(&mut card).expect("前提：是升级卡");
    lv.backpacks[i].upgrades[0] = Some(card);
    lv.backpacks[i].insert(st("diamond_pickaxe", 1).unwrap(), 1);
    (g.inv.items[0], g.inv.items[9], g.inv.selected) = (st("iron_pickaxe", 1), Some(pack), 0);
}

// sophisticatedbackpacks / 每个世界、每个人各记各的 / 两个人各挖各的
#[test]
fn each_player_remembers_what_he_mined() {
    let mut r = Rig::new(GameMode::Survival);
    r.g.set_me(Me::new("甲", 1));
    let yi = join(&mut r, "乙", 2, DVec3::new(4.5, 64.0, 0.5));
    let store = r.store();
    fn dig(g: &mut Game, w: &mut crate::testkit::Flat) -> &'static str {
        let pos = g.player.pos.floor().as_ivec3() + IVec3::new(1, -1, 0);
        for action in [PlayerAct::StartDestroyBlock, PlayerAct::AbortDestroyBlock] {
            g.act(Action::PlayerAction { action, pos, direction: IVec3::Y }, w);
        }
        g.inv.items[0].clone().expect("手里应有东西").name()
    }
    miner(&mut r.g, &store);
    r.g.as_player(yi, |g| miner(g, &store)).unwrap();
    // 走一会儿，身上有哪些背包记下来了
    (0..12).for_each(|_| drop(round(&mut r)));
    assert_eq!(dig(&mut r.g, &mut r.w), "diamond_pickaxe", "甲第一次挖石头，换成最快的");
    let w = &mut r.w;
    assert_eq!(r.g.as_player(yi, |g| dig(g, w)), Some("diamond_pickaxe"), "乙也是第一次挖石头");

    // 对照：甲换回铁镐接着挖石头，手上的又好用，就不换
    miner(&mut r.g, &store);
    (0..12).for_each(|_| drop(round(&mut r)));
    assert_eq!(dig(&mut r.g, &mut r.w), "iron_pickaxe");
}

// sophisticatedbackpacks / 联机时也能用 / 编号越界
/// 每种动作带着越界的编号、过长的文字。
fn wild() -> Vec<PackAct> {
    const MAX: usize = usize::MAX;
    let long = || "长".repeat(5000);
    let cells = [
        Cell::Pack(MAX),
        Cell::Pack(500),
        Cell::Inv(MAX),
        Cell::Inv(36),
        Cell::Up(MAX),
        Cell::Up(12),
        Cell::Filter(MAX),
        // 最大的加一会绕回 0，发布版看不出来；这个不会
        Cell::Filter(MAX / 2),
        Cell::Filter(16),
        Cell::Fuel(MAX),
        Cell::Fuel(4),
        Cell::Real(MAX),
        Cell::Real(9),
    ];
    let mut v = Vec::new();
    for c in cells {
        v.extend([PackAct::Click(c, false), PackAct::Click(c, true), PackAct::Quick(c), PackAct::QuickAll(c), PackAct::Clone(c)]);
        v.extend([PackAct::Swap(c, 3), PackAct::Swap(c, MAX), PackAct::Drop(c, true), PackAct::Drop(c, false)]);
        v.extend([0, 1, 2, u16::MAX].map(|b| PackAct::Spread(b, vec![c, c])));
    }
    v.extend([PackAct::Swap(Cell::Pack(0), MAX), PackAct::Swap(Cell::Inv(10), 9), PackAct::Toggle(MAX), PackAct::Toggle(12), PackAct::Search(long())]);
    v.extend([PackAct::Press(Button::Type(u8::MAX)), PackAct::AddTag(long()), PackAct::RemoveTag(MAX), PackAct::Target(MAX, 1)]);
    // 格子是对的，补到哪是越界的
    v.extend([PackAct::Target(0, u8::MAX), PackAct::Name { text: long(), plain: long() }, PackAct::Recipe(i64::MIN), PackAct::Recipe(i64::MAX), PackAct::Tank(MAX)]);
    for page in [Setting::Display, Setting::NoSort, Setting::Memory] {
        v.extend([(MAX, 0), (500, 0), (MAX, 1), (0, u16::MAX)].map(|(i, b)| PackAct::Setting(page, i, b)));
    }
    v.extend([u8::MAX, 10, 11, 12, 22].map(|id| PackAct::SettingButton(id, u16::MAX)));
    v
}

/// 联机的客户端发来越界的编号，服务器不崩，东西一件不多一件不少。
#[test]
fn out_of_range_acts_do_nothing() {
    for (card, _) in UPGRADES {
        let mut r = Rig::new(GameMode::Creative);
        let i = r.pack("backpack", &[card]);
        let stone = st("stone", 1).unwrap();
        {
            let store = r.store();
            let mut lv = store.lock();
            if let Some(f) = lv.upgrades.first_mut().and_then(|u| u.filter.items.first_mut()) {
                *f = Some(stone.clone());
            }
            lv.backpacks[i].items[0] = Some((stone.clone(), 64));
        }
        act(&mut r, PackAct::Tab(1));
        for a in wild() {
            act(&mut r, a);
        }
        // 记下来的编号要到卡自己干活时才用（补货 5 刻一次）
        (0..12).for_each(|_| drop(r.tick()));
        let store = r.store();
        let lv = store.lock();
        let held: u64 = r.g.inv.items.iter().chain([&r.g.inv.carried, &r.g.inv.offhand]).flatten().filter(|s| s.same(&stone)).map(|s| s.count as u64).sum();
        let own: u64 = lv.upgrades.iter().flat_map(|u| &u.slots).flatten().filter(|s| s.same(&stone)).map(|s| s.count as u64).sum();
        assert_eq!(lv.backpacks[i].count(&stone) + held + own, 64, "{card}");
        for u in &lv.upgrades {
            assert!(u.targets.len() <= u.filter.items.len() && u.targets.iter().all(|&t| t <= TARGET_MAX), "{card}：{:?}", u.targets);
            assert!(u.filter.tags.iter().all(|t| t.len() <= 256), "{card}");
        }
    }
}
