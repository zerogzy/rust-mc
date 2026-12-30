//! 场景测试：农夫琐事2（openspec 变更 farmers-dislikes-mod）要用到客户端的两条：联机时点奶桶、鸡笼界面里的鸡。
//! 别的在 `mods/farmers_dislikes/tests/`。每个测试在子进程里装上这个模组（[`installed`]）。

use ::game::{Action, NoHost, Pointed};
use farmers_dislikes::animals::{self, pail_of};
use glam::{DVec3, IVec3};
use modapi::client::GuiGraphics;
use modapi::client::menu::{MenuScreens, MenuView};
use net::Scheme;
use sim::collide::BlockHit;
use sim::item::Stack;
use sim::menu::MenuTypes;
use sim::mob::Kind;
use sim::player::GameMode;
use sim::uses::Menu;

use crate::gui::screen::Screen;
use crate::options::Act;
use crate::scenario_remote_world::{Remote, TempDir, person};
use crate::testkit::{Flat, with_mods};

const ID: &str = "farmers_dislikes";

fn installed(test: &str, body: impl FnOnce()) {
    with_mods(test, &[&farmers_dislikes::MOD], || {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled(ID, farmers_dislikes::RESOURCES);
        modjar::install(jars).expect("装得上");
        body();
    });
}

fn own(name: &str) -> String {
    format!("{ID}:{name}")
}

// farmers-dislikes / 挤奶 / 联机时看得到、点得了桶
#[test]
fn 联机时点得了桶() {
    installed(concat!(module_path!(), "::联机时点得了桶"), || {
        let (dir, home) = (TempDir::server(""), TempDir::new());
        let mut server = dir.start_with(crate::hooks::shared());
        crate::scenario_remote_world::no_spawns(&mut server);
        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, crate::hooks::shared());
        let at = r.settle(&mut server);
        server.execute_console("gamemode survival Alice");
        // 牛肚子下面放一桶两份的奶，再把牛牵走，免得挡着
        let cow = person(&mut server, |g| {
            let cow = g.mobs.spawn(Kind::Cow, at + DVec3::Z * 1.5, false, false);
            animals::trust(g.mobs.get_mut(cow).unwrap());
            cow
        });
        let cow = cow.expect("Alice 在世界里");
        // 刚生成的还没落地，悬空的牛肚子下面不让放桶
        r.wait(&mut server, "牛站稳", |s, _| person(s, |g| g.mobs.get(cow).is_some_and(|m| m.on_ground)) == Some(true));
        person(&mut server, |g| {
            (g.inv.items[0], g.inv.selected, g.player.crouching) = (Stack::named(&own("partial_milk_bucket_2"), 1), 0, true);
            // 借一个临时世界点：她身边两层是空的，脚下是石头
            let p = at.floor().as_ivec3();
            let air = (-4..=4).flat_map(|x| (-4..=4).flat_map(move |z| [0, 1].map(|y| (p + IVec3::new(x, y, z)).to_array()))).map(|p| (p, world::AIR));
            g.act(Action::Interact { entity: Pointed::Mob(cow), location: DVec3::ZERO }, &mut Flat(air.collect()));
            g.player.crouching = false;
            g.inv.items[0] = Stack::named("glass_bottle", 1);
            g.mobs.list.retain(|m| m.id != cow);
        });
        let kind = Kind::named(&own("milk_pail")).expect("模组登记过");
        let seen = |r: &Remote| r.c.replica.entities.mobs().iter().find(|m| m.kind == kind).map(|m| (m.id, m.pos, pail_of(m).milk));
        r.wait(&mut server, "看见桶和里面两份奶", |_, r| seen(r).is_some_and(|p| p.2 == 2) && r.c.game.player.mode == GameMode::Survival && r.c.game.inv.items[0].clone().is_some_and(|s| s.name() == "glass_bottle"));

        let (id, pos, _) = seen(&r).unwrap();
        let look = pos + DVec3::Y * 0.25 - (r.c.game.player.pos + DVec3::Y * r.c.game.player.eye_height as f64);
        (r.c.game.player.y_rot, r.c.game.player.x_rot) = ((-look.x).atan2(look.z).to_degrees() as f32, (-look.y).atan2(look.x.hypot(look.z)).to_degrees() as f32);
        r.alone();
        r.c.act(Act::Use, true);
        r.c.act(Act::Use, false);
        r.wait(&mut server, "桶里少一份，他多了一瓶", |_, r| seen(r).is_some_and(|p| p.2 == 1) && r.c.game.inv.items[0] == Stack::named(&own("milk_bottle"), 1));
        let real = person(&mut server, |g| (pail_of(g.mobs.get(id).expect("桶还在")).milk, g.inv.items[0].clone()));
        assert_eq!(real, Some((1, Stack::named(&own("milk_bottle"), 1))), "服务端也是");
    });
}

/// 只记画了哪些字、哪些 16×16 的格子底。
#[derive(Default)]
struct Texts(Vec<String>, Vec<(i32, i32)>);

impl GuiGraphics for Texts {
    fn gui_width(&self) -> i32 {
        427
    }
    fn gui_height(&self) -> i32 {
        240
    }
    fn blit(&mut self, _: &str, _: i32, _: i32, _: f32, _: f32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
    fn blit_sprite(&mut self, _: &str, _: i32, _: i32, _: i32, _: i32, _: u32) {}
    fn text(&mut self, s: &str, _: i32, _: i32, _: u32, _: bool) {
        self.0.push(s.to_owned());
    }
    fn text_width(&mut self, _: &str) -> i32 {
        0
    }
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, _: u32) {
        if (x1 - x0, y1 - y0) == (16, 16) {
            self.1.push((x0, y0));
        }
    }
}

