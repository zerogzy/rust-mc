//! 家具原 jar 走兼容桥的试玩（openspec 变更 compat-bridge-3，design.md D10）。要 `run/mods/` 里有 Macaw 家具的 jar，`--mods` 里
//! 不写 `mcwfurnitures`；没走桥算出错。
//!
//! - `--ui-test bridge-play:furniture`：放下抽屉柜台，右键打开，按住 Shift 左键把快捷栏的 5 个圆石放进去，关上，再打开，圆石还在；
//!   界面开着截图；
//! - `--ui-test bridge-play:seat`：放下椅子和沙发，右键椅子坐下，按潜行起来，再坐沙发，坐着截图；
//! - `--ui-test bridge-play:chest-screen`：打开 `mcwfurnitures:example_chest`，界面由 jar 的 Java 代码画，开着截图。jar 里没有方块打开
//!   它；它的 `stillValid` 认的是 (0, 0, 0) 的橡木抽屉，所以在那里铺一层石头、放一个抽屉、站在旁边。
//!
//! 每一步核对结果，出过错时配 `--out` 截完图以退出码 1 退出。

use crate::App;
use crate::bridge_play::aim;
use crate::options::Act;
use glam::{DVec3, IVec3};
use sim::player::GameMode;
use sim::uses::Menu;

const COUNTER: IVec3 = IVec3::new(0, 64, 0);
const CHAIR: IVec3 = IVec3::new(0, 64, 0);
const COUCH: IVec3 = IVec3::new(3, 64, 0);
const DRAWER: IVec3 = IVec3::ZERO;
/// 一步最多等几刻。
const LIMIT: u64 = 40;

#[derive(Clone, Copy, Debug)]
enum Step {
    /// 拿快捷栏第几格的方块，点下面那格的顶面放到这一格；放完应该是这个方块。
    Place(usize, IVec3, &'static str),
    /// 空手右键这一格。
    Use(IVec3),
    /// 这一格的箱子界面应该开着，三排。
    Opened(IVec3),
    /// 按住 Shift 左键点快捷栏里的圆石。
    Put(IVec3),
    /// 关上界面。
    Close,
    /// 方块实体里应该有这么多圆石，界面里也看得到。
    Holds(IVec3, u32),
    /// 应该坐在一个 Java 的实体上，离方块底面这么高。
    Seated(IVec3, f64),
    /// 按下、放开潜行。
    Sneak(bool),
    /// 应该没坐着。
    Stood,
    /// 在 (0, 0, 0) 放一个抽屉，人站到旁边。测试世界的地面下面是空的，要先铺一层石头，不然人会掉下去。
    Cellar,
    /// 直接打开 `example_chest`。
    ShowChest,
    /// 过几刻以后，`example_chest` 还开着，63 个格子。
    ChestStays(u64),
}

pub(crate) struct Furniture {
    script: Vec<Step>,
    at: usize,
    last: u64,
    /// 这一步从第几刻开始。
    since: Option<u64>,
    done: Option<u64>,
    shot: bool,
    pub errors: u32,
}

/// 这几个步骤名归这里管。
pub(crate) fn mine(step: &str) -> bool {
    ["furniture", "seat", "chest-screen"].contains(&step)
}

impl App {
    pub(crate) fn furniture_start(&mut self, step: &str) -> Furniture {
        use Step::*;
        let (counter, chair, couch) = ("mcwfurnitures:oak_drawer_counter", "mcwfurnitures:oak_chair", "mcwfurnitures:black_couch");
        let (items, script): (&[&str], _) = match step {
            "furniture" => (
                &[counter, "cobblestone"],
                vec![Place(0, COUNTER, counter), Use(COUNTER), Opened(COUNTER), Put(COUNTER), Close, Holds(COUNTER, 5), Use(COUNTER), Opened(COUNTER), Holds(COUNTER, 5)],
            ),
            "seat" => (
                &[chair, couch],
                vec![
                    Place(0, CHAIR, chair),
                    Place(1, COUCH, couch),
                    Use(CHAIR),
                    Seated(CHAIR, 0.7),
                    Sneak(true),
                    Stood,
                    Sneak(false),
                    Use(COUCH),
                    Seated(COUCH, 0.4),
                ],
            ),
            _ => (&["mcwfurnitures:oak_drawer", "cobblestone"], vec![Cellar, ShowChest, ChestStays(20)]),
        };
        let mut errors = self.bridge_ready(items);
        if !jvmbridge::started() {
            eprintln!("家具试玩：JVM 没启动，家具不是走桥的（--mods 里不要写 mcwfurnitures）");
            errors += 1;
        }
        let c = &mut self.camera;
        for s in c.game.inv.items.iter_mut().flatten().filter(|s| s.name() == "cobblestone") {
            s.count = 5;
        }
        Furniture { script, at: 0, last: u64::MAX, since: None, done: None, shot: false, errors }
    }

