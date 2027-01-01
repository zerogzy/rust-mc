//! 模组画 GeckoLib 模型和身上穿着的东西的场景测试（openspec 变更 warbornrenewed-mod，规格 mod-geo-models、mod-armor、mod-client-frame）。

use crate::blockitem::Verts;
use crate::modworld::{ModRender, ModWorld, Mode};
use crate::player_model::{self, Show};
use crate::testkit::{Flat, in_child, with_mods};
use ::game::menu::{ContainerInput, SlotRef};
use ::game::{Action, Game, NoHost};
use glam::{DVec3, Mat4, Vec3};
use modapi::client::geo_model::GeoModel;
use modapi::client::render::{RenderContent, WorldGraphics};
use modapi::client::event::ClientEvents;
use modapi::client::viewport::{ComputeFov, ScreenEffects, ViewportRegistrar};
use modapi::client::worn::{Wearer, WornRegistrar};
use modapi::{ArmorProps, Env, EquipmentChange, ItemProps, ModDef, Prio, Stack, build};
use sim::player::{GameMode, Player};
use std::sync::{Arc, Mutex};

const ID: &str = "rmc_test_geo";
const HAT: &[u8] = br#"{"minecraft:geometry":[{"description":{"texture_width":16,"texture_height":16},"bones":[
{"name":"hat","pivot":[0,0,0],"cubes":[{"origin":[0,0,0],"size":[1,1,1],"uv":[0,0]}]},
{"name":"brim","parent":"hat","pivot":[0,0,0],"cubes":[{"origin":[0,0,0],"size":[2,1,2],"uv":[0,0]}]}]}]}"#;

fn jars() -> modjar::Jars {
    let mut j = modjar::Jars::empty();
    j.add_bundled(ID, &[("assets/rmc_test_geo/geo/hat.json", HAT), ("assets/rmc_test_geo/geo/bad.json", b"{ nope")]);
    j
}

// mod-geo-models / 模组能画 GeckoLib 模型 / 摆一根骨头
#[test]
fn only_the_shown_bone_is_drawn() {
    in_child(concat!(module_path!(), "::only_the_shown_bone_is_drawn"), || {
        modjar::install(jars()).expect("装得上");
        let m = GeoModel::new("rmc_test_geo:geo/hat.json", None, "rmc_test_geo:textures/hat.png");
        let bones = &m.data().expect("读得出").model.bones;
        assert_eq!(bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["hat", "brim"]);
        let mut verts = Verts::default();
        let at = Mat4::from_translation(Vec3::new(3.0, 1.0, 0.0));
        ModWorld { verts: &mut verts, mode: Mode::Layer, cam_pos: DVec3::ZERO }.geo_model(&m, &[Mat4::IDENTITY, at], &[false, true], [1.0, 0.5]);
        let [g] = &verts.geos[..] else { panic!("应只交一个模型，是 {}", verts.geos.len()) };
        assert_eq!((g.show.as_slice(), g.mats[1], g.light), (&[false, true][..], at, [1.0, 0.5]));
        assert_eq!(g.look.path.as_deref(), Some("rmc_test_geo:textures/hat.png"));
        // 句柄再建一次还是同一份
        let again = GeoModel::new("rmc_test_geo:geo/hat.json", None, "rmc_test_geo:textures/hat.png");
        assert!(Arc::ptr_eq(&crate::bones::modded(&again).unwrap(), &g.look));
    });
}

