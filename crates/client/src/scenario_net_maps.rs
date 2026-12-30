//! 场景测试：地图的画面和标记走包，客户端这一半（openspec 变更 net-maps，`specs/map-sync/spec.md`）。
//! 服务端发什么、发给谁在 `crates/server/tests/scenario/net_maps.rs`。

use crate::camera::Controller;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::{Screen, stack_lines};
use crate::testkit::{Flat, with_mods};
use crate::things::mark_sprite;
use glam::{DVec3, IVec3};
use modtest::testai;
use modtest::testbench::{MAP_BENCH, take_seen_maps};
use protocol::game::hud::{ClientboundMapItemData, MapDecoration, MapPatch};
use server::world::save::{self, LevelData, testkit};
use sim::item::Stack;
use sim::level::Level;
use sim::map::{Map, SIZE};
use sim::menu::MenuTypes;
use sim::player::GameMode;
use sim::uses::Menu;
use std::collections::HashMap;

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