    /// 每帧调一次；一刻只走一步。
    pub(crate) fn furniture_play(&mut self, p: &mut Furniture) {
        let t = self.camera.game.ticks;
        // 等地面加载好再开始
        if t == p.last || t < 20 || self.load_done.is_none() {
            return;
        }
        p.last = t;
        let Some(&step) = p.script.get(p.at) else { return self.furniture_end(p, t) };
        let Some(since) = p.since else {
            p.since = Some(t);
            return self.furniture_do(step);
        };
        // 按下以后过几刻再核对，没到的等到超时
        if t < since + 4 {
            return;
        }
        match self.furniture_check(step, t - since) {
            Ok(true) => println!("家具试玩 第 {} 步 {step:?} 对", p.at + 1),
            Ok(false) if t < since + LIMIT => return,
            Ok(false) => {
                eprintln!("家具试玩：第 {} 步 {step:?} 等了 {LIMIT} 刻不对，{}", p.at + 1, self.furniture_state());
                p.errors += 1;
            }
            Err(e) => {
                eprintln!("家具试玩：第 {} 步 {step:?}，{e}", p.at + 1);
                p.errors += 1;
            }
        }
        p.since = None;
        p.at += 1;
    }

    fn furniture_do(&mut self, step: Step) {
        let stand = |q: IVec3| DVec3::new(q.x as f64 + 0.5, 64.0, q.z as f64 + 2.5);
        let c = &mut self.camera;
        match step {
            Step::Place(slot, q, _) => {
                c.game.inv.selected = slot;
                aim(c, stand(q), q.as_dvec3() + DVec3::new(0.5, -0.01, 0.5));
                c.act(Act::Use, true);
                c.act(Act::Use, false);
            }
            Step::Use(q) => {
                c.game.inv.selected = 8;
                aim(c, stand(q), q.as_dvec3() + DVec3::new(0.5, 0.4, 0.5));
                c.act(Act::Use, true);
                c.act(Act::Use, false);
            }
            Step::Put(q) => _ = self.shift_click_cobblestone(q),
            Step::Close => self.close_screen(),
            Step::Sneak(on) => _ = c.act(Act::Sneak, on),
            Step::Cellar => {
                let mut list = Vec::new();
                for (x, y, z) in (-2..=2).flat_map(|x| (-1..=3).flat_map(move |y| (-1..=4).map(move |z| (x, y, z)))) {
                    list.push(([x, y, z], if y < 0 { world::STONE } else { world::AIR }));
                }
                if let Some(id) = world::blocks::reg().default_of("mcwfurnitures:oak_drawer") {
                    list.push((DRAWER.to_array(), id));
                }
                aim(c, DVec3::new(0.5, 0.0, 2.5), DVec3::new(0.5, 0.5, 0.5));
                c.game.player.flying = true;
                self.streamer.set_blocks(&list);
            }
            Step::ShowChest => {
                let id = "mcwfurnitures:example_chest";
                let key = modapi::MenuTypes::of(&c.game.lv.hooks).by_name(id);
                if let Some(k) = key.filter(|_| jvmbridge::show_menu(id)) {
                    self.open_block(Menu::Mod(DRAWER, k));
                }
            }
            Step::Opened(_) | Step::Holds(..) | Step::Seated(..) | Step::Stood | Step::ChestStays(_) => {}
        }
    }