// mod-geo-models / 模组能画 GeckoLib 模型 / 文件坏了
#[test]
fn a_broken_file_is_reported_and_skipped() {
    in_child(concat!(module_path!(), "::a_broken_file_is_reported_and_skipped"), || {
        modjar::install(jars()).expect("装得上");
        let log = world::log::Capture::start();
        let mut verts = Verts::default();
        for file in ["bad", "missing", "hat"] {
            let m = GeoModel::new(&format!("rmc_test_geo:geo/{file}.json"), None, "rmc_test_geo:textures/hat.png");
            ModWorld { verts: &mut verts, mode: Mode::Layer, cam_pos: DVec3::ZERO }.geo_model(&m, &[Mat4::IDENTITY; 2], &[true; 2], [1.0; 2]);
        }
        assert_eq!(verts.geos.len(), 1, "只有好的那个画出来");
        for file in ["bad", "missing"] {
            assert!(log.lines().iter().any(|l| l.contains(&format!("rmc_test_geo:geo/{file}.json"))), "应说出是哪个文件：{:?}", log.lines());
        }
    });
}

/// 层看见的：谁、头上的东西、额外格子。
static SEEN: Mutex<Vec<(Wearer, Option<&'static str>, Vec<String>)>> = Mutex::new(Vec::new());

static WORN: ModDef = ModDef {
    id: "rmc_test_worn",
    deps: &[],
    init: |r| {
        r.register_worn_layer(|_, ctx| {
            let extra = ctx.extra.iter().map(|(id, _)| id.clone()).collect();
            SEEN.lock().unwrap().push((ctx.wearer, ctx.armor[3].clone().map(|s| s.name()), extra));
        });
    },
};

// mod-armor / 模组画穿着的东西 / 人和盔甲架
#[test]
fn people_and_stands_call_the_layer() {
    in_child(concat!(module_path!(), "::people_and_stands_call_the_layer"), people_and_stands);
}

fn people_and_stands() {
    // 没登记贴图时盔甲架整个不画
    crate::entities::SPRITES.first([("entity/armorstand/armorstand".to_owned(), (0, [1.0; 2]))].into());
    let hooks = Arc::new(build(&[&WORN], &Env::default()).unwrap());
    let helmet = Stack::named("stone", 1);
    assert!(helmet.is_some());
    let gear = |other| crate::curio::Gear { armor: [None, None, None, helmet.clone()], extra: vec![("mymod:back".into(), helmet.clone().unwrap())], other, ..Default::default() };
    let p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let bare = ModRender::none();
    let mods = ModRender { content: RenderContent::of(&hooks), player: bare.player, layers: true };
    let mut v = Verts::default();
    let mut person = |g| {
        player_model::build(&mut v, &p, 1.0, p.pos, Show::All, 0.0, None, g, [1.0, 0.0], 0.0, true, &mods);
    };
    person(gear(false));
    person(gear(true));
    // 什么都没穿的不调
    person(Default::default());
    let mut c = crate::camera::Controller::new(p.pos, GameMode::Survival);
    c.game.lv.hooks = hooks.clone();
    let s = sim::things::Stand { pos: p.pos, old: p.pos, vel: DVec3::ZERO, yaw: 0.0, gear: [None, helmet, None], hit: 0, on_ground: true, key: 7 };
    let scene = crate::things::Scene { cam: p.pos, forward: Vec3::Z, pt: 1.0, lv: &c.game.lv, entities: &c.replica.entities, maps: &c.replica.maps, player: &p, first_person: false, home: DVec3::ZERO };
    scene.stand(&mut v, &s, [1.0, 0.0]);
    let back = vec!["mymod:back".to_owned()];
    let hat = Some("stone");
    assert_eq!(*SEEN.lock().unwrap(), [(Wearer::Me, hat, back.clone()), (Wearer::Other, hat, back), (Wearer::ArmorStand, hat, vec![])]);
}

const fn plate(slot: usize, defense: f32) -> ArmorProps {
    ArmorProps { slot, defense, toughness: 1.0, knockback_resistance: 0.0, equip_sound: Some("item.armor.equip_iron") }
}

/// 换护甲的事件：(哪一格, 原来的, 现在的)。
type Change = (usize, Option<&'static str>, Option<&'static str>);
static CHANGES: Mutex<Vec<Change>> = Mutex::new(Vec::new());

static ARMORY: ModDef = ModDef {
    id: "rmc_test_armory",
    deps: &[],
    init: |r| {
        r.item("plate", ItemProps::of().armor(plate(2, 5.0)));
        r.item("vest", ItemProps::of().armor(plate(2, 3.0)));
        r.item("cap", ItemProps::of().armor(plate(3, 2.0)));
        r.on::<EquipmentChange>(Prio::Normal, |ev, _| {
            CHANGES.lock().unwrap().push((ev.slot, ev.from.clone().map(|s| s.name()), ev.to.clone().map(|s| s.name())));
        });
    },
};

fn own(name: &str) -> Option<Stack> {
    Some(Stack::named(&format!("rmc_test_armory:{name}"), 1).unwrap_or_else(|| panic!("没登记 {name}")))
}

/// 装着 [`ARMORY`]、站在平地上、开着自己物品栏的人。
fn armory(test: &str, body: impl FnOnce(Game, Flat)) {
    with_mods(test, &[&ARMORY], || {
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        g.inv = Default::default();
        g.lv.set_hooks(crate::hooks::shared());
        g.open_own();
        body(g, Flat::default());
    });
}

// mod-armor / 物品能登记成护甲 / 右键换上
#[test]
fn using_armor_swaps_it() {
    armory(concat!(module_path!(), "::using_armor_swaps_it"), |mut g, mut w| {
        (g.inv.armor[2], g.inv.items[0], g.inv.selected) = (own("vest"), own("plate"), 0);
        g.tick(&mut w, &mut NoHost::default());
        assert_eq!(g.player.vitals.guard.armor, 3.0, "前提：先穿着护甲值 3 的");
        g.act(Action::UseItem, &mut w);
        g.tick(&mut w, &mut NoHost::default());
        assert_eq!((g.inv.armor[2].clone(), g.inv.items[0].clone()), (own("plate"), own("vest")));
        assert_eq!((g.player.vitals.guard.armor, g.player.vitals.guard.toughness), (5.0, 1.0));
    });
}

// mod-armor / 物品能登记成护甲 / 放错格子
#[test]
fn armor_only_fits_its_slot() {
    armory(concat!(module_path!(), "::armor_only_fits_its_slot"), |mut g, mut w| {
        let mut put = |g: &mut Game, k: usize| {
            g.inv.carried = own("plate");
            let slot_num = g.menu.slots.iter().position(|&s| s == SlotRef::Armor(k)).expect("有盔甲格") as i16;
            let container_id = g.menu.id;
            g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input: ContainerInput::Pickup }, &mut w);
            (g.inv.carried.clone(), g.inv.armor[k].clone())
        };
        assert_eq!(put(&mut g, 3), (own("plate"), None), "头盔格不收胸甲");
        assert_eq!(put(&mut g, 2), (None, own("plate")));
    });
}

