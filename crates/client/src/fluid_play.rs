//! 模组流体的展示和试玩（openspec 变更 mod-fluids 任务 4.3）。只有 `--ui-test` 的参数以 `fluids` 开头时才装测试流体
//! （[`test_mods`]）。
//! - `fluids:show`：一排五种（糖浆、泉水、没登记画面的胶水、水、岩浆），每种从近到远是：摆开的流动（量从 8 往下降）、
//!   隔着玻璃的一格源、单独一格源。状态直接写进世界，不流动。
//! - `fluids-play:<pour|scoop|walk>`：走真实键盘鼠标同一条路（`App::bind_event`：右键同一次里按下松开、前进键按住）。
//!   `pour`：生存模式拿糖浆桶右键地面，等它流开，截图；`scoop`：再拿手里的空桶右键源，等流开的退掉，截图；
//!   `walk`：站在两格深的糖浆里往前走 40 刻，第三人称截图。
//!
//! 每一步打印做了什么；和规格不一样时（没倒出来、没舀回来、走得不对）配 `--out` 截完图以退出码 1 退出。

use crate::camera::CameraType;
use crate::{Act, App, GameMode};
use glam::{DVec3, IVec3};
use sim::hooks::ModDef;
use sim::item::Stack;
use world::AIR;
use world::blocks::reg;

const SYRUP: &str = "rmc_test_fluid:syrup";
const BUCKET: &str = "rmc_test_fluid:syrup_bucket";
/// 糖浆倒在这一格。
const AT: IVec3 = IVec3::new(0, 64, 0);
/// 流开、退掉各等多少刻：糖浆 10 刻走一格，最多走三格，退掉时每格要降好几次。
const SETTLE: u64 = 160;
/// 泡着走多少刻。
const WALK: u64 = 40;

/// 命令行是流体的视图时要另外装的模组。
pub(crate) fn test_mods() -> &'static [&'static ModDef] {
    static FLUIDS: [&ModDef; 1] = [&modtest::testfluid::MOD];
    let mut args = std::env::args().skip_while(|a| a != "--ui-test").skip(1);
    if args.next().is_some_and(|m| m.starts_with("fluids")) { &FLUIDS } else { &[] }
}

/// 模组登记的流体画面，按编号给烘焙用。
pub(crate) fn sprites(kind: u8) -> Option<assets::bake::FluidSprites> {
    let hooks = crate::hooks::shared();
    modapi::client::fluid::FluidModels::of(&hooks).get(kind).map(|m| assets::bake::FluidSprites { still: m.still.clone(), flowing: m.flowing.clone(), overlay: m.overlay.clone(), tint: m.tint })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// 右键地面（倒）或者源（舀）。
    Pour,
    Scoop,
    Walk,
}

/// 试玩的进度。
pub(crate) struct FluidPlay {
    script: Vec<Step>,
    at: usize,
    last: u64,
    /// 这一步的动作做了的那一刻。
    acted: Option<u64>,
    from: DVec3,
    done: bool,
    pub(crate) errors: u32,
}

/// 玩家站到 `stand`，看向 `target`。
fn aim(c: &mut crate::Controller, stand: DVec3, target: DVec3) {
    c.game.player.pos = stand;
    let d = target - (stand + DVec3::Y * c.game.player.eye_height_target() as f64);
    c.game.player.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
    c.game.player.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
}

impl App {
    pub(crate) fn fluids_show(&mut self) {
        let r = reg();
        let mut list = Vec::new();
        for (i, name) in [SYRUP, "rmc_test_fluid:spring", "rmc_test_fluid:glue", "water", "lava"].into_iter().enumerate() {
            let Some(source) = r.default_of(name) else {
                eprintln!("流体展示：没有 {name}");
                continue;
            };
            // 面朝 +z 看过去，+x 在左边
            let x = 8 - i as i32 * 4;
            for (z, level) in [(4, "0"), (3, "2"), (2, "4"), (1, "6")] {
                for dx in 0..2 {
                    list.push(([x + dx, 64, z], r.with(source, "level", level)));
                }
            }
            list.push(([x, 64, 7], r.default_of("glass").unwrap_or(AIR)));
            list.push(([x, 64, 8], source));
            list.push(([x, 65, 11], source));
        }
        // 流体下面换成石头：压在草方块上的话，草挨到随机刻会变成泥土，流体被叫醒就流开了
        let under: Vec<_> = list.iter().filter(|(p, id)| p[1] == 64 && r.state(*id).fluid != 0).map(|&([x, y, z], _)| ([x, y - 1, z], world::STONE)).collect();
        list.extend(under);
        list.push(([0, 66, -7], r.default_of("glass").unwrap_or(AIR))); // 垫脚，机位不会掉下去
        self.streamer.set_blocks(&list);
        self.camera.game.drops.list.clear(); // 测试世界开局撒在地上的
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        aim(c, DVec3::new(0.5, 67.0, -6.5), DVec3::new(0.5, 64.0, 4.5));
    }