    /// 这一步的结果对不对；Err = 不用再等了。
    fn furniture_check(&self, step: Step, waited: u64) -> Result<bool, String> {
        let screen = self.gui.as_ref().and_then(|g| g.screen.as_ref());
        let game = &self.camera.game;
        let stones = |q: IVec3| game.lv.entities.get(&q).map_or(0, |b| b.items.iter().flatten().filter(|s| s.name() == "cobblestone").map(|s| s.count as u32).sum::<u32>());
        Ok(match step {
            Step::Place(_, q, want) => {
                let id = self.streamer.block(q.x, q.y, q.z).unwrap_or(world::AIR);
                world::blocks::reg().block_ident(id).as_str() == want
            }
            // 结果由下一步核对
            Step::Use(_) | Step::Sneak(_) => true,
            Step::Opened(q) => match screen {
                Some(s) if s.menu != Some(Menu::Chest(q, None)) => return Err(format!("打开的是 {:?}，应是 {q} 的箱子界面", s.menu)),
                Some(s) if s.chest_rows() != 3 => return Err(format!("界面有 {} 排，应是 3 排", s.chest_rows())),
                Some(_) => true,
                None => false,
            },
            Step::Put(q) => stones(q) == 5 && game.inv.items.iter().flatten().all(|s| s.name() != "cobblestone"),
            Step::Close => screen.is_none(),
            Step::Holds(q, n) => stones(q) == n,
            Step::Seated(q, up) => {
                let at = q.as_dvec3() + DVec3::new(0.5, up, 0.5);
                match game.seat {
                    Some(s) if s.entity.is_none() || s.at.distance(at) > 1e-6 => return Err(format!("坐在 {} 的实体 {:?} 上，应在 {at}", s.at, s.entity)),
                    // 坐稳了：过半秒还在，脚在实体下面 0.6 格
                    Some(_) => waited >= 10 && game.player.pos.distance(at - DVec3::Y * 0.6) < 0.01,
                    None if waited >= 10 => return Err("没坐着".into()),
                    None => false,
                }
            }
            Step::Stood => game.seat.is_none(),
            Step::Cellar => {
                let id = self.streamer.block(DRAWER.x, DRAWER.y, DRAWER.z).unwrap_or(world::AIR);
                waited >= 10 && world::blocks::reg().block_ident(id).as_str() == "mcwfurnitures:oak_drawer" && game.player.pos.distance(DVec3::new(0.5, 0.0, 2.5)) < 0.5
            }
            Step::ShowChest => screen.is_some_and(|s| matches!(s.menu, Some(Menu::Mod(DRAWER, _)))),
            Step::ChestStays(n) => match screen {
                Some(s) if s.slot_count() != 63 => return Err(format!("界面有 {} 个格子，应是 63 个", s.slot_count())),
                Some(_) => waited >= n,
                None => return Err("界面自己关上了".into()),
            },
        })
    }

    fn furniture_state(&self) -> String {
        let s = self.gui.as_ref().and_then(|g| g.screen.as_ref());
        let game = &self.camera.game;
        format!("界面 {:?}，座位 {:?}，玩家在 {}", s.map(|s| s.menu), game.seat.map(|s| (s.at, s.entity)), game.player.pos)
    }

    /// 做完：界面开着、坐着的原样截图。
    fn furniture_end(&mut self, p: &mut Furniture, t: u64) {
        if self.camera.game.player.mode != GameMode::Creative {
            self.camera.game.player.set_mode(GameMode::Creative);
        }
        let done = *p.done.get_or_insert(t);
        if t < done + 40 || p.shot {
            return;
        }
        p.shot = true;
        println!("家具试玩 做完 {} 步，出错 {} 处，{}", p.at, p.errors, self.furniture_state());
        self.renderer.as_mut().unwrap().want_shot();
    }
}
