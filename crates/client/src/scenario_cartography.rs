//! 场景测试：连着专用服务器用制图台（openspec 变更 vanilla-extra-cartography，`specs/vanilla-extra-cartography/spec.md`）。
//! 单人的规则、界面的样子在模组的场景测试 `mods/vanilla_extra/tests/scenario/cartography.rs`、`cartography_screen.rs`。

use ::game::inventory::Slot;
use ::game::menu::{ContainerInput, SlotRef};
use ::game::{Action, Game};
use glam::{DVec3, IVec3};
use net::Scheme;
use server::DedicatedServer;
use sim::item::Stack;
use sim::map::Map;
use sim::menu::MenuTypes;
use sim::uses::Menu;

use crate::options::Act;
use crate::scenario_remote_world::{self as remote, Remote, TempDir};
use crate::testkit::with_mods;

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

/// 物品栏里地图的编号，排好序。
fn maps(g: &Game) -> Vec<u32> {
    let mut v: Vec<u32> = g.inv.items.iter().flatten().filter(|s| s.name() == "filled_map").map(|s| s.tag).collect();
    v.sort();
    v
}

/// 菜单里快捷栏的第一格：0、1 是原料，2 是结果，3 起是背包 27 格，30 起是快捷栏。
const HOTBAR: i16 = 30;

/// Shift 点菜单里第 `slot` 格。
fn shift(r: &mut Remote, slot: i16) {
    let container_id = r.c.game.menu.id;
    r.act(Action::ContainerClick { container_id, slot_num: slot, button_num: 0, input: ContainerInput::QuickMove });
}

/// 把快捷栏第 `map`、`with` 格的东西 Shift 进原料格，Shift 点结果；等服务器和客户端的物品栏里都有编号 `new` 的地图、
/// 两个原料格都空了。
#[track_caller]
fn make(r: &mut Remote, server: &mut DedicatedServer, map: i16, with: i16, new: u32) {
    for slot in [HOTBAR + map, HOTBAR + with] {
        shift(r, slot);
    }
    r.wait(server, "客户端看得到结果", |_, r| r.c.game.menu.get(&r.c.game.inv, SlotRef::Result).is_some());
    shift(r, 2);
    let done = |g: &Game| maps(g).contains(&new) && g.inv.craft[..2] == [const { None }; 2];
    r.wait(server, &format!("两边都拿到了 {new} 号地图"), |s, r| remote::person(s, |g| done(g)) == Some(true) && maps(&r.c.game).contains(&new));
}

/// 能力 vanilla-extra-cartography / 需求「制图台做什么」 / 场景「专用服务器」
#[test]
fn 专用服务器() {
    let vanilla_extra = modlist::ALL.iter().copied().find(|m| m.id == "vanilla_extra").expect("模组列表里应有它");
    with_mods(concat!(module_path!(), "::专用服务器"), &[vanilla_extra], || {
        let hooks = crate::hooks::shared();
        let key = MenuTypes::of(&hooks).by_name("minecraft:cartography_table").expect("应有制图台的菜单类型");
        let table = world::blocks::reg().default_of("cartography_table").expect("应有制图台");
        let (dir, home) = (TempDir::server("gamemode=survival"), TempDir::new());
        let mut server = dir.start_with(hooks.clone());
        crate::scenario_remote_world::no_spawns(&mut server);
        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, hooks.clone());
        let at = r.settle(&mut server).floor().as_ivec3() + IVec3::new(0, 1, 2);
        let out = server.execute_console(&format!("setblock {} {} {} cartography_table", at.x, at.y, at.z));
        assert_eq!(server.block(at.x, at.y, at.z), Some(table), "前提：放上了：{out:?}");

        // 1 号第 0 级，2 号第 2 级，都画过；手上（第 0 格）空着，图不会接着画
        let mut drawn = [Map::new(0.5, 0.5, 0), Map::new(0.5, 0.5, 2)];
        for (n, m) in drawn.iter_mut().enumerate() {
            m.pixels.iter_mut().enumerate().for_each(|(i, p)| *p = ((i + n) % 50) as u8 + 4);
        }
        let pixels = drawn[1].pixels.clone();
        let old = server.game_mut().lv.maps.len() as u32;
        assert_eq!(old, 0, "前提：世界里还没有地图");
        for m in drawn {
            server.game_mut().lv.add_map(m);
        }
        remote::person(&mut server, |g| {
            g.inv = Default::default();
            let map = |tag| st("filled_map", 1).map(|s| Stack { tag, ..s });
            g.inv.items[1..5].clone_from_slice(&[map(1), st("paper", 1), map(2), st("glass_pane", 1)]);
        })
        .expect("Alice 在服务器的世界里");
        r.wait(&mut server, "看得见制图台，物品栏到了", |_, r| r.block(at.to_array()) == Some(table) && r.c.game.inv.selected == 0 && maps(&r.c.game) == [1, 2]);

        // 准星对准它，按一下使用键
        let p = &mut r.c.game.player;
        let d = at.as_dvec3() + 0.5 - (p.pos + DVec3::Y * p.eye_height_target() as f64);
        (p.y_rot, p.x_rot) = ((-d.x).atan2(d.z).to_degrees() as f32, (-d.y).atan2(d.x.hypot(d.z)).to_degrees() as f32);
        r.alone();
        r.c.act(Act::Use, true);
        r.c.act(Act::Use, false);
        r.wait(&mut server, "客户端开着制图台的界面", |_, r| r.c.game.menu.menu == Some(Menu::Block(at, key, table)));

        make(&mut r, &mut server, 1, 2, 3);
        make(&mut r, &mut server, 3, 4, 4);

        // 物品栏里地图的编号（带着标记位的不等于 3、4）；3 号、4 号的（比例, 锁没锁）；4 号的画面和 2 号一样
        let state = |server: &mut DedicatedServer| {
            let have = remote::person(server, |g| maps(g)).expect("Alice 在服务器的世界里");
            let lv = &server.game_mut().lv;
            let of = |id: u32| lv.map(id).map(|m| (m.scale, m.locked));
            (have, of(3), of(4), lv.map(4).is_some_and(|m| m.pixels == pixels))
        };
        let want = (vec![3, 4], Some((1, false)), Some((2, true)), true);
        assert_eq!(state(&mut server), want, "关服务器之前");

        // 关掉会存盘；同一个目录再开
        server.halt();
        drop(server);
        drop(r);
        let mut server = dir.start_with(hooks.clone());
        crate::scenario_remote_world::no_spawns(&mut server);
        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, hooks);
        assert_eq!(state(&mut server), want, "再打开以后");
        r.wait(&mut server, "客户端的物品栏里也是这两张", |_, r| maps(&r.c.game) == [3, 4]);
        r.wait(&mut server, "客户端知道比例和锁没锁", |_, r| {
            let of = |id| r.c.replica.maps.get(id).map(|m| (m.scale, m.locked));
            (of(3), of(4)) == (Some((1, false)), Some((2, true)))
        });
    });
}