    pub(crate) fn fluid_play_start(&mut self, step: &str) {
        let mut errors = 0;
        self.camera.game.drops.list.clear();
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Survival);
        c.game.player.flying = false;
        c.game.inv.items = [const { None }; 36];
        c.game.inv.offhand = None;
        c.game.inv.selected = 0;
        c.game.inv.items[0] = Stack::named(BUCKET, 1);
        if c.game.inv.items[0].is_none() {
            eprintln!("流体试玩：没有物品 {BUCKET}");
            errors += 1;
        }
        let script = match step {
            "pour" => vec![Step::Pour],
            "scoop" => vec![Step::Pour, Step::Scoop],
            "walk" => {
                self.syrup_pool();
                vec![Step::Walk]
            }
            _ => {
                eprintln!("流体试玩：不认得步骤 {step}（只有 pour、scoop、walk）");
                errors += 1;
                Vec::new()
            }
        };
        self.fluid_play = Some(FluidPlay { script, at: 0, last: u64::MAX, acted: None, from: DVec3::ZERO, done: false, errors });
    }

    /// 地里挖一条两格深的池子，灌满糖浆源。
    fn syrup_pool(&mut self) {
        let syrup = reg().default_of(SYRUP).unwrap_or(AIR);
        let mut list = Vec::new();
        for x in -3..=3 {
            for z in 0..=14 {
                for y in 61..=63 {
                    let wall = x == -3 || x == 3 || z == 0 || z == 14 || y == 61;
                    list.push(([x, y, z], if wall { world::STONE } else { syrup }));
                }
            }
        }
        self.streamer.set_blocks(&list);
    }

    fn cell(&self, p: IVec3) -> String {
        reg().full_id(self.streamer.block(p.x, p.y, p.z).unwrap_or(AIR))
    }

    /// 按下、松开绑在这个操作上的键，走真实键盘鼠标同一条路（`App::bind_event`）。
    fn press(&mut self, a: Act, down: bool) {
        self.bind_event(self.options.bind(a), down, false);
    }

    /// 试玩每刻走一步（见文件开头）。
    pub(crate) fn fluid_play(&mut self) {
        let Some(mut p) = self.fluid_play.take() else { return };
        let t = self.camera.game.ticks;
        if t != p.last {
            p.last = t;
            self.fluid_play_tick(&mut p, t);
        }
        self.fluid_play = Some(p);
    }

    fn fluid_play_tick(&mut self, p: &mut FluidPlay, t: u64) {
        // 地形读完、玩家落稳了再开始
        if self.load_done.is_none() || t < 20 || p.done {
            return;
        }
        let Some(&step) = p.script.get(p.at) else {
            p.done = true;
            println!("流体试玩 做完 {} 步，出错 {} 处", p.at, p.errors);
            self.renderer.as_mut().unwrap().want_shot();
            return;
        };
        let f = AT.as_dvec3();
        let Some(acted) = p.acted else {
            p.acted = Some(t);
            let c = &mut self.camera;
            match step {
                Step::Pour | Step::Scoop => {
                    // 倒：点下面那格的顶面；舀：看着源的中间
                    let y = if step == Step::Pour { -0.01 } else { 0.5 };
                    aim(c, f + DVec3::new(0.5, 0.0, -2.5), f + DVec3::new(0.5, y, 0.5));
                    self.press(Act::Use, true);
                    self.press(Act::Use, false);
                }
                Step::Walk => {
                    c.game.player.pos = DVec3::new(0.5, 62.0, 1.8);
                    (c.game.player.y_rot, c.game.player.x_rot) = (0.0, 25.0);
                    c.camera_type = CameraType::ThirdBack;
                    p.from = c.game.player.pos;
                    self.press(Act::Forward, true);
                }
            }
            return;
        };
        let mut check = |ok: bool, what: String| {
            println!("流体试玩 {what}{}", if ok { "" } else { "（和规格不一样）" });
            p.errors += !ok as u32;
        };
        if step == Step::Walk {
            if t < acted + WALK {
                return;
            }
            self.press(Act::Forward, false);
            let d = (self.camera.game.player.pos - p.from).with_y(0.0).length();
            // 平地上每刻走 0.2158 格
            check(d > 0.0 && d < 0.2158 * WALK as f64 / 3.0, format!("在糖浆里 {WALK} 刻走了 {d:.2} 格"));
            p.at += 1;
            return;
        }
        if t < acted + SETTLE {
            return;
        }
        let held = self.camera.game.inv.items[0].clone().map_or("空", |s| s.name());
        let (source, side) = (self.cell(AT), self.cell(AT + IVec3::X));
        if step == Step::Pour {
            check(source.starts_with(SYRUP) && held == "bucket", format!("倒出来：{AT} 是 {source}，手里是 {held}"));
            check(side.starts_with(SYRUP), format!("流开：旁边是 {side}"));
        } else {
            check(source == "minecraft:air" && held == BUCKET, format!("舀回来：{AT} 是 {source}，手里是 {held}"));
            check(side == "minecraft:air", format!("退掉：旁边是 {side}"));
        }
        aim(&mut self.camera, f + DVec3::new(0.5, 0.0, -5.0), f + DVec3::new(0.5, 0.0, 0.5));
        p.at += 1;
        p.acted = None;
    }
}