// mod-armor / 物品能登记成护甲 / 用命令穿上
#[test]
fn commands_put_armor_on() {
    armory(concat!(module_path!(), "::commands_put_armor_on"), |mut g, mut w| {
        g.allow_commands = true;
        g.run_line("item replace entity @s armor.chest with rmc_test_armory:plate", &mut w);
        assert_eq!(g.inv.armor[2], own("plate"), "胸甲放得进胸甲格");
        g.run_line("item replace entity @s armor.legs with rmc_test_armory:plate", &mut w);
        assert_eq!(g.inv.armor[1], None, "护腿格不收胸甲");
        // 命令看组件，手里穿看登记的护甲：装着的每一件都要一样
        let reg = world::blocks::reg();
        for name in ["plate", "vest", "cap"].map(|n| format!("rmc_test_armory:{n}")) {
            let id = reg.item(&name).unwrap();
            let slot = sim::components::default_of(id, "minecraft:equippable").and_then(|t| t.as_compound()?.get("slot")?.as_str().map(str::to_string));
            let by_hand = ::game::wear::armor_slot(id).map(|k| ["feet", "legs", "chest", "head"][k].to_string());
            assert_eq!(slot, by_hand, "{name}");
        }
    });
}

// mod-armor / 换护甲的事件 / 换上脱下各一次
#[test]
fn putting_on_and_off_fires_twice() {
    armory(concat!(module_path!(), "::putting_on_and_off_fires_twice"), |mut g, mut w| {
        let mut ticks = |g: &mut Game| (0..3).for_each(|_| drop(g.tick(&mut w, &mut NoHost::default())));
        ticks(&mut g);
        assert!(CHANGES.lock().unwrap().is_empty(), "没穿东西不触发");
        g.inv.armor[3] = own("cap");
        ticks(&mut g);
        g.inv.armor[3] = None;
        ticks(&mut g);
        let cap = Some("rmc_test_armory:cap");
        assert_eq!(*CHANGES.lock().unwrap(), [(3, None, cap), (3, cap, None)]);
    });
}

