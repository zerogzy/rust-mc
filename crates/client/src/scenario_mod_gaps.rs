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
        self.0.push(*s);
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
        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, crate::hooks::shared());
        r.settle(&mut server);
        let inside = Stack::named("diamond", 1).unwrap();
        person(&mut server, |g| {
            let key = g.lv.hooks.attachment::<sophisticatedbackpacks::packs::Store>("sophisticatedbackpacks:backpacks").expect("模组登记过");
            let store = g.lv.attachments.get_data(key).clone();
            let mut bag = Stack::named(&format!("{PACKS}:backpack"), 1).expect("有这件物品");
            let mut packs = store.lock();
            let i = packs.pack_of(&mut bag).unwrap();
            packs.backpacks[i].items[0] = Some((inside, 3));
            g.inv.items = [None; 36];
            (g.inv.items[0], g.inv.selected) = (Some(bag), 0);
        });
        r.wait(&mut server, "手里拿着背包", |_, r| r.c.game.inv.selected == 0 && r.c.game.inv.items[0].is_some_and(|s| s.name() == format!("{PACKS}:backpack")));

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

// integrated-server / 单人默认在自己的线程上 / 装着联机时还缺功能的模组：农夫琐事不缺了，蜂箱里有几只服务端说
#[test]
fn 蜂箱里有几只() {
    installed(concat!(module_path!(), "::蜂箱里有几只"), &farmers_dislikes::MOD, || {
        let (dir, home) = (TempDir::server(""), TempDir::new());
        let mut server = dir.start_with(crate::hooks::shared());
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