// mod-menus / 界面里画动物和自己的字 / 鸡笼界面
#[test]
fn 鸡笼界面() {
    installed(concat!(module_path!(), "::鸡笼界面"), || {
        let hooks = crate::hooks::shared();
        let key = MenuTypes::of(&hooks).by_name(&own("chicken_cage")).expect("鸡笼有菜单");
        // 带着 `tag` 的笼子放到地上，打开它
        let open = |tag: u32| {
            let mut w = Flat::default();
            let mut g = ::game::Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
            g.lv.set_hooks(hooks.clone());
            g.mobs.set_hooks(hooks.clone());
            g.inv = Default::default();
            g.inv.items[g.inv.selected] = Stack::named(&own("chicken_cage"), 1).map(|s| Stack { tag, ..s });
            let floor = IVec3::new(2, 63, 0);
            let hit = BlockHit { pos: floor, normal: IVec3::Y, point: floor.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
            g.act(Action::UseItemOn { hit }, &mut w);
            g.tick(&mut w, &mut NoHost::default());
            let p = floor + IVec3::Y;
            let b = g.lv.entities.get(&p).cloned();
            let id = sim::Blocks::block(&w, p.x, p.y, p.z);
            let mut sc = Screen::try_block(Menu::Mod(p, key), id, &g.lv, (427.0, 240.0), &[[false; 2]; 4]).expect("有界面");
            sc.watch(b.clone());
            let b = b.expect("笼子有方块实体");
            let mut texts = Texts::default();
            let look = MenuScreens::get(&hooks, key).expect("登记过界面");
            (look.labels.expect("有自己的字"))(&mut texts, &MenuView { left: 0, top: 0, items: &b.items, extra: &b.extra });
            assert_eq!(texts.1, [(24, 31), (60, 31), (96, 31)], "三个格子的底画在放东西的地方");
            (sc.portrait().map(|p| p.1), texts.0)
        };
        let fed = |t: &[String]| t.iter().filter(|s| s.contains("gui.hunger_")).cloned().collect::<Vec<_>>();
        // 饱 5 分（满的）、4 点血
        let (hen, texts) = open(1 << 31 | 5 << 8 | 8);
        assert_eq!((hen, fed(&texts)), (Some(Kind::Chicken), vec!["farmers_dislikes.gui.hunger_full".to_owned()]));
        let (hen, texts) = open(0);
        assert_eq!((hen, fed(&texts)), (None, vec![]));
        assert_eq!(texts.len(), 3, "三个格子的名字：{texts:?}");
    });
}

/// 点一下面前的方块；`w` 是临时世界。
fn click(g: &mut ::game::Game, w: &mut Flat, pos: IVec3) {
    let point = pos.as_dvec3() + DVec3::new(0.5, 0.5, 0.0);
    g.act(Action::UseItemOn { hit: BlockHit { pos, normal: IVec3::NEG_Z, point, inside: false } }, w);
}

// vanilla-extra-potions / 装水和倒水：两个模组都装着时，水瓶是装着水的 `potion`，农夫琐事2 的配方和放着的桶都认它
#[test]
fn 原版水瓶当水瓶用() {
    let vanilla = modlist::ALL.iter().copied().find(|m| m.id == "vanilla_extra").expect("模组列表里应有它");
    with_mods(concat!(module_path!(), "::原版水瓶当水瓶用"), &[&farmers_dislikes::MOD, vanilla], || {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled(ID, farmers_dislikes::RESOURCES);
        modjar::install(jars).expect("装得上");
        let water = modapi::water_bottle().expect("有水瓶");
        assert_eq!(water.name(), "potion", "前提：给的是原版的水瓶");
        let craft = |bottle: Stack| {
            let mut grid = [const { None }; 9];
            (grid[0], grid[4]) = (Stack::named("sugar", 1), Some(bottle));
            sim::rules::rules().craft(&grid, 3)
        };
        assert_eq!(craft(water.clone()).map(|s| s.name()), Some(own("sugar_syrup").as_str()));
        let other = modapi::Potion::parse("minecraft:awkward").expect("有粗制的药水").stack(water.id, 1);
        assert_eq!(craft(other), None, "别的药水不行");

        // 放着的水桶（两份）：舀一瓶，再倒回去
        let pos = IVec3::new(0, 64, 2);
        let reg = world::blocks::reg();
        let empty = reg.default_of(&own("placed_bucket")).expect("有放着的桶");
        let bucket = |n: &str| reg.with(reg.with(empty, "content", "water"), "level", n);
        assert_ne!(bucket("1"), bucket("2"), "前提：分得出几份");
        let mut w = Flat([(pos.to_array(), bucket("2"))].into_iter().collect());
        let mut g = ::game::Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        g.inv.items = [const { None }; 36];
        g.inv.items[0] = Stack::named("glass_bottle", 1);
        click(&mut g, &mut w, pos);
        assert_eq!(g.inv.items[0], Some(water), "舀出来的是原版的水瓶");
        assert_eq!(w.0[&pos.to_array()], bucket("1"));
        click(&mut g, &mut w, pos);
        assert_eq!(g.inv.items[0], Stack::named("glass_bottle", 1), "倒回去");
        assert_eq!(w.0[&pos.to_array()], bucket("2"));
    });
}
