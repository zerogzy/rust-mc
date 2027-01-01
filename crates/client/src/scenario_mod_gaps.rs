//! 场景测试：模组连着服务器时好不好使（openspec 变更 server-thread-default，`specs/integrated-server/spec.md`
//! 「单人默认在自己的线程上」）。`beside::GAPS` 里删掉一条，就在这里（或者那个模组自己的联机测试里）留一条，免得又坏了。

use glam::{DVec3, IVec3};
use modapi::client::event::ClientBus;
use modapi::client::screen::{Screen, ScreenCmd};
use modapi::client::{ClientContent, GuiGraphics};
use net::Scheme;
use server::DedicatedServer;
use sim::hooks::ModDef;
use sim::item::Stack;

use crate::options::Act;
use crate::scenario_remote_world::{Remote, TempDir, person};
use crate::testkit::with_mods;

const PACKS: &str = "sophisticatedbackpacks";

/// 子进程里只装这一个模组，连同它自带的资源。
fn installed(test: &str, m: &'static ModDef, body: impl FnOnce()) {
    with_mods(test, &[m], || {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled(m.id, modlist::resources(m.id).expect("自带资源"));
        modjar::install(jars).expect("装得上");
        body();
    });
}

/// 只记画了哪些物品。
#[derive(Default)]
struct Items(Vec<Stack>);

impl GuiGraphics for Items {
    fn gui_width(&self) -> i32 {
        427
    }
    fn gui_height(&self) -> i32 {
        240
    }
    fn blit(&mut self, _: &str, _: i32, _: i32, _: f32, _: f32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
    fn blit_sprite(&mut self, _: &str, _: i32, _: i32, _: i32, _: i32, _: u32) {}
    fn text(&mut self, _: &str, _: i32, _: i32, _: u32, _: bool) {}
    fn text_width(&mut self, s: &str) -> i32 {
        s.chars().count() as i32 * 6
    }
    fn fill(&mut self, _: i32, _: i32, _: i32, _: i32, _: u32) {}
    fn item(&mut self, s: &Stack, _: i32, _: i32) {
        self.0.push(s.clone());
    }
}

/// 等模组打开界面。
#[track_caller]
fn opened(r: &mut Remote, server: &mut DedicatedServer, what: &str) -> Box<dyn Screen> {
    let mut got = None;
    r.wait(server, what, |_, r| {
        let cmds = ClientBus::of(&r.c.game.lv.hooks).take_screen_cmds();
        got = cmds.into_iter().find_map(|c| if let ScreenCmd::Open(s) = c { Some(s) } else { None });
        got.is_some()
    });
    got.unwrap()
}

// integrated-server / 单人默认在自己的线程上 / 装着联机时还缺功能的模组：精妙背包不缺了，右键、按键都打得开，看得见里面的东西
#[test]
fn 背包打得开() {
    installed(concat!(module_path!(), "::背包打得开"), &sophisticatedbackpacks::MOD, || {
        let (dir, home) = (TempDir::server(""), TempDir::new());
        let mut server = dir.start_with(crate::hooks::shared());
        crate::scenario_remote_world::no_spawns(&mut server);
        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, crate::hooks::shared());
        r.settle(&mut server);
        let inside = Stack::named("diamond", 1).unwrap();
        person(&mut server, |g| {
            let key = g.lv.hooks.attachment::<sophisticatedbackpacks::packs::Store>("sophisticatedbackpacks:backpacks").expect("模组登记过");
            let store = g.lv.shared.attachments.get_data(key).clone();
            let mut bag = Stack::named(&format!("{PACKS}:backpack"), 1).expect("有这件物品");
            let mut packs = store.lock();
            let i = packs.pack_of(&mut bag).unwrap();
            packs.backpacks[i].items[0] = Some((inside.clone(), 3));
            g.inv.items = [const { None }; 36];
            (g.inv.items[0], g.inv.selected) = (Some(bag), 0);
        });
        r.wait(&mut server, "手里拿着背包", |_, r| r.c.game.inv.selected == 0 && r.c.game.inv.items[0].clone().is_some_and(|s| s.name() == format!("{PACKS}:backpack")));

        let shows = |s: &mut Box<dyn Screen>| {
            assert_eq!(s.id(), format!("{PACKS}:backpack"));
            let mut g = Items::default();
            s.render(&mut g, 0, 0, 0.0);
            g.0.iter().any(|s| s.id == inside.id)
        };
        // 朝天右键，不点到方块
        r.c.game.player.x_rot = -90.0;
        r.alone();
        r.c.act(Act::Use, true);
        r.c.act(Act::Use, false);
        let mut s = opened(&mut r, &mut server, "右键打开背包");
        assert!(shows(&mut s), "右键打开的看得见里面的钻石");
        s.removed();

        let hooks = r.c.game.lv.hooks.clone();
        let key = ClientContent::of(&hooks).keys().iter().find(|k| k.name() == "key.sophisticatedbackpacks.open_backpack").expect("登记过");
        key.press();
        key.release();
        let mut s = opened(&mut r, &mut server, "按键打开背包");
        assert!(shows(&mut s), "按键打开的看得见里面的钻石");
    });
}

