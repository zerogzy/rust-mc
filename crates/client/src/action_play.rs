//! 物品使用试玩（`--mods mcwwindows --ui-test item-actions-play:<hammer|tooltip>`，openspec 变更 mod-item-actions 任务 7.1），东西都是窗户模组的。
//! - `hammer`：创造模式放两扇不相邻的 `mcwwindows:oak_window`（连通窗），拿锤子走真实右键点右边那扇 3 次（每次换到下一种
//!   样式），退远截图：左右两扇样式应不一样。
//! - `tooltip`：打开物品栏，鼠标停在快捷栏第 2 格的锤子上截图：名字下面应有一行灰色提示。
//!
//! 出过错（缺物品、没放出来、样式没变、步骤名不认得）时配 `--out` 截完图以退出码 1 退出。

use crate::{Act, App, GameMode};
use glam::{DVec3, IVec3};
use sim::item::Stack;
use world::AIR;

/// 左右两扇窗（玩家站在南边面朝北看，+x 在右）。
const LEFT: IVec3 = IVec3::new(-1, 64, 0);
const RIGHT: IVec3 = IVec3::new(1, 64, 0);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Place(IVec3),
    Hammer,
}

/// 试玩的进度。
pub(crate) struct ActionPlay {
    script: Vec<Step>,
    at: usize,
    /// 这一步按下右键的刻，和按之前那一格是什么；下一刻起看结果。
    clicked: Option<(u64, world::BlockId)>,
    last: u64,
    done: Option<u64>,
    shot: bool,
    pub(crate) errors: u32,
}

impl App {
    pub(crate) fn action_play_start(&mut self, step: &str) {
        let mut errors = 0;
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        c.game.inv.items = [const { None }; 36];
        c.game.inv.offhand = None;
        c.game.drops.list.clear();
        for (i, n) in ["mcwwindows:oak_window", "mcwwindows:hammer"].into_iter().enumerate() {
            c.game.inv.items[i] = Stack::named(n, 1);
            if c.game.inv.items[i].is_none() {
                eprintln!("物品使用试玩：没有物品 {n}（窗户模组没装？）");
                errors += 1;
            }
        }
        let script = match step {
            "hammer" => vec![Step::Place(LEFT), Step::Place(RIGHT), Step::Hammer, Step::Hammer, Step::Hammer],
            "tooltip" => {
                // 创造模式的物品栏是另一种布局，用生存模式的
                self.camera.game.player.set_mode(GameMode::Survival);
                self.open_inventory();
                if let Some(g) = self.gui.as_mut() {
                    // 快捷栏第 2 格的中间
                    let (gw, gh) = g.size;
                    g.mouse = ((gw - 176.0) / 2.0 + 8.0 + 18.0 + 8.0, (gh - 166.0) / 2.0 + 142.0 + 8.0);
                }
                Vec::new()
            }
            _ => {
                eprintln!("物品使用试玩：不认得步骤 {step}（只有 hammer、tooltip）");
                errors += 1;
                Vec::new()
            }
        };
        self.action_play = Some(ActionPlay { script, at: 0, clicked: None, last: u64::MAX, done: None, shot: false, errors });
    }

    /// 物品使用试玩每刻走一步（见 [`Self::action_play_start`]）。
    pub(crate) fn action_play(&mut self) {
        let Some(mut p) = self.action_play.take() else { return };
        let t = self.camera.game.ticks;
        if t != p.last {
            p.last = t;
            self.action_play_tick(&mut p, t);
        }
        self.action_play = Some(p);
    }

    fn action_play_tick(&mut self, p: &mut ActionPlay, t: u64) {
        let r = world::blocks::reg();
        let Some(&s) = p.script.get(p.at) else {
            // 退远一点看两扇窗；开着物品栏的不用动
            let done = *p.done.get_or_insert_with(|| {
                if self.gui.as_ref().is_none_or(|g| g.screen.is_none()) {
                    self.action_aim(DVec3::new(0.5, 64.0, 4.0), DVec3::new(0.5, 64.5, 0.5));
                }
                t
            });
            if t >= done + 40 && !p.shot {
                p.shot = true;
                if let Some(g) = self.gui.as_ref()
                    && let Some(sc) = g.screen.as_ref()
                {
                    let under = sc.under(&self.camera.game.inv, g.mouse.0, g.mouse.1);
                    println!("物品使用试玩 鼠标停在 {}", under.clone().map_or("空格", |s| s.name()));
                    if under.is_none_or(|s| s.name() != "mcwwindows:hammer") {
                        eprintln!("物品使用试玩：鼠标没停在锤子上，截图里不会有提示");
                        p.errors += 1;
                    }
                }
                println!("物品使用试玩 做完 {} 步，出错 {} 处", p.at, p.errors);
                self.renderer.as_mut().unwrap().want_shot();
            }
            return;
        };
        let q = if let Step::Place(q) = s { q } else { RIGHT };
        let now = self.streamer.block(q.x, q.y, q.z).unwrap_or(AIR);
        match p.clicked {
            None => {
                let f = q.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                match s {
                    // 点下面那格的顶面
                    Step::Place(_) => {
                        self.camera.game.inv.selected = 0;
                        self.action_aim(f + DVec3::Z * 2.5, f - DVec3::Y * 0.01);
                    }
                    Step::Hammer => {
                        self.camera.game.inv.selected = 1;
                        self.action_aim(f + DVec3::Z * 2.5, f + DVec3::Y * 0.5);
                    }
                }
                self.camera.act(Act::Use, true);
                self.camera.act(Act::Use, false);
                p.clicked = Some((t, now));
            }
            Some((_, was)) if now != was => {
                println!("物品使用试玩 {s:?} {q} {} → {}", r.full_id(was), r.full_id(now));
                p.clicked = None;
                p.at += 1;
            }
            Some((since, was)) if t > since + 40 => {
                eprintln!("物品使用试玩：{s:?} {q} 右键 40 刻后还是 {}", r.full_id(was));
                p.errors += 1;
                p.at = p.script.len();
            }
            Some(_) => {}
        }
    }

    /// 玩家站到 `stand`，看向 `target`。
    fn action_aim(&mut self, stand: DVec3, target: DVec3) {
        let pl = &mut self.camera.game.player;
        pl.pos = stand;
        let d = target - (stand + DVec3::Y * pl.eye_height_target() as f64);
        pl.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
        pl.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
    }
}
