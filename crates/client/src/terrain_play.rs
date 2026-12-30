//! 原版地形试玩（`--ui-test terrain-play:vanilla`，openspec 变更 vanilla-terrain 任务 7.1）：在临时目录（`rmc-test-` 开头，做完就删）
//! 新建一个 `minecraft:normal` 的世界，全程走真实的按键和存读档：
//! 1. 照新世界的规则出生（`--seed` 换种子）：离世界出生点不超过 11 格，脚下踩着东西，身体不在水里也不在方块里
//!    （openspec 变更 vanilla-spawn）；再按住前进和跳走 100 刻，要走出去 8 格以上；
//! 2. 到地下 y = −40（小室是直接挖出来的，有火把），左键挖掉墙上两格石头，右键在其中一格放木板；
//! 3. 存好退出世界，再从存档打开，三处都要还在；
//! 4. 看着那面墙截图。
//!
//! 出过错时截完图以退出码 1 退出。

use crate::interact::EditWorld;
use crate::options::Act;
use crate::{App, terrain_view};
use glam::{DVec3, IVec3};
use sim::player::GameMode;
use std::path::PathBuf;
use world::{AIR, BlockId, STONE};

/// 每一步最多等多少刻。
const LIMIT: u64 = 1200;
const WALK: u64 = 100;
const DEPTH: i32 = -40;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Start,
    Walk { from: DVec3 },
    Dig { cell: IVec3, pressed: bool },
    Place { cell: IVec3, pressed: bool },
    DigSecond { cell: IVec3, pressed: bool },
    Reopened { cell: IVec3 },
    Done,
}

pub(crate) struct TerrainPlay {
    step: Step,
    /// 这一步从哪一刻开始。
    since: u64,
    shot: bool,
    pub(crate) errors: u32,
}

/// 存档放哪。
pub(crate) fn saves() -> PathBuf {
    std::env::temp_dir().join(format!("rmc-test-{}-terrain", std::process::id()))
}

pub(crate) const WORLD: &str = "rmc-test-terrain";

/// 放上去的方块。
fn planks() -> BlockId {
    world::blocks::reg().default_of("oak_planks").expect("有橡木木板")
}

impl App {
    /// 进了世界以后调一次。
    pub(crate) fn terrain_play_start(&mut self) {
        self.camera.game.drops.list.clear();
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = false;
        c.game.inv.items = [const { None }; 36];
        c.game.inv.selected = 0;
        c.game.inv.items[0] = sim::item::Stack::named("oak_planks", 4);
        self.terrain_play = Some(TerrainPlay { step: Step::Start, since: 0, shot: false, errors: 0 });
    }

    /// 每刻走一步。
    pub(crate) fn terrain_play(&mut self) {
        let Some(mut p) = self.terrain_play.take() else { return };
        if !p.shot && self.load_done.is_some() {
            let old = p.step;
            if let Err(e) = self.terrain_step(&mut p) {
                eprintln!("原版地形试玩：{old:?} 这一步：{e}");
                p.errors += 1;
                p.step = Step::Done;
            }
            if p.step != old {
                p.since = self.camera.game.ticks;
            }
        }
        self.terrain_play = Some(p);
    }

    /// 按下、松开绑在这个操作上的键，走真实键盘鼠标同一条路。
    pub(crate) fn terrain_key(&mut self, a: Act, down: bool) {
        self.bind_event(self.options.bind(a), down, false);
    }

    /// 刚出生的地方对不对。
    fn check_spawn(&self) -> Result<(), String> {
        let at = self.camera.game.player.pos;
        let home = self.camera.game.world_spawn.ok_or("没有世界出生点")?;
        let block = |d: f64| {
            let p = (at + DVec3::Y * d).floor().as_ivec3();
            self.streamer.block(p.x, p.y, p.z).unwrap_or(AIR)
        };
        let all = [block(-0.5), block(0.1), block(1.6)];
        println!("原版地形试玩 种子 {}：世界出生点 {home}，落在 {at:.1}，脚下、身体、头是 {:?}", self.seed, all.map(world::name_of));
        let far = (at - self.camera.game.home()).with_y(0.0).abs().max_element();
        if far > 11.0 {
            return Err(format!("离世界出生点 {far:.1} 格"));
        }
        let body = sim::Aabb::at_feet(at, 0.6, 1.8).deflate(0.01);
        let wet = all.iter().any(|&id| world::blocks::reg().state(id).fluid != 0);
        if all[0] == AIR || wet || !sim::collide::no_collision(&crate::WorldView(&self.streamer), &body, Default::default()) {
            return Err("没站在能站的地方".into());
        }
        Ok(())
    }