/// 一个客户端连着装了同样模组的服务器，站稳了。`body` 拿到客户端、服务器和脚下那一格。
fn joined(test: &str, mods: &[&'static ModDef], body: impl FnOnce(&mut Remote, &mut DedicatedServer, IVec3)) {
    with_mods(test, mods, || {
        let mut jars = modjar::Jars::empty();
        for m in mods {
            if let Some(own) = modlist::resources(m.id) {
                jars.add_bundled(m.id, own);
            }
        }
        modjar::install(jars).expect("装得上");
        let (dir, home) = (TempDir::server(""), TempDir::new());
        let mut server = dir.start_with(crate::hooks::shared());
        crate::scenario_remote_world::no_spawns(&mut server);
        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, crate::hooks::shared());
        let at = r.settle(&mut server);
        body(&mut r, &mut server, at.floor().as_ivec3());
    });
}

/// 放一个方块，等客户端看见。
#[track_caller]
fn put(r: &mut Remote, server: &mut DedicatedServer, p: IVec3, name: &str) {
    let out = server.execute_console(&format!("setblock {} {} {} {name}", p.x, p.y, p.z));
    let there = server.block(p.x, p.y, p.z);
    assert!(there.is_some_and(|b| b != world::AIR), "前提：放上了 {name}：{out:?}");
    r.wait(server, &format!("看见 {name}"), |_, r| r.block(p.to_array()) == there);
}

/// 手里拿着这一件，等客户端也拿着。
#[track_caller]
fn give(r: &mut Remote, server: &mut DedicatedServer, s: Stack) {
    person(server, |g| {
        g.inv.items = [const { None }; 36];
        (g.inv.items[0], g.inv.selected) = (Some(s.clone()), 0);
    });
    r.wait(server, "手里拿着", |_, r| r.c.game.inv.selected == 0 && r.c.game.inv.items[0].clone().is_some_and(|h| h.id == s.id));
}

/// 对着 `to` 按一下右键。
fn click(r: &mut Remote, to: DVec3) {
    let p = &mut r.c.game.player;
    let d = to - (p.pos + DVec3::Y * p.eye_height_target() as f64);
    p.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
    p.x_rot = -d.y.atan2(d.x.hypot(d.z)).to_degrees() as f32;
    r.alone();
    r.c.act(Act::Use, true);
    r.c.act(Act::Use, false);
}

/// 坐上去、按着前进走不动、按一下潜行起来，两边一样。
fn sits(test: &str, m: &'static ModDef, seats: &[&str]) {
    joined(test, &[m], |r, server, feet| {
        for name in seats {
            let home = r.settle(server);
            let p = feet + IVec3::Z * 2;
            put(r, server, p, name);
            assert!(r.c.game.seat.is_none(), "前提：站着");
            // 马桶上高的地方是水箱，要点低一些；椅子太低了会从腿中间穿过去
            let toilet = name.ends_with("toilet");
            let at = p.as_dvec3() + DVec3::new(0.5, if toilet { 0.05 } else { 0.3 }, 0.5);
            if toilet {
                // 空马桶头一下是放水
                click(r, at);
                r.wait(server, "放上水", |_, r| r.c.replica.block_entities.get(p).is_some_and(|b| b.extra.get::<refurbished_furniture::home::Home>().is_some_and(|h| h.amount > 0)));
                assert!(r.c.game.seat.is_none(), "还没坐下");
            }
            click(r, at);
            r.wait(server, &format!("坐上 {name}"), |_, r| r.c.game.seat.is_some());
            let (seat, riding) = person(server, |g| (g.seat.expect("服务器那边也坐着"), g.player.riding)).unwrap();
            assert!(riding, "别人看得见坐姿");
            let mine = r.c.game.seat.unwrap();
            assert_eq!((mine.at, mine.yaw), (seat.at, seat.yaw), "{name}");
            r.c.act(Act::Forward, true);
            for _ in 0..20 {
                r.frame(server);
            }
            r.c.act(Act::Forward, false);
            assert!(r.c.game.player.riding, "{name}：自己也是坐姿");
            assert_eq!(r.pos().floor().as_ivec3().with_y(0), p.with_y(0), "{name}：坐着走不动，在 {}", r.pos());
            // 按下和松开挤在一起，也要起得来
            r.c.act(Act::Sneak, true);
            r.alone();
            r.c.act(Act::Sneak, false);
            r.alone();
            r.wait(server, &format!("从 {name} 上起来"), |_, r| r.c.game.seat.is_none());
            assert!(person(server, |g| g.seat.is_none()).unwrap());
            r.settle(server);
            server.execute_console(&format!("setblock {} {} {} air", p.x, p.y, p.z));
            server.execute_console(&format!("tp Alice {} {} {}", home.x, home.y, home.z));
            r.wait(server, "回到原地", |_, r| r.pos().distance(home) < 0.01);
        }
    });
}

