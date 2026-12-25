//! 会打人的模组生物试玩（`--ui-test ai-play:<chase|guard>`，openspec 变更 mod-entity-ai，design.md D12），另外装测试模组
//! `rmc_test_ai`（[`test_mods`]）。玩家挥剑走真实输入（`App::bind_event`，绑在攻击上的那个键）。
//! - `chase`：生存模式站着不动，`stalker` 从 10 格外自己走过来打中玩家；玩家拿铁剑还手，直到它倒下，正倒着时截图；
//! - `guard`：拿铁剑打三下 `brute`（护甲 20、击退抗性 1），看掉的血被护甲减过、人没被打退，然后截图。
//!
//! 出过错（没装测试模组、没走过来、数对不上……）时配 `--out` 截完图以退出码 1 退出。

use crate::{Act, App, Controller, GameMode};
use glam::DVec3;
use sim::hooks::ModDef;
use sim::mob::Kind;

/// 铁剑打一下 6 点，护甲 20、没有韧性：6 × (1 − clamp(20 − 6 / 2, 4, 20) / 25)（`CombatRules.getDamageAfterAbsorb`）。
const GUARD_LOSS: f32 = 1.92;

pub(crate) struct AiPlay {
    chase: bool,
    kind: Option<Kind>,
    id: u32,
    /// 放出来的位置。
    from: DVec3,
    /// 打之前的血量（`chase` 是玩家的，`guard` 是生物的）。
    before: f32,
    step: u32,
    next: u64,
    start: u64,
    /// 上一剑在哪一刻。
    swung: u64,
    last: u64,
    shot: bool,
    pub(crate) errors: u32,
}

/// 命令行是生物试玩时要另外装的模组。
pub(crate) fn test_mods() -> &'static [&'static ModDef] {
    static MOBS: [&ModDef; 1] = [&modtest::testai::LOOK_MOD];
    let mut args = std::env::args().skip_while(|a| a != "--ui-test").skip(1);
    if args.next().is_some_and(|m| m.starts_with("ai-play:")) { &MOBS } else { &[] }
}

/// 只转头，不挪位置。
fn look(c: &mut Controller, target: DVec3) {
    let d = target - (c.game.player.pos + DVec3::Y * c.game.player.eye_height_target() as f64);
    c.game.player.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
    c.game.player.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
}

impl App {
    pub(crate) fn ai_play_start(&mut self, what: &str) {
        let mut errors = 0;
        if !matches!(what, "chase" | "guard") {
            eprintln!("生物试玩：不认得 {what}（只有 chase、guard）");
            errors += 1;
        }
        let chase = what == "chase";
        let name = if chase { "rmc_test_ai:stalker" } else { "rmc_test_ai:brute" };
        let kind = Kind::named(name);
        if kind.is_none() {
            eprintln!("生物试玩：没有 {name}（测试模组没装上）");
            errors += 1;
        }
        let c = &mut self.camera;
        c.game.inv.items = [None; 36];
        c.game.inv.offhand = None;
        c.game.inv.items[0] = sim::item::Stack::named("iron_sword", 1);
        c.game.inv.selected = 0;
        c.game.player.set_mode(GameMode::Survival);
        c.game.player.flying = false;
        self.camera.game.drops.list.clear();
        self.ai_play = Some(AiPlay { chase, kind, id: 0, from: DVec3::ZERO, before: 0.0, step: 0, next: 0, start: 0, swung: 0, last: u64::MAX, shot: false, errors });
    }

    /// 每帧调：刻数变了就走一步。
    pub(crate) fn ai_play(&mut self) {
        let Some(mut p) = self.ai_play.take() else { return };
        let t = self.camera.game.ticks;
        if t != p.last && self.load_done.is_some() && !p.shot && t >= p.next {
            p.last = t;
            self.ai_play_tick(&mut p, t);
        }
        self.ai_play = Some(p);
    }

