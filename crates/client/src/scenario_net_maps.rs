//! 场景测试：地图的画面和标记走包，客户端这一半（openspec 变更 net-maps，`specs/map-sync/spec.md`）。
//! 服务端发什么、发给谁在 `crates/server/tests/scenario/net_maps.rs`。

use crate::camera::Controller;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::{Screen, stack_lines};
use crate::blockitem::Verts;
use crate::interact::EditWorld;
use crate::testkit::{Flat, in_child, with_mods};
use crate::things::{Maps, Scene, mark_sprite};
use glam::{DVec3, IVec3};
use modtest::testai;
use modtest::testbench::{MAP_BENCH, take_seen_maps};
use protocol::game::hud::{ClientboundMapItemData, MapDecoration, MapPatch};
use server::world::save::{self, LevelData, testkit};
use sim::Blocks;
use sim::item::Stack;
use sim::level::Level;
use sim::map::{Map, SIZE};
use sim::menu::MenuTypes;
use sim::player::GameMode;
use sim::things::Frame;
use sim::uses::Menu;
use std::collections::HashMap;
use world::{AIR, BlockId, STONE};

struct Stage {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Stage {
    fn new() -> Self {
        let c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let mut s = Self { c, w: Flat::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)) };
        s.c.news();
        s
    }

    fn frame(&mut self) {
        let before = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, before + 1, "前提：一帧正好一刻");
    }

    /// 服务端发来一个包，客户端收下。
    fn got(&mut self, p: ClientboundMapItemData) {
        self.c.local.server.players[0].connection.send(p).unwrap_or_else(|e| panic!("包应发得出去：{e:?}"));
        crate::replica::deliver(&mut self.c.local.connection, &mut self.c.replica);
        assert!(self.c.replica.unknown.is_empty(), "有没人认的包：{:?}", self.c.replica.unknown);
    }
}

// map-sync / 地图的画面由包更新 / 拿出一张地图
#[test]
fn 带着的地图从包里来() {
    let mut s = Stage::new();
    // 画好的图，放在背包里不接着画
    let mut map = Map::new(0.5, 0.5, 0);
    map.pixels.iter_mut().enumerate().for_each(|(i, p)| *p = (i % 50) as u8 + 4);
    let tag = s.c.game.lv.add_map(map);
    assert!(s.c.replica.maps.get(tag).is_none(), "前提：还没拿出来");
    s.c.game.inv.items[5] = Stack::named("filled_map", 1).map(|m| Stack { tag, ..m });
    s.c.game.inv.selected = 0;
    (0..2).for_each(|_| s.frame());
    let there = &s.c.game.lv.map(tag).unwrap().pixels;
    let here = s.c.replica.maps.get(tag).expect("收到了");
    assert!(*there == here.pixels, "画面和服务端一样");
    assert_eq!(here.marks.len(), 1, "自己的标记");
    // 刚放大、还没换新图的认原来那张
    assert!(s.c.replica.maps.get(tag | sim::rules::ZOOM).is_some());
}

// map-sync / 地图的画面由包更新 / 只发改过的一块：别处的像素、没带来的标记都不动
#[test]
fn 补丁只改那一块() {
    let mut s = Stage::new();
    let mark = MapDecoration { ty: 0, x: 4, y: -6, rot: 3, name: None };
    let send = |decorations, color_patch| ClientboundMapItemData { map_id: 7, scale: 1, locked: false, decorations, color_patch };
    let whole = MapPatch { start_x: 0, start_y: 0, width: 128, height: 128, map_colors: vec![9; SIZE * SIZE].into() };
    s.got(send(Some(vec![mark.clone()]), Some(whole)));
    let version = s.c.replica.maps.get(7).unwrap().version;
    s.got(send(None, Some(MapPatch { start_x: 10, start_y: 20, width: 2, height: 3, map_colors: vec![1, 2, 3, 4, 5, 6].into() })));
    let m = s.c.replica.maps.get(7).unwrap();
    assert!(m.version > version, "贴图要重传");
    let changed: Vec<_> = (0..SIZE * SIZE).filter(|&i| m.pixels[i] != 9).map(|i| (i % SIZE, i / SIZE, m.pixels[i])).collect();
    assert_eq!(changed, [(10, 20, 1), (11, 20, 2), (10, 21, 3), (11, 21, 4), (10, 22, 5), (11, 22, 6)]);
    assert_eq!(m.marks, [mark], "没带标记的包不动标记");
    s.got(send(Some(Vec::new()), None));
    assert_eq!(s.c.replica.maps.get(7).unwrap().marks, [], "空表是清掉");
}