// integrated-server / 单人默认在自己的线程上 / 装着联机时还缺功能的模组：家具不缺坐姿了
#[test]
fn 坐家具() {
    sits(concat!(module_path!(), "::坐家具"), &refurbished_furniture::MOD, &["refurbished_furniture:oak_chair", "refurbished_furniture:white_sofa", "refurbished_furniture:red_stool", "refurbished_furniture:oak_toilet"]);
}

// integrated-server / 单人默认在自己的线程上 / 装着联机时还缺功能的模组：森罗厨房不缺坐姿了
#[test]
fn 坐厨房的凳子() {
    sits(concat!(module_path!(), "::坐厨房的凳子"), &kaleidoscope_cookery::MOD, &["kaleidoscope_cookery:cook_stool_oak", "kaleidoscope_cookery:chair_oak"]);
}

// integrated-server / 单人默认在自己的线程上 / 装着联机时还缺功能的模组：森罗酒馆不缺坐姿了
#[test]
fn 坐酒馆的座位() {
    sits(concat!(module_path!(), "::坐酒馆的座位"), &kaleidoscope_tavern::MOD, &["kaleidoscope_tavern:red_bar_stool", "kaleidoscope_tavern:yellow_sofa"]);
}

// integrated-server / 单人默认在自己的线程上 / 装着联机时还缺功能的模组：家具的扳手不缺了，指得到接线点，点两下连上
#[test]
fn 扳手连线() {
    use refurbished_furniture::home::Home;
    joined(concat!(module_path!(), "::扳手连线"), &[&refurbished_furniture::MOD], |r, server, feet| {
        let (a, b) = (feet + IVec3::new(-1, 0, 2), feet + IVec3::new(1, 0, 2));
        put(r, server, a, "refurbished_furniture:light_electricity_generator");
        put(r, server, b, "refurbished_furniture:light_lightswitch");
        give(r, server, Stack::named("refurbished_furniture:wrench", 1).expect("有扳手"));
        let node = |r: &Remote, p: IVec3| -> Option<Home> { r.c.replica.block_entities.get(p)?.extra.get::<Home>().cloned() };
        r.wait(server, "看得见两个接线点", |_, r| [a, b].iter().all(|&p| node(r, p).is_some_and(|h| h.node > 0)));
        for p in [a, b] {
            click(r, p.as_dvec3() + 0.5);
            r.frame(server);
        }
        r.wait(server, "客户端看见电线", |_, r| node(r, a).is_some_and(|h| h.links == [b.to_array()]) && node(r, b).is_some_and(|h| h.links == [a.to_array()]));
    });
}