    fn terrain_step(&mut self, p: &mut TerrainPlay) -> Result<(), String> {
        let t = self.camera.game.ticks;
        // 重新打开世界以后刻数从头数
        p.since = p.since.min(t);
        let waited = t - p.since;
        let block = |s: &Self, q: IVec3| s.streamer.block(q.x, q.y, q.z);
        let late = |what: &str| if waited > LIMIT { Err(format!("{LIMIT} 刻还没{what}")) } else { Ok(()) };
        match p.step {
            Step::Start if self.camera.game.player.on_ground && waited > 20 => {
                self.check_spawn()?;
                self.terrain_key(Act::Forward, true);
                self.terrain_key(Act::Jump, true);
                p.step = Step::Walk { from: self.camera.game.player.pos };
            }
            Step::Start => late("落地")?,
            Step::Walk { from } if waited >= WALK => {
                self.terrain_key(Act::Forward, false);
                self.terrain_key(Act::Jump, false);
                let to = self.camera.game.player.pos;
                let far = (to - from).with_y(0.0).length();
                println!("原版地形试玩 从 {from:.1} 走到 {to:.1}，走了 {far:.1} 格");
                if far < 8.0 {
                    return Err(format!("只走了 {far:.1} 格"));
                }
                p.step = Step::Dig { cell: self.terrain_room(to.floor().as_ivec3()), pressed: false };
            }
            Step::Walk { .. } => {}
            Step::Dig { cell, pressed: false } if waited >= 20 => {
                if block(self, cell) != Some(STONE) {
                    return Err(format!("{cell} 应该是石头，是 {:?}", block(self, cell)));
                }
                self.terrain_key(Act::Attack, true);
                self.terrain_key(Act::Attack, false);
                p.step = Step::Dig { cell, pressed: true };
            }
            Step::Dig { cell, pressed: true } if block(self, cell) == Some(AIR) => {
                println!("原版地形试玩 挖掉了 {cell}");
                p.step = Step::Place { cell, pressed: false };
            }
            Step::Dig { .. } => late("挖掉")?,
            Step::Place { cell, pressed: false } if waited >= 10 => {
                self.terrain_key(Act::Use, true);
                self.terrain_key(Act::Use, false);
                p.step = Step::Place { cell, pressed: true };
            }
            Step::Place { cell, pressed: true } if block(self, cell) == Some(planks()) => {
                println!("原版地形试玩 在 {cell} 放了木板");
                self.terrain_look(cell, cell + IVec3::X);
                p.step = Step::DigSecond { cell, pressed: false };
            }
            Step::Place { .. } => late("放上")?,
            Step::DigSecond { cell, pressed: false } if waited >= 20 => {
                self.terrain_key(Act::Attack, true);
                self.terrain_key(Act::Attack, false);
                p.step = Step::DigSecond { cell, pressed: true };
            }
            Step::DigSecond { cell, pressed: true } if block(self, cell + IVec3::X) == Some(AIR) => {
                println!("原版地形试玩 挖掉了 {}，存好退出世界再打开", cell + IVec3::X);
                self.close_world();
                self.open_world(WORLD, None);
                if !self.in_world {
                    return Err("存档打不开".into());
                }
                p.step = Step::Reopened { cell };
            }
            Step::DigSecond { .. } => late("挖掉第二格")?,
            Step::Reopened { cell } if waited >= 40 => {
                let seen = [cell, cell + IVec3::X, cell + IVec3::NEG_X].map(|q| block(self, q));
                println!("原版地形试玩 再打开以后，{cell} 和两边是 {seen:?}，人在 {:.1}，世界最低 {}", self.camera.game.player.pos, self.streamer.terrain().height().min_y());
                if seen != [Some(planks()), Some(AIR), Some(STONE)] {
                    return Err("和存之前不一样".into());
                }
                self.terrain_look(cell, cell);
                p.step = Step::Done;
            }
            Step::Reopened { .. } => {}
            Step::Done if waited >= 40 || p.errors > 0 => {
                println!("原版地形试玩 做完，出错 {} 处", p.errors);
                p.shot = true;
                // 临时的世界不用了：等后台写完、放开锁再删
                if let Some(mut s) = self.save.take() {
                    s.finish();
                }
                if let Err(e) = std::fs::remove_dir_all(saves()) {
                    eprintln!("原版地形试玩：临时目录 {} 没删掉：{e}", saves().display());
                }
                self.renderer.as_mut().unwrap().want_shot();
            }
            Step::Done => {}
        }
        Ok(())
    }

    /// 在 `p` 下面 y = −40 挖一间 5×4×5 的小室，人站进去朝北看着墙；返回正对着的那格石头。
    fn terrain_room(&mut self, p: IVec3) -> IVec3 {
        let torch = world::blocks::reg().default_of("torch").expect("有火把");
        let floor = IVec3::new(p.x, DEPTH, p.z);
        let mut list = Vec::new();
        for (dx, dy, dz) in (-2..=2).flat_map(|x| (0..4).flat_map(move |y| (-2..=2).map(move |z| (x, y, z)))) {
            // 脚下垫实：下面可能是别的
            if dy == 0 {
                list.push(((floor + IVec3::new(dx, -1, dz)).to_array(), STONE));
            }
            let corner = dx.abs() == 2 && dz == 2 && dy == 0;
            list.push(((floor + IVec3::new(dx, dy, dz)).to_array(), if corner { torch } else { AIR }));
        }
        // 墙上要用的三格也垫实
        let cell = floor + IVec3::new(0, 1, -3);
        list.extend((-1..=1).flat_map(|dx| [0, -1].map(|dz| ((cell + IVec3::new(dx, 0, dz)).to_array(), STONE))));
        crate::WorldEdit(&mut self.streamer, &self.lod).apply(&list);
        self.terrain_look(cell, cell);
        cell
    }

    /// 站在小室中间，看着墙上的 `target`；`cell` 是正中那格。
    fn terrain_look(&mut self, cell: IVec3, target: IVec3) {
        let stand = cell.as_dvec3() + DVec3::new(0.5, -1.0, 3.5);
        let d = target.as_dvec3() + DVec3::new(0.5, 0.5, 1.0) - (stand + DVec3::Y * self.camera.game.player.eye_height_target() as f64);
        // 走完时可能正跳在半空，带着速度会从站的地方飘开
        self.camera.game.player.delta = DVec3::ZERO;
        self.camera.game.place(stand,(-d.x).atan2(d.z).to_degrees() as f32, (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32);
    }
}

/// 命令行：这个视图用哪个预设、哪个世界，存档放临时目录。
pub(crate) fn prepare(a: &mut crate::Args) {
    if a.ui_test.as_deref() == Some("terrain-play:vanilla") {
        a.world_preset = Some(terrain_view::PRESET.into());
        a.world = Some(WORLD.into());
        crate::paths::set_saves(saves());
    }
}
