//! 场景测试：物品、护甲、配方（openspec 变更 warbornrenewed-mod，`specs/warbornrenewed/spec.md`）。

use crate::stage::{Stage, hooks, own};
use game::Action;
use modapi::client::ClientContent;
use sim::item::Stack;
use sim::vitals::Cause;
use warbornrenewed::table::{BINOCULAR, PIECES, REB};
use world::blocks::reg;

// warbornrenewed / 装上才有 / 默认不装
#[test]
fn off_by_default() {
    assert!(modlist::optional("warbornrenewed"));
    assert!(modlist::selected(None).unwrap().iter().all(|m| m.id != "warbornrenewed"));
    // 注册表一个进程只有一份，别的测试要装上它，所以换个进程查
    const CHILD: &str = "RMC_TEST_WARBORN_OFF";
    if std::env::var_os(CHILD).is_some() {
        modtest::install_test_mods();
        for n in ["6b47_emr", "warbornrenewed:6b47_emr", "binocular", "warbornrenewed:binocular"] {
            assert!(reg().item(n).is_none(), "不该有 {n}");
        }
        let hooks = sim::hooks::build(&[&curios::MOD], &Default::default()).unwrap();
        assert!(ClientContent::of(&hooks).keys().iter().all(|k| !k.name().contains("warborn")));
        println!("{CHILD}-DONE");
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["armor::off_by_default", "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("起不了子进程");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.contains(&format!("{CHILD}-DONE")), "{text}\n{}", String::from_utf8_lossy(&out.stderr));
}

// 装上：物品都在，每件的模型和动画都读得出来，按键两个
#[test]
fn everything_is_there() {
    let h = hooks();
    for p in PIECES {
        own(p.name);
        let m = warbornrenewed::model_of(p);
        let data = m.data().unwrap_or_else(|| panic!("{} 的模型读不出来", p.name));
        let part = ["armorRightBoot", "armorRightLeg", "armorBody", "armorHead"][p.slot];
        assert!(data.model.find(part).is_some(), "{} 应有 {part}", p.name);
        if p.vision > 0 {
            assert!(data.anims.get("nvg_down").is_some() && data.anims.get("nvg_up").is_some(), "{}", p.name);
        }
    }
    REB.iter().chain([&BINOCULAR]).for_each(|n| drop(own(n)));
    let keys: Vec<_> = ClientContent::of(&h).keys().iter().filter(|k| k.name().contains("warborn")).map(|k| k.name().to_string()).collect();
    assert_eq!(keys, ["key.warbornrenewed.nvg_toggle", "key.warbornrenewed.reb_backpack_toggle"]);
}

/// 配方里的材料名都得是真有的东西（没有的会被悄悄丢掉），每条都做得出来。
#[test]
fn ingredients_exist() {
    hooks();
    let grid = |l: &[&str]| -> Vec<Option<Stack>> {
        let mut g: Vec<_> = l.iter().map(|n| if n.is_empty() { None } else { Some(Stack::named(n, 1).unwrap_or_else(|| panic!("{n}"))) }).collect();
        g.resize(9, None);
        g
    };
    let r = sim::rules::rules();
    let out = |l: &[&str]| r.craft(&grid(l), 3).map(|s| (s.name(), s.count));
    assert_eq!(out(&["paper", "paper", "paper", "", "string", ""]), Some(("warbornrenewed:arm_bandage", 1)));
    let mut kinds = [0; 3];
    for (path, data) in warbornrenewed::RESOURCES.iter().filter(|f| f.0.contains("/recipe/")) {
        let j: modapi::serde_json::Value = modapi::serde_json::from_slice(data).unwrap();
        let ids = |v: &modapi::serde_json::Value| -> Vec<String> {
            let one = |v: &modapi::serde_json::Value| v.as_str().unwrap_or_else(|| panic!("{path}：{v}")).to_string();
            v.as_array().map_or_else(|| vec![one(v)], |l| l.iter().map(one).collect())
        };
        let kind = j["type"].as_str().unwrap();
        let need: Vec<Vec<String>> = match kind {
            "minecraft:crafting_shaped" => (kinds[0] += 1, j["key"].as_object().unwrap().values().map(ids).collect()).1,
            "minecraft:crafting_shapeless" => (kinds[1] += 1, j["ingredients"].as_array().unwrap().iter().map(ids).collect()).1,
            "minecraft:crafting_transmute" => (kinds[2] += 1, vec![ids(&j["input"]), ids(&j["material"])]).1,
            _ => panic!("{path}：没见过的配方 {kind}"),
        };
        for n in need.iter().flatten().filter(|n| !n.starts_with('#')) {
            assert!(Stack::named(n.strip_prefix("minecraft:").unwrap_or(n), 1).is_some(), "{path}：材料不存在 {n}");
        }
        let made = j["result"]["id"].as_str().unwrap();
        assert!(Stack::named(made, 1).is_some(), "{path}：做不出 {made}");
    }
    assert_eq!(kinds, [32, 6, 60], "配方的数");
}

// 换迷彩时附带数据（夜视仪放着没有）跟着走
#[test]
fn dyeing_keeps_the_tag() {
    hooks();
    let r = sim::rules::rules();
    let mut g = vec![None; 9];
    (g[0], g[1]) = (crate::stage::on(own("gpngv_nato_wood")), Stack::named("yellow_dye", 1));
    assert_eq!(r.craft(&g, 3).map(|s| (s.name(), s.tag)), Some(("warbornrenewed:gpngv_nato_desert", 1)));
    (g[0], g[1]) = (crate::stage::on(own("reb_backpack_green")), Stack::named("white_dye", 1));
    assert_eq!(r.craft(&g, 3).map(|s| (s.name(), s.tag)), Some(("warbornrenewed:reb_backpack_white", 1)));
}

// warbornrenewed / 护甲 / 穿上减伤（顺带查声音：进世界 20 刻以后才响）
#[test]
fn putting_on_a_helmet() {
    let mut t = Stage::new();
    t.g.inv.armor[2] = own("jpc");
    t.run(1);
    t.g.inv.armor[2] = None;
    t.run(25);
    assert_eq!(t.heard(), [""; 0], "刚进世界不出声");
    let old = own("press_helmet");
    t.g.inv.armor[3] = old;
    t.g.inv.items[0] = own("6b47_emr");
    t.run(1);
    t.heard();
    t.g.act(Action::UseItem, &mut t.w);
    assert_eq!((t.g.inv.armor[3], t.g.inv.items[0]), (own("6b47_emr"), old));
    t.run(1);
    let guard = t.g.player.vitals.guard;
    assert_eq!((guard.armor, guard.toughness), (2.0, 0.5));
    assert!(t.heard().contains(&"armor.helmet_equip".to_string()));
    t.g.inv.armor[3] = None;
    t.run(1);
    assert_eq!(t.heard(), ["armor.helmet_unequip"]);
}

// 模组的护甲没有写组件 `equippable`，发射器照登记的格子给人穿
#[test]
fn dispensers_know_the_slot() {
    hooks();
    for p in PIECES {
        let s = own(p.name).unwrap();
        assert!(sim::components::get(&s, "minecraft:equippable").is_none(), "前提：{} 没有写组件", p.name);
        let e = sim::armor::Equippable::of(&s).unwrap_or_else(|| panic!("{} 应能穿", p.name));
        assert_eq!((sim::armor::SLOTS[e.slot], e.dispensable), (["feet", "legs", "chest", "head"][p.slot], true), "{}", p.name);
    }
    assert!(sim::armor::Equippable::of(&own(BINOCULAR).unwrap()).is_none(), "望远镜不能穿");
}

// warbornrenewed / 护甲 / 饰品格不减伤
#[test]
fn curio_slots_do_not_protect() {
    let mut t = Stage::new();
    let k = t.g.inv.extra.table().index("curios:ghillie_top").expect("有这一格");
    let table = t.g.inv.extra.table().clone();
    let fits = |k, n: &str| game::extra::fits(&table, k, own(n).unwrap().id);
    assert!(fits(k, "ghillie_body_jungle") && !fits(k, "ghillie_legs_jungle") && !fits(k, "jpc"));
    let back = table.index("curios:back").unwrap();
    assert!(fits(back, "reb_backpack_green") && !fits(back, "binocular"));
    t.g.inv.extra.slots[k] = own("ghillie_body_jungle");
    t.run(2);
    assert_eq!(t.g.player.vitals.guard.armor, 0.0);
}

// warbornrenewed / 护甲 / 防爆
#[test]
fn blast_resistance() {
    let hurt = |cause, helmet| {
        let mut t = Stage::new();
        t.g.inv.armor[3] = helmet;
        // 出生保护过去
        t.run(70);
        t.g.player.vitals.health = 20.0;
        assert!(t.g.player.hurt(cause, 10.0), "前提：受得到伤");
        20.0 - t.g.player.vitals.health
    };
    // CombatRules：护甲 2、韧性 0.5 挨 10 点剩 9.84
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} 应是 {b}");
    near(hurt(Cause::Explosion, None), 10.0);
    near(hurt(Cause::Explosion, own("6b47_emr")), 9.84 * 0.98);
    near(hurt(Cause::Mob(sim::mob::Kind::Wolf), own("6b47_emr")), 9.84);
}