// integrated-server / 单人默认在自己的线程上 / 装着联机时还缺功能的模组：沉浸工程、沉浸石油只看手上物品的界面打得开
#[test]
fn 手册勘测结果投影仪() {
    use sim::tech::reservoir::{SCAN_SIZE, Survey};
    let mods = [&modlist::old::IMMERSIVEENGINEERING, &modlist::old::IMMERSIVEPETROLEUM];
    joined(concat!(module_path!(), "::手册勘测结果投影仪"), &mods, |r, server, feet| {
        let sky = feet.as_dvec3() + DVec3::Y * 50.0;
        give(r, server, Stack::named("manual", 1).expect("有手册"));
        click(r, sky);
        r.wait(server, "翻开手册", |_, r| r.c.manual);

        let scan = Survey::Scan { x: 7, z: -9, data: vec![3; SCAN_SIZE * SCAN_SIZE], found: vec![0; (SCAN_SIZE * SCAN_SIZE).div_ceil(64)] };
        let scan = sim::tech::ItemData::Survey(scan);
        give(r, server, Stack::named("survey_result", 1).expect("有勘测结果").with_tech(scan.clone()));
        click(r, sky);
        r.wait(server, "打开勘测结果", |_, r| r.c.survey.is_some());
        assert_eq!(r.c.survey.as_ref().unwrap().tech(), Some(&scan));

        give(r, server, Stack::named("projector", 1).expect("有投影仪"));
        click(r, sky);
        r.wait(server, "打开投影仪", |_, r| r.c.projector == Some(false));
        let settings = sim::tech::projector::Settings { mb: Some("pumpjack".into()), mode: 1, ..Default::default() };
        r.act(::game::Action::Ui(::game::menu::UiAct::Projector { off: false, settings: settings.clone() }));
        r.wait(server, "选好的写回物品", |_, r| r.c.game.inv.items[0].clone().is_some_and(|s| sim::tech::projector::Settings::of(&s) == settings));
    });
}