    fn ai_play_tick(&mut self, p: &mut AiPlay, t: u64) {
        let Some(kind) = p.kind.filter(|_| p.errors == 0) else { return self.ai_play_finish(p) };
        if p.step == 0 {
            let c = &mut self.camera;
            let stand = DVec3::new(0.5, 64.0, 0.5);
            (c.game.player.pos, c.game.player.old_pos) = (stand, stand);
            p.from = stand + DVec3::new(0.0, 0.0, if p.chase { 10.0 } else { 2.0 });
            p.id = c.game.mobs.spawn(kind, p.from, false, false);
            look(c, p.from + DVec3::Y);
            p.before = c.game.player.vitals.health;
            // guard：等攻击冷却满再打
            (p.step, p.start, p.next) = (1, t, t + if p.chase { 1 } else { 30 });
            return;
        }
        let Some(m) = self.camera.game.mobs.find(p.id).map(|i| &self.camera.game.mobs.list[i]) else {
            return self.ai_play_fail(p, "生物不见了");
        };
        let (at, health, falling) = (m.pos, m.health, m.death > 0);
        let me = self.camera.game.player.pos;
        match (p.chase, p.step) {
            // 等它自己走过来打中玩家
            (true, 1) => {
                let now = self.camera.game.player.vitals.health;
                look(&mut self.camera, at + DVec3::Y);
                if now < p.before {
                    println!("生物试玩 chase：{} 刻后从 10 格外走到 {:.1} 格，打掉玩家 {} 点血", t - p.start, at.distance(me), p.before - now);
                    if (p.before - now - 3.0).abs() > 1e-3 {
                        return self.ai_play_fail(p, "应该正好打掉 3 点血");
                    }
                    (p.step, p.start) = (2, t);
                } else if t > p.start + 400 {
                    self.ai_play_fail(p, &format!("400 刻了还没打中玩家，离玩家 {:.1} 格", at.distance(me)));
                }
            }
            // 隔 15 刻挥一剑
            (true, 2) => {
                look(&mut self.camera, at + DVec3::Y);
                if falling {
                    println!("生物试玩 chase：还手 {} 刻后打死了，玩家剩 {} 点血", t - p.start, self.camera.game.player.vitals.health);
                    (p.step, p.next) = (3, t + 5);
                } else if t > p.start + 600 {
                    self.ai_play_fail(p, &format!("600 刻没打死，它还有 {health} 点血"));
                } else if t >= p.swung + 15 {
                    p.swung = t;
                    self.ai_play_swing();
                }
            }
            // 三剑，每剑隔 20 刻
            (false, 1..=3) => {
                p.before = health;
                look(&mut self.camera, at + DVec3::Y);
                self.ai_play_swing();
                (p.step, p.next) = (p.step + 10, t + 20);
            }
            (false, n @ 11..=13) => {
                let (lost, moved) = (p.before - health, at.distance(p.from));
                println!("生物试玩 guard：第 {} 剑掉 {lost:.3} 点血（没护甲是 6），离原地 {moved:.3} 格", n - 10);
                if (lost - GUARD_LOSS).abs() > 0.01 {
                    return self.ai_play_fail(p, &format!("应该掉 {GUARD_LOSS} 点血"));
                }
                if moved > 0.01 {
                    return self.ai_play_fail(p, "击退抗性是 1，不该被打退");
                }
                p.step = n - 9;
            }
            _ => self.ai_play_finish(p),
        }
    }

    /// 按下、松开攻击键。
    fn ai_play_swing(&mut self) {
        let b = self.options.bind(Act::Attack);
        self.bind_event(b, true, false);
        self.bind_event(b, false, false);
    }

    fn ai_play_fail(&mut self, p: &mut AiPlay, why: &str) {
        eprintln!("生物试玩：{why}");
        p.errors += 1;
        self.ai_play_finish(p);
    }

    fn ai_play_finish(&mut self, p: &mut AiPlay) {
        println!("生物试玩 {} 做完，出错 {} 处", if p.chase { "chase" } else { "guard" }, p.errors);
        p.shot = true;
        self.renderer.as_mut().unwrap().want_shot();
    }
}