static HALF: ModDef = ModDef { id: "rmc_test_half", deps: &[], init: |r| r.on_client::<ComputeFov>(Prio::Normal, |ev| ev.fov *= 0.5) };

// mod-client-frame / 算视野的事件 / 缩到一半
#[test]
fn a_mod_halves_the_fov() {
    let fov = |mods: &[&'static ModDef]| {
        let mut c = crate::camera::Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.game.lv.set_hooks(Arc::new(build(mods, &Env::default()).unwrap()));
        c.compute_fov();
        c.camera(&Flat::default()).1.fov_y
    };
    let usual = fov(&[]);
    assert!(usual > 0.5, "前提：{usual}");
    assert!((fov(&[&HALF]) - usual * 0.5).abs() < 1e-5);
}

const GRAY: &str = include_str!("../../../mods/warbornrenewed/src/vision.wgsl");

static EFFECTS: ModDef = ModDef {
    id: "rmc_test_effects",
    deps: &[],
    init: |r| {
        r.register_screen_effect("rmc_test:hurt", GRAY, |p| (p.health() < 10.0) as u32 * 2);
        r.register_screen_effect("rmc_test:hungry", GRAY, |p| (p.food_level() < 10) as u32);
    },
};

// mod-client-frame / 整屏效果 / 开和关（画出来的样子看截图）
#[test]
fn one_effect_at_a_time() {
    let hooks = build(&[&EFFECTS], &Env::default()).unwrap();
    let (mut p, inv) = (Player::new(DVec3::ZERO, GameMode::Survival), Default::default());
    let pick = |p: &Player| ScreenEffects::pick(&hooks, &crate::modclient::ClientPlayer::new(p, &inv));
    assert_eq!(pick(&p), None);
    p.vitals.food = 3;
    assert_eq!(pick(&p), Some((1, 1)));
    p.vitals.health = 4.0;
    assert_eq!(pick(&p), Some((0, 2)), "登记在前的先问");
    (p.vitals.food, p.vitals.health) = (20, 20.0);
    assert_eq!(pick(&p), None);
    // 登记两次的启动失败
    static TWICE: ModDef = ModDef {
        id: "rmc_test_twice",
        deps: &[],
        init: |r| {
            r.register_screen_effect("rmc_test:hurt", GRAY, |_| 1);
            r.register_screen_effect("rmc_test:hurt", GRAY, |_| 1);
        },
    };
    let e = build(&[&TWICE], &Env::default()).err().expect("应启动失败");
    assert!(e.to_string().contains("rmc_test:hurt"), "{e}");
}

/// 列表里每个模组的整屏效果都编得过。
#[test]
fn screen_effects_compile() {
    let mods = modlist::ALL.iter().filter(|m| ["curios", "warbornrenewed"].contains(&m.id)).copied().collect::<Vec<_>>();
    let hooks = build(&mods, &Env::default()).unwrap();
    let list = ScreenEffects::of(&hooks);
    assert_eq!(list.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["warbornrenewed:vision"]);
    for e in list {
        gfx::post::build_spirv(e.wgsl).unwrap_or_else(|m| panic!("{}：{m}", e.id));
    }
}