// integrated-server / 单人默认在自己的线程上 / 装着联机时还缺功能的模组：沉浸工程的工具箱打得开，里面的东西拿得出来；
// 几个人同时开着不串；开着时丢掉就关上，东西不会变成两份
#[test]
fn 工具箱() {
    use ::game::menu::ContainerInput::QuickMove;
    use ::game::{Action, PlayerAct, Someone};
    joined(concat!(module_path!(), "::工具箱"), &[&modlist::old::IMMERSIVEENGINEERING], |r, server, feet| {
        let sky = feet.as_dvec3() + DVec3::Y * 50.0;
        let inside = Stack::named("diamond", 5).unwrap();
        let full = |g: &mut ::game::Game, s: Stack| {
            let mut items = vec![None; sim::tech::toolbox::SLOTS];
            items[16] = Some(s);
            Stack { tag: g.lv.pack(items), ..Stack::named("toolbox", 1).expect("有工具箱") }
        };
        let mine = person(server, |g| full(g, inside.clone())).unwrap();
        give(r, server, mine);
        click(r, sky);
        r.wait(server, "打开工具箱", |_, r| r.c.replica.inventory.menu.id != 0 && r.c.replica.inventory.menu.bag.get(16) == Some(&Some(inside.clone())));

        // 乙也开着他自己的
        let g = server.game_mut();
        let yi = g.join(Someone::new(sim::commands::Me::new("乙", 1), sim::player::GameMode::Survival));
        let other = Stack::named("apple", 2).unwrap();
        g.as_player(yi, |g| {
            // 站到一边：默认落下来的地方可能正好在 Alice 的准星前面，下面那一下右键就点到乙身上
            g.place(feet.as_dvec3() - DVec3::X * 12.0, 0.0, 0.0);
            g.inv.items[0] = Some(full(g, other.clone()));
            assert!(g.open_toolbox(Some(0), &mut crate::testkit::Flat::default()));
        });
        let id = r.c.replica.inventory.menu.id;
        r.act(Action::ContainerClick { container_id: id, slot_num: 16, button_num: 0, input: QuickMove });
        r.wait(server, "钻石挪到物品栏", |_, r| r.c.game.inv.items.iter().flatten().any(|s| s.id == inside.id && s.count == 5));
        let left = person(server, |g| sim::tech::toolbox::contents(&g.lv.packs, &g.inv.items[0].clone().unwrap())).unwrap();
        assert!(left.iter().all(|s| s.is_none()), "写回了物品：{left:?}");
        let his = server.game_mut().as_player(yi, |g| sim::tech::toolbox::contents(&g.lv.packs, &g.inv.items[0].clone().unwrap())).unwrap();
        assert_eq!(his[16], Some(other), "乙的没动");

        // 重新装一箱，开着的时候丢掉，同一刻里再拿
        r.act(Action::ContainerClose { container_id: id });
        r.wait(server, "关上", |s, r| r.c.replica.inventory.menu.id == 0 && person(s, |g| g.menu.menu.is_none()).unwrap());
        let again = person(server, |g| full(g, inside.clone())).unwrap();
        give(r, server, again);
        click(r, sky);
        r.wait(server, "又打开", |_, r| r.c.replica.inventory.menu.bag.get(16) == Some(&Some(inside.clone())));
        let id = r.c.replica.inventory.menu.id;
        person(server, |g| {
            let w = &mut crate::testkit::Flat::default();
            g.act(Action::PlayerAction { action: PlayerAct::DropItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, w);
            assert!(g.inv.items[0].is_none(), "前提：丢掉了");
            g.act(Action::ContainerClick { container_id: id, slot_num: 16, button_num: 0, input: QuickMove }, w);
            assert!(g.inv.items.iter().all(|s| s.is_none()), "拿不到丢掉的那只里的：{:?}", g.inv.items);
        });
        r.wait(server, "界面关掉", |_, r| r.c.replica.inventory.menu.id == 0);
    });
}

// integrated-server / 单人默认在自己的线程上 / 装着联机时还缺功能的模组：沉浸工程的电压表不缺读数了
#[test]
fn 电压表() {
    joined(concat!(module_path!(), "::电压表"), &[&modlist::old::IMMERSIVEENGINEERING], |r, server, feet| {
        let (cap, torch) = (feet + IVec3::Z * 2, feet + IVec3::X * 2);
        put(r, server, cap, "immersiveengineering:capacitor_lv");
        put(r, server, torch, "minecraft:redstone_torch");
        person(server, |g| g.lv.entities.get_mut(&cap).expect("有方块实体").tech.get_or_insert_default().energy = 1234);
        r.wait(server, "收到电容的数据", |_, r| r.c.replica.block_entities.get(cap).is_some_and(|b| b.tech.as_ref().is_some_and(|t| t.energy > 0)));
        let (n, max) = r.volt(cap).energy.unwrap();
        assert!(n == 1234 && max > n, "{n} / {max}");
        assert!(!r.c.game.lv.entities.contains_key(&cap), "算完就拿走");
        assert_eq!(r.volt(torch).redstone, Some(Ok(15)));
    });
}

// cc-system-devices / 声音 / 扬声器：连着服务器也听得到
#[test]
fn 电脑的扬声器() {
    use modapi::client::actions::{ClientAction, StreamCmd};
    joined(concat!(module_path!(), "::电脑的扬声器"), &[&cc_system_devices::MOD], |r, server, _| {
        let hooks = r.c.game.lv.hooks.clone();
        // 模组自己的截图自测：在面前放一台开机就放正弦波的
        crate::modclient::ui_test(&r.c.game.player, &r.c.game.inv, &r.c.game.lv, "cc_system_devices:ccaudio");
        let mut n = 0;
        r.wait(server, "听到样本", |_, _| {
            for a in ClientBus::of(&hooks).take_actions() {
                if let ClientAction::Stream(StreamCmd::Samples { samples, .. }) = a {
                    n += samples.len();
                }
            }
            n >= 48000
        });
    });
}

// integrated-server / 单人默认在自己的线程上 / 装着联机时还缺功能的模组：农夫琐事不缺了，蜂箱里有几只服务端说
#[test]
fn 蜂箱里有几只() {
    installed(concat!(module_path!(), "::蜂箱里有几只"), &farmers_dislikes::MOD, || {
        let (dir, home) = (TempDir::server(""), TempDir::new());
        let mut server = dir.start_with(crate::hooks::shared());
        crate::scenario_remote_world::no_spawns(&mut server);
        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, crate::hooks::shared());
        let at = r.settle(&mut server);
        // 夜里蜜蜂不出来
        server.execute_console("time set midnight");
        let p = (at + DVec3::Z * 3.0).floor().as_ivec3();
        let IVec3 { x, y, z } = p;
        server.execute_console(&format!("setblock {x} {y} {z} beehive"));
        assert_eq!(farmers_dislikes::animals::care_of(p)[0], 0, "前提：还没说过");
        person(&mut server, |g| {
            let hive = sim::mob::bee::Hive { bees: vec![sim::mob::bee::Guest { min: u32::MAX, ..Default::default() }; 2], ..Default::default() };
            g.mobs.hives.insert(p, hive);
        });
        r.wait(&mut server, "客户端知道里面有两只", |_, _| farmers_dislikes::animals::care_of(p)[0] == 2);
    });
}