/// 测试自己的存档目录，丢掉时删掉（断言失败也算）。
struct Root(std::path::PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// map-sync / 锁住的地图 / 存盘再开
#[test]
fn 锁没锁随存档() {
    let mut lv = Level::new(1);
    for (n, locked) in [(1, true), (2, false)] {
        let mut m = Map::new(0.5, 0.5, n);
        m.pixels.iter_mut().enumerate().for_each(|(i, p)| *p = ((i + n as usize) % 50) as u8 + 4);
        m.locked = locked;
        lv.add_map(m);
    }
    let root = Root(testkit::temp_root("locked-maps"));
    testkit::write(&root.0, "w", &HashMap::new(), testkit::world(&Default::default(), LevelData::capture(&lv, None))).expect("存得成");
    let open = || {
        let l = save::open(&root.0, "w").expect("打得开");
        let mut back = Level::new(1);
        l.world.as_ref().expect("应有 world.json").overworld.level.restore(&mut back, &l.edits);
        std::mem::take(&mut back.maps)
    };
    let locked = |maps: &[Map]| maps.iter().map(|m| (m.scale, m.locked)).collect::<Vec<_>>();
    assert_eq!(locked(&open()), [(1, true), (2, false)], "锁没锁和存之前一样");

    // 改成旧存档的样子：地图没有 `locked` 这一项。备份也删掉，免得读到它
    let p = root.0.join("w").join("world.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).expect("应有 world.json")).expect("应是 JSON");
    let maps = v["shared"]["maps"].as_array_mut().expect("应存着地图");
    let gone: Vec<_> = maps.iter_mut().map(|m| m.as_object_mut().expect("地图是一个对象").remove("locked")).collect();
    assert_eq!(gone[0], Some(true.into()), "前提：新存档里锁住的那张有 locked");
    std::fs::write(&p, v.to_string()).expect("写得成");
    let _ = std::fs::remove_file(root.0.join("w").join("world.json.bak"));
    let old = open();
    assert_eq!(locked(&old), [(1, false), (2, false)], "旧存档里的都没锁");
    assert!(old.iter().zip(&lv.maps).all(|(a, b)| a.pixels == b.pixels), "图的画面不变");
}

// map-sync / 锁住的地图 / 提示框
#[test]
fn 提示框里写着锁没锁() {
    const GRAY: u32 = 0xFFAA_AAAA;
    let mut s = Stage::new();
    // 1 号锁住，2 号没锁
    for (map_id, locked) in [(1, true), (2, false)] {
        let whole = MapPatch { start_x: 0, start_y: 0, width: 128, height: 128, map_colors: vec![9; SIZE * SIZE].into() };
        s.got(ClientboundMapItemData { map_id, scale: 0, locked, decorations: Some(Vec::new()), color_patch: Some(whole) });
    }
    let mut gui = Gui::new(None, None, "zh_cn");
    // 和 main.rs 一样，开着界面时每帧抄一份
    gui.locked_maps.extend(s.c.replica.maps.locked());
    let id = |n: u32| (format!("#{n}"), GRAY);
    let lock = (gui.tr("filled_map.locked"), GRAY);
    // 结果格里还没拿走的带着标记位
    let cases = [(1, vec![id(1), lock.clone()], "锁住的"), (2, vec![id(2)], "没锁的"), (2 | sim::rules::LOCK, vec![lock], "结果格里要锁住的")];
    for (tag, want, what) in cases {
        let map = Stack::named("filled_map", 1).map(|m| Stack { tag, ..m }).expect("物品表里有地图");
        // 第一行是名字
        assert_eq!(stack_lines(&gui, &map)[1..], want, "{what}");
    }
}

// vanilla-extra-cartography / 制图台界面的样子：需求里的"里面是那张地图的画面"。客户端收到的图经 `Screen::watch_maps`
// 到自己画的界面（`BlockMenuView::maps`），和原料格一一对应
#[test]
fn 原料格里地图的图交给界面() {
    with_mods(concat!(module_path!(), "::原料格里地图的图交给界面"), &[&testai::MOD], || {
        let hooks = crate::hooks::shared();
        let mut s = Stage::new();
        s.c.game.lv.set_hooks(hooks.clone());
        // 1 号收一次画面，2 号收两次：`version` 不同，认得出是哪一张
        for (map_id, scale, locked, times) in [(1, 0, false, 1), (2, 2, true, 2)] {
            for _ in 0..times {
                let whole = MapPatch { start_x: 0, start_y: 0, width: 128, height: 128, map_colors: vec![9; SIZE * SIZE].into() };
                s.got(ClientboundMapItemData { map_id, scale, locked, decorations: Some(Vec::new()), color_patch: Some(whole) });
            }
        }
        let version = |id| s.c.replica.maps.get(id).expect("前提：客户端收到了").version;
        let (one, two) = (Some((version(1), 0, false)), Some((version(2), 2, true)));
        assert_ne!(version(1), version(2), "前提：两张的 version 不同");

        let state = world::blocks::reg().default_of(MAP_BENCH).expect("前提：应有测试方块");
        let menu = Menu::Block(IVec3::new(0, 65, 2), MenuTypes::of(&hooks).by_name(MAP_BENCH).expect("前提：应有菜单类型"), state);
        s.w.0.insert(menu.pos().to_array(), state);
        s.c.game.open_menu(menu, state, &mut s.w);
        let mut sc = Screen::try_block(menu, state, &s.c.game.lv, (427.0, 240.0), &[[false; 2]; 4]).expect("登记了界面，应打开");
        sc.c.clone_from(&s.c.game.menu);
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = (427.0, 240.0);

        let map = |tag| Stack::named("filled_map", 1).map(|m| Stack { tag, ..m });
        let paper = Stack::named("paper", 1);
        assert!(map(1).is_some() && paper.is_some(), "前提：物品表里有");
        // 物品栏里也有一张，不该拿错
        s.c.game.inv.items[0] = map(1);
        let cases = [
            ([map(2), None], [two, None], "只有第一格"),
            ([map(2), paper], [two, None], "第二格是纸"),
            ([None, map(2)], [None, two], "只有第二格"),
            ([map(1), map(2)], [one, two], "两格各一张"),
            ([map(9), None], [None, None], "没收到过的"),
        ];
        for (inputs, want, what) in cases {
            s.c.game.inv.craft[..2].clone_from_slice(&inputs);
            // 和 main.rs 一样，画之前叫
            sc.watch_maps(&s.c.game.inv, &s.c.replica.maps);
            let mut cv = Canvas::new(1.0, gui.atlas.white);
            sc.draw(&mut gui, &mut cv, &s.c.game, &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
            assert_eq!(take_seen_maps(), want, "{what}");
        }
    });
}

// map-sync / 地图的标记由包更新 / 展示框里只画展示框的标记
#[test]
fn 展示框里只画展示框的标记() {
    // 玩家、展示框、图外的玩家
    let all = [0, 1, 6];
    assert!(all.iter().all(|&t| mark_sprite(t, false).is_some()), "手里的都画");
    assert_eq!(all.map(|t| mark_sprite(t, true).is_some()), [false, true, false]);
}

// ---------------- 探险地图（openspec 变更 vanilla-extra-maps，specs/map-sync、specs/vanilla-extra-maps） ----------------

// map-sync / 物品带来的标记 / 展示框里（客户端这一半：框里画着目标的标记，不画玩家的）
#[test]
fn 每种标记的贴图和进不进展示框() {
    // 照 26.3 `MapDecorationTypes` 登记的次序：贴图的名字、`showOnItemFrame`
    let kinds = [
        ("player", false),
        ("frame", true),
        ("red_marker", false),
        ("blue_marker", false),
        ("target_x", true),
        ("target_point", true),
        ("player_off_map", false),
        ("player_off_limits", false),
        ("woodland_mansion", true),
        ("ocean_monument", true),
        ("white_banner", true),
        ("orange_banner", true),
        ("magenta_banner", true),
        ("light_blue_banner", true),
        ("yellow_banner", true),
        ("lime_banner", true),
        ("pink_banner", true),
        ("gray_banner", true),
        ("light_gray_banner", true),
        ("cyan_banner", true),
        ("purple_banner", true),
        ("blue_banner", true),
        ("brown_banner", true),
        ("green_banner", true),
        ("red_banner", true),
        ("black_banner", true),
        ("red_x", true),
        ("desert_village", true),
        ("plains_village", true),
        ("savanna_village", true),
        ("snowy_village", true),
        ("taiga_village", true),
        ("jungle_temple", true),
        ("swamp_hut", true),
        ("trial_chambers", true),
        ("abandoned_camp", true),
        ("ancient_city", true),
        ("desert_pyramid", true),
        ("mineshaft", true),
        ("warm_ocean_ruins", true),
    ];
    for (ty, (name, framed)) in (0..).zip(kinds) {
        let name = format!("map/decorations/{name}");
        assert_eq!(mark_sprite(ty, false), Some(name.as_str()), "手里的 {ty}");
        assert_eq!(mark_sprite(ty, true), framed.then_some(name.as_str()), "展示框里的 {ty}");
    }
    assert_eq!(mark_sprite(40, false), None, "没有第 40 种");
}

// map-sync / 物品带来的标记 / 存盘再开；需求里的"没有这一项的旧存档 SHALL 当没有"
#[test]
fn 不限距离和物品上的标记随存档() {
    let mut lv = Level::new(1);
    for unlimited in [true, false] {
        let mut m = Map::new(0.5, 0.5, 2);
        m.unlimited = unlimited;
        lv.add_map(m);
    }
    // 物品挂在展示框里，跟着世界存
    let mut item = Stack::named("filled_map", 1).map(|m| Stack { tag: 1, ..m }).expect("物品表里有地图");
    let mark = sim::commands::snbt::parse(r#"{"+":{type:"minecraft:village_plains",x:5000d,z:-10d,rotation:180f}}"#).expect("写法是对的");
    sim::components::apply(&mut item, &[("minecraft:map_decorations".to_string(), Some(mark.clone()))].into());
    lv.frames.push(Frame { pos: IVec3::new(3, 65, 5), dir: 1, glow: false, item: Some(item), rot: 0 });

    let root = Root(testkit::temp_root("unlimited-maps"));
    testkit::write(&root.0, "w", &HashMap::new(), testkit::world(&Default::default(), LevelData::capture(&lv, None))).expect("存得成");
    let open = || {
        let l = save::open(&root.0, "w").expect("打得开");
        let mut back = Level::new(1);
        l.world.as_ref().expect("应有 world.json").overworld.level.restore(&mut back, &l.edits);
        back
    };
    let unlimited = |lv: &Level| lv.maps.iter().map(|m| m.unlimited).collect::<Vec<_>>();
    let back = open();
    assert_eq!(unlimited(&back), [true, false], "和存之前一样");
    let framed = back.frames[0].item.as_ref().expect("框里还有图");
    assert_eq!(framed.tag, 1);
    let got = sim::components::get(framed, "minecraft:map_decorations").expect("标记还在");
    assert!(sim::components::equal(&got, &mark), "{got}");

    // 改成旧存档的样子：地图没有这一项。它是哪一项：两张图只差这个，假的不写。备份也删掉，免得读到它
    let p = root.0.join("w").join("world.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).expect("应有 world.json")).expect("应是 JSON");
    let maps = v["shared"]["maps"].as_array_mut().expect("应存着地图");
    let without = maps[1].as_object().expect("地图是一个对象").clone();
    let first = maps[0].as_object_mut().expect("地图是一个对象");
    let before = first.len();
    first.retain(|k, _| without.contains_key(k));
    assert_eq!(first.len() + 1, before, "前提：不限距离的那张只多一项");
    std::fs::write(&p, v.to_string()).expect("写得成");
    let _ = std::fs::remove_file(root.0.join("w").join("world.json.bak"));
    assert_eq!(unlimited(&open()), [false, false], "旧存档里的都不是");
}

/// 26.3 `Items` 里 `filled_map` 以外的 16 种 `MapItem`。
const EXPLORER_MAPS: [&str; 16] = [
    "abandoned_camp_map",
    "buried_ancient_city_map",
    "buried_mineshaft_map",
    "buried_treasure_map",
    "buried_trial_chambers_map",
    "desert_pyramid_map",
    "desert_village_map",
    "jungle_pyramid_map",
    "ocean_monument_map",
    "plains_village_map",
    "savanna_village_map",
    "snowy_village_map",
    "swamp_hut_map",
    "taiga_village_map",
    "warm_ocean_ruins_map",
    "woodland_mansion_map",
];

// vanilla-extra-maps / 探险地图的物品 / 没装模组
#[test]
fn 没装模组就没有探险地图() {
    let have = || EXPLORER_MAPS.iter().filter(|n| Stack::named(n, 1).is_some()).count();
    in_child(concat!(module_path!(), "::没装模组就没有探险地图"), || {
        assert!(Stack::named("filled_map", 1).is_some(), "前提：引擎自己有已填地图");
        assert_eq!(have(), 0);
    });
}

// vanilla-extra-maps / 探险地图的物品 / 没装模组：对照，装了的 16 种都有
#[test]
fn 装了模组有十六种探险地图() {
    with_mods(concat!(module_path!(), "::装了模组有十六种探险地图"), &[&vanilla_extra::MOD], || {
        for n in EXPLORER_MAPS {
            assert!(Stack::named(n, 1).is_some(), "应有 {n}");
        }
    });
}

/// y < 64 是石头。画地图从 [`EditWorld::roof`] 往下看，不给的话从世界顶上一格一格找，很慢。
struct Ground;

impl Blocks for Ground {
    fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
        if y < 64 { STONE } else { AIR }
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Ground {
    fn apply(&mut self, _: &[([i32; 3], BlockId)]) -> bool {
        false
    }
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
}

/// 编号 `tag` 的 `name`。
fn numbered(name: &str, tag: u32) -> Stack {
    Stack::named(name, 1).map(|m| Stack { tag, ..m }).unwrap_or_else(|| panic!("没有物品 {name}"))
}

const EXPLORER: &str = "plains_village_map";

// vanilla-extra-maps / 探险地图的物品 / 拿在手里
#[test]
fn 拿着探险地图画地形() {
    with_mods(concat!(module_path!(), "::拿着探险地图画地形"), &[&vanilla_extra::MOD], || {
        let mut s = Stage::new();
        let tag = s.c.game.lv.add_map(Map::new(0.5, 0.5, 0));
        assert!(s.c.game.lv.map(tag).unwrap().pixels.iter().all(|p| *p == 0), "前提：还是空的");
        (s.c.game.inv.items[0], s.c.game.inv.selected) = (Some(numbered(EXPLORER, tag)), 0);
        for _ in 0..20 {
            s.c.frame(0.05, &mut Ground, &mut s.fx);
        }
        let here = s.c.replica.maps.get(tag).expect("客户端收到了这张图");
        // 图的中心是 (0, 0)，人在像素 (64, 64)；石头是 `MapColor` 11
        let blank = (0..SIZE * SIZE).filter(|&i| {
            let (x, z) = ((i % SIZE) as i32 - 64, (i / SIZE) as i32 - 64);
            x * x + z * z <= 40 * 40 && here.pixels[i] >> 2 != 11
        });
        assert_eq!(blank.count(), 0, "人周围 40 格都画上了");
        assert_eq!(here.marks.iter().map(|m| (m.ty, m.x, m.y)).collect::<Vec<_>>(), [(0, 1, 1)], "玩家的标记");
    });
}

/// 第 1 号图整张送给客户端，画面全是 `9`。
fn received(s: &mut Stage) {
    let whole = MapPatch { start_x: 0, start_y: 0, width: 128, height: 128, map_colors: vec![9; SIZE * SIZE].into() };
    s.got(ClientboundMapItemData { map_id: 1, scale: 0, locked: false, decorations: Some(Vec::new()), color_patch: Some(whole) });
}

/// 画着的图面：贴图是界面图集、不打明暗的那些顶点（`Maps::draw`）。`hand` 1 是手里的，0 是框里的。
fn picture(v: &Verts, hand: u32) -> Vec<[f32; 3]> {
    v.solid.iter().filter(|v| v.info == [3, 0, 2, hand]).map(|v| v.pos).collect()
}

// vanilla-extra-maps / 探险地图的物品 / 拿在手里：需求里的"拿在手里展开"：第一人称两只手、主手空着的副手，都画图面
#[test]
fn 第一人称手里展开探险地图() {
    with_mods(concat!(module_path!(), "::第一人称手里展开探险地图"), &[&vanilla_extra::MOD], || {
        let draw = |name: &str, off: bool| {
            let mut s = Stage::new();
            let item = Some(numbered(name, 1));
            let inv = &mut s.c.game.inv;
            inv.selected = 0;
            if off { inv.offhand = item } else { inv.items[0] = item }
            for _ in 0..20 {
                s.c.frame(0.05, &mut Ground, &mut s.fx);
            }
            received(&mut s);
            let (mut gui, mut maps, mut v) = (Gui::new(None, None, "zh_cn"), Maps::default(), Verts::default());
            s.c.entity_vertices(s.c.game.player.pos, &mut v, |_, _, _| (15, 0), Some(&mut gui), &mut maps);
            picture(&v, 1)
        };
        for off in [false, true] {
            let want = draw("filled_map", off);
            assert_eq!(want.len(), 6, "前提：已填地图画一张图面，副手 {off}");
            assert_eq!(draw(EXPLORER, off), want, "画在同样的地方，副手 {off}");
            assert_eq!(draw("stone", off), Vec::<[f32; 3]>::new(), "对照：别的东西没有图面，副手 {off}");
        }
    });
}

/// 给 `names` 这几种物品各配同一个模型：一个朝人的面。样子只能设一次，要在子进程里最先调。
fn same_model(names: &[&str]) {
    let mut v = world::visual::fallback();
    let quad = v.quads.len() as u32;
    let pos = [[0.0, 1.0, 0.5], [0.0, 0.0, 0.5], [1.0, 0.0, 0.5], [1.0, 1.0, 0.5]];
    v.quads.push(world::visual::Quad { pos, uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]], layer: 0, flags: 0, tint: 0xFF_FFFF, pad: 0 });
    let r = world::blocks::reg();
    let ids: Vec<BlockId> = names.iter().map(|n| numbered(n, 0).id).collect();
    for id in &ids {
        let it = r.item_of(*id).expect("应是物品");
        let i = r.items.iter().position(|x| std::ptr::eq(x, it)).expect("应在物品表里");
        v.items[i].quads = vec![quad];
    }
    world::visual::set(v);
    for (id, name) in ids.iter().zip(names) {
        assert_eq!(world::visual::visuals().item(*id).map(|l| l.quads.len()), Some(1), "前提：{name} 有模型");
    }
}

// vanilla-extra-maps / 探险地图的物品 / 没有编号的
//
// 26.3 `FirstPersonHandsAndItemsRenderer`：有 `MAP_ID` 才展开。展开的画手臂、不画物品的模型；普通物品反过来
#[test]
fn 没有编号的地图在手里不展开() {
    with_mods(concat!(module_path!(), "::没有编号的地图在手里不展开"), &[&vanilla_extra::MOD], || {
        same_model(&["stone", "filled_map", EXPLORER]);
        // 第一人称画出来的全部顶点：(位置, 贴图那几项)
        let draw = |name: &str, tag: u32, off: bool| {
            let mut s = Stage::new();
            let item = Some(numbered(name, tag));
            let inv = &mut s.c.game.inv;
            inv.selected = 0;
            if off { inv.offhand = item.clone() } else { inv.items[0] = item.clone() }
            for _ in 0..20 {
                s.c.frame(0.05, &mut Ground, &mut s.fx);
            }
            let inv = &s.c.game.inv;
            assert_eq!(if off { &inv.offhand } else { &inv.items[0] }, &item, "前提：手里还是这一件，编号没变");
            received(&mut s);
            let (mut gui, mut maps, mut v) = (Gui::new(None, None, "zh_cn"), Maps::default(), Verts::default());
            s.c.entity_vertices(s.c.game.player.pos, &mut v, |_, _, _| (15, 0), Some(&mut gui), &mut maps);
            assert!(v.glass.is_empty(), "前提：没有半透明的");
            v.solid.iter().map(|v| (v.pos, v.info)).collect::<Vec<_>>()
        };
        // 图面（`Maps::draw`）、手臂（皮肤）、物品的模型各有几个顶点
        let count = |v: &[([f32; 3], [u32; 4])]| [[3, 0, 2, 1], [0, 0, 1, 1], [1, 0, 1, 1]].map(|info| v.iter().filter(|v| v.1 == info).count());
        for off in [false, true] {
            let stone = draw("stone", 0, off);
            let [picture, arms, model] = count(&stone);
            assert_eq!((picture, model), (0, 6), "前提：普通物品画的是模型，副手 {off}");
            for name in [EXPLORER, "filled_map"] {
                assert_eq!(draw(name, 0, off), stone, "没有编号的 {name} 和普通物品画得一样，副手 {off}");
                let [open, more, model] = count(&draw(name, 1, off));
                assert_eq!((open, model), (6, 0), "对照：有编号的 {name} 画图面，不画模型，副手 {off}");
                assert!(more > arms, "对照：有编号的 {name} 多画了手臂，副手 {off}");
            }
        }
    });
}

// vanilla-extra-maps / 探险地图的物品 / 展示框
#[test]
fn 展示框里的探险地图占满一格() {
    with_mods(concat!(module_path!(), "::展示框里的探险地图占满一格"), &[&vanilla_extra::MOD], || {
        let mut s = Stage::new();
        received(&mut s);
        let (pos, dir) = (IVec3::new(3, 65, 5), 1);
        let cam = pos.as_dvec3() + 0.5 + sim::place::vec(dir).as_dvec3() * 3.0;
        let mut draw = |item: Stack| {
            s.c.game.lv.frames = vec![Frame { pos, dir, glow: false, item: Some(item), rot: 0 }];
            let c = &s.c;
            let p = &c.game.player;
            let forward = -sim::place::vec(dir).as_vec3();
            let scene = Scene { cam, forward, pt: 1.0, lv: &c.game.lv, entities: &c.replica.entities, maps: &c.replica.maps, player: p, first_person: true, home: DVec3::ZERO };
            let (mut gui, mut maps, mut v) = (Gui::new(None, None, "zh_cn"), Maps::default(), Verts::default());
            scene.emit(&mut v, &mut gui, &mut maps, |_, _, _| (15, 0));
            picture(&v, 0)
        };
        assert_eq!(draw(numbered("stone", 0)), Vec::<[f32; 3]>::new(), "对照：别的东西没有图面");
        let v = draw(numbered(EXPLORER, 1));
        assert_eq!(v.len(), 6, "一张图面");
        let (lo, normal) = ((pos.as_dvec3() - cam).as_vec3().to_array(), sim::place::vec(dir).to_array());
        for k in (0..3).filter(|&k| normal[k] == 0) {
            let (min, max) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[k]), b.max(p[k])));
            assert!((min - lo[k]).abs() < 1e-4 && (max - lo[k] - 1.0).abs() < 1e-4, "第 {k} 个方向应从 {} 到 {}，实际 {min} 到 {max}", lo[k], lo[k] + 1.0);
        }
    });
}

// vanilla-extra-maps / 探险地图的物品：需求里的"提示框写编号"
#[test]
fn 探险地图的提示框() {
    with_mods(concat!(module_path!(), "::探险地图的提示框"), &[&vanilla_extra::MOD], || {
        const GRAY: u32 = 0xFFAA_AAAA;
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.locked_maps.insert(1);
        let lock = (gui.tr("filled_map.locked"), GRAY);
        for name in EXPLORER_MAPS {
            // 第一行是名字
            let lines = |tag| stack_lines(&gui, &numbered(name, tag))[1..].to_vec();
            assert_eq!(lines(2), [("#2".to_string(), GRAY)], "{name}");
            assert_eq!(lines(1), [("#1".to_string(), GRAY), lock.clone()], "锁住的 {name}");
            assert_eq!(lines(0), [], "还没有编号的 {name}");
        }
    });
}

// vanilla-extra-maps / 复制、锁住探险地图 / 制图台：地图格里的图交给界面（26.3 `CartographyTableScreen` 按 `map_id` 找图，不看是哪种物品）
#[test]
fn 原料格里探险地图的图交给界面() {
    with_mods(concat!(module_path!(), "::原料格里探险地图的图交给界面"), &[&testai::MOD, &vanilla_extra::MOD], || {
        let hooks = crate::hooks::shared();
        let mut s = Stage::new();
        s.c.game.lv.set_hooks(hooks.clone());
        received(&mut s);
        let seen = Some((s.c.replica.maps.get(1).expect("前提：客户端收到了").version, 0, false));
        let state = world::blocks::reg().default_of(MAP_BENCH).expect("前提：应有测试方块");
        let menu = Menu::Block(IVec3::new(0, 65, 2), MenuTypes::of(&hooks).by_name(MAP_BENCH).expect("前提：应有菜单类型"), state);
        s.w.0.insert(menu.pos().to_array(), state);
        s.c.game.open_menu(menu, state, &mut s.w);
        let mut sc = Screen::try_block(menu, state, &s.c.game.lv, (427.0, 240.0), &[[false; 2]; 4]).expect("登记了界面，应打开");
        sc.c.clone_from(&s.c.game.menu);
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = (427.0, 240.0);
        for (item, want, what) in [(numbered(EXPLORER, 1), seen, "探险地图"), (numbered("paper", 0), None, "对照：纸")] {
            s.c.game.inv.craft[..2].clone_from_slice(&[Some(item), None]);
            // 和 main.rs 一样，画之前叫
            sc.watch_maps(&s.c.game.inv, &s.c.replica.maps);
            let mut cv = Canvas::new(1.0, gui.atlas.white);
            sc.draw(&mut gui, &mut cv, &s.c.game, &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
            assert_eq!(take_seen_maps(), [want, None], "{what}");
        }
    });
}
