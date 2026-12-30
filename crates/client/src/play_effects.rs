//! 效果和粒子的测试视图（openspec 变更 mod-effects-particles 任务 5.3，照 `play_eat.rs` 的做法）。
//!
//! - `--ui-test effects:show`：面前一面墙，全部原版粒子各放一个（每 5 刻再放一轮），左边一只发光、冒粒子的鸡；
//!   自己身上三个效果，其中“力量”关了图标。看粒子和贴图对不对、右上角只有两个图标。
//! - `--ui-test effects-play:<cookie|cake|steak|bowl>`：生存模式，走玩家真实的输入（按住使用键，`App::bind_event`）吃掉
//!   Spooky Foods 的岩浆曲奇、苦力怕蛋糕、幽匿牛排、变质鸡肉碗，看吃完后的着火和延后的抗火、爆炸坑、音爆粒子、鸡。
//!
//! 都要配 `--out`：截完退出；出过错退出码是 1。

use crate::App;
use crate::options::Act;
use glam::{DVec3, IVec3};
use sim::effect::MobEffectInstance;
use sim::hooks::Cmd;
use sim::level::Event;
use sim::player::GameMode;
use sim::vitals::Effect;

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Show,
    Cookie,
    Cake,
    Steak,
    Bowl,
}

/// 试玩的进度。
pub struct EffectsPlay {
    what: What,
    /// 上一次走到哪一刻（一刻只走一步）。
    tick: u64,
    /// 按下使用键的那一刻；`show` 是上一轮放粒子的那一刻。
    since: Option<u64>,
    /// 吃完（手里数量变了）的那一刻。
    done: Option<u64>,
    /// 吃了几个；`show` 是放了几轮。
    eaten: u32,
    /// 吃之前的血量。
    health: f32,
    /// 吃之前站在哪一格（爆炸以后人会掉进坑里）。
    feet: IVec3,
    /// 见过的生物编号（`bowl` 认新出来的鸡）。
    seen: Vec<u32>,
    /// `cookie`：抗火生效之前查过着火了。
    checked: bool,
    shot: bool,
    pub errors: u32,
}

/// 画出来好几格大的粒子。
const BIG: [&str; 4] = ["explosion", "explosion_emitter", "gust", "sonic_boom"];

/// 变质鸡肉碗 10% 出鸡，最多吃几个。
const BOWLS: u32 = 60;

impl EffectsPlay {
    fn fail(&mut self, why: &str) {
        eprintln!("效果试玩：{why}");
        self.errors += 1;
    }
}

/// 手里一叠要吃的东西。
fn food(what: What) -> Option<sim::item::Stack> {
    let name = match what {
        What::Show => return None,
        What::Cookie => "ls_spooky_foods:magma_cookie",
        What::Cake => "ls_spooky_foods:creeper_cake",
        What::Steak => "ls_spooky_foods:sculk_steak",
        What::Bowl => "ls_spooky_foods:spoiled_chicken_bowl",
    };
    sim::item::Stack::named(name, 1)
}

impl App {
    /// `mode` 是冒号后面的一段；`effects:show` 传 `show`。
    pub(crate) fn effects_play_start(&mut self, mode: &str) {
        let (what, known) = match mode {
            "show" => (What::Show, true),
            "cookie" => (What::Cookie, true),
            "cake" => (What::Cake, true),
            "steak" => (What::Steak, true),
            "bowl" => (What::Bowl, true),
            _ => (What::Show, false),
        };
        let c = &mut self.camera;
        c.game.inv.items = [const { None }; 36];
        c.game.inv.offhand = None;
        c.game.inv.selected = 0;
        c.game.player.vitals.effects.clear();
        let mut p = EffectsPlay { what, tick: 0, since: None, done: None, eaten: 0, health: 0.0, feet: IVec3::ZERO, seen: Vec::new(), checked: false, shot: false, errors: 0 };
        if !known {
            p.fail(&format!("不认得步骤 {mode}（只有 show、cookie、cake、steak、bowl）"));
        }
        if what == What::Show {
            c.game.mobs = sim::mob::Mobs::new(5);
            c.game.mobs.set_hooks(crate::hooks::shared());
            c.game.player.set_mode(GameMode::Creative);
            c.game.player.flying = true;
            c.game.player.pos = DVec3::new(0.5, 65.0, 0.5);
            c.game.player.old_pos = c.game.player.pos;
            (c.game.player.y_rot, c.game.player.x_rot) = (0.0, 0.0);
            let hen = c.game.mobs.spawn(sim::mob::Kind::Chicken, DVec3::new(2.5, 64.0, 4.0), false, false);
            for e in [Effect::Glowing, Effect::Speed] {
                c.game.lv.events.push(Event::Cmd(Cmd::AddMobEffect { mob: hen, effect: MobEffectInstance::new(e, 6000, 0) }));
            }
            for e in [MobEffectInstance::new(Effect::Haste, 6000, 0), MobEffectInstance::new(Effect::Strength, 6000, 0).show_icon(false), MobEffectInstance::new(Effect::Weakness, 6000, 0)] {
                c.game.lv.events.push(Event::Cmd(Cmd::AddEffect(e)));
            }
        } else {
            c.game.player.set_mode(GameMode::Survival);
            c.game.player.flying = false;
            // 低头看脚前的地：看得到坑、鸡和脚底的粒子（草地没有右键动作，不挡着吃）
            c.game.player.x_rot = 55.0;
            c.game.player.vitals.food = 6;
            c.game.player.vitals.saturation = 0.0;
            c.game.inv.items[0] = food(what);
            if c.game.inv.items[0].is_none() {
                p.fail("没有要吃的物品（Spooky Foods 没装？）");
            }
            p.seen = c.game.mobs.list.iter().map(|m| m.id).collect();
        }
        self.effects_play = Some(p);
    }

    /// 每帧调一次；一刻只走一步。
    pub(crate) fn effects_play(&mut self) {
        let t = self.camera.game.ticks;
        let Some(mut p) = self.effects_play.take_if(|p| p.tick != t) else { return };
        p.tick = t;
        if self.load_done.is_some() {
            if p.what == What::Show { self.effects_show_tick(&mut p) } else { self.effects_eat_tick(&mut p) }
        }
        self.effects_play = Some(p);
    }

    fn effects_show_tick(&mut self, p: &mut EffectsPlay) {
        // 机器忙时一帧会走好几刻，所以按间隔放，不看正好是第几刻；`since` 记上一轮、`eaten` 记放了几轮
        let t = p.tick;
        let put = p.since.is_none_or(|last| t >= last + 5) && !p.shot;
        if put && p.eaten < 9 {
            (p.since, p.eaten) = (Some(t), p.eaten + 1);
            let eye = DVec3::new(0.5, 66.6, 6.5);
            for (i, id) in crate::particles::vanilla::ids().enumerate() {
                // 9 列一排，从左到右、从上到下（玩家朝 +Z，左边是 +X）
                let mut at = eye + DVec3::new(4.0 - (i % 9) as f64, 1.6 - (i / 9) as f64 * 0.7, 0.0);
                // 大的放远处，不挡着别的
                if let Some(k) = BIG.iter().position(|n| *n == id.path()) {
                    at = eye + DVec3::new(9.0 - 6.0 * k as f64, 0.5, 18.0);
                }
                self.camera.game.lv.events.push(Event::Cmd(Cmd::add_particle(id, at, DVec3::ZERO)));
            }
        }
        // 放完第 9 轮，等命令执行了（下一刻）就截
        if p.eaten >= 9 && p.since.is_some_and(|last| t > last) && !p.shot {
            p.shot = true;
            let kinds: std::collections::HashSet<_> = self.fx.world.fx.iter().map(|x| x.0).collect();
            println!("效果视图 正在画 {} 个粒子，{} 种", self.fx.world.fx.iter().count(), kinds.len());
            let missing: Vec<_> = crate::particles::vanilla::ids().filter(|id| !kinds.contains(id)).collect();
            println!("效果视图 这一刻没有的种类 {missing:?}");
            if kinds.len() < 30 {
                p.fail("放出来的粒子不到 30 种");
            }
            for e in &self.camera.game.player.vitals.effects {
                println!("效果视图 身上 {:?} 图标 {}", e.0, self.camera.game.player.vitals.effect_flags(e.0).show_icon);
            }
            self.renderer.as_mut().unwrap().want_shot();
        }
    }

    /// 按住 / 松开使用键，走真实鼠标同一条路（`App::bind_event`）。
    fn hold_use(&mut self, down: bool) {
        self.bind_event(self.options.bind(Act::Use), down, false);
    }

    fn effects_eat_tick(&mut self, p: &mut EffectsPlay) {
        let t = p.tick;
        let c = &mut self.camera;
        let count = c.game.inv.items[0].clone().map_or(0, |s| s.count);
        let (Some(since), done) = (p.since, p.done) else {
            // 等进了世界几刻再按下（第 20 刻）
            if t >= 20 {
                p.health = c.game.player.vitals.health;
                p.feet = c.game.player.pos.floor().as_ivec3();
                self.hold_use(true);
                p.since = Some(t);
            }
            return;
        };
        let Some(done) = done else {
            if count == 0 {
                self.hold_use(false);
                (p.done, p.eaten) = (Some(t), p.eaten + 1);
                println!("效果试玩 第 {t} 刻吃完第 {} 个（按住 {} 刻）", p.eaten, t - since);
            } else if t > since + 200 {
                self.hold_use(false);
                p.fail("按住 200 刻没吃完");
                p.done = Some(t);
            }
            return;
        };
        if p.shot {
            return;
        }
        let v = &c.game.player.vitals;
        // 吃完过几刻看结果、截图
        let ready = match p.what {
            What::Show => false,
            // 抗火延后 80 刻
            What::Cookie => {
                if !p.checked && (done + 10..done + 75).contains(&t) {
                    p.checked = true;
                    println!("效果试玩 吃完 {} 刻：着火 {} 刻，抗火 {}", t - done, v.fire, v.has(Effect::FireResistance));
                    if v.fire <= 0 {
                        p.fail("吃完岩浆曲奇没有着火");
                    }
                    if v.has(Effect::FireResistance) {
                        p.fail("抗火没有延后");
                    }
                }
                t >= done + 90
            }
            What::Cake => t >= done + 20,
            What::Steak => t >= done + 4,
            What::Bowl => {
                let hen = c.game.mobs.list.iter().find(|m| m.kind == sim::mob::Kind::Chicken && !p.seen.contains(&m.id) && m.pos.distance(c.game.player.pos) < 2.0).map(|m| m.id);
                p.seen.extend(c.game.mobs.list.iter().map(|m| m.id));
                if let Some(id) = hen {
                    println!("效果试玩 吃了 {} 个出来一只鸡（编号 {id}）", p.eaten);
                    true
                } else if t < done + 6 {
                    false
                } else if p.errors > 0 {
                    true
                } else if p.eaten < BOWLS {
                    c.game.inv.items[0] = food(p.what);
                    // 吃饱了就吃不动了
                    c.game.player.vitals.food = 6;
                    self.hold_use(true);
                    (p.since, p.done) = (Some(t), None);
                    return;
                } else {
                    p.fail("吃了 60 个变质鸡肉碗也没出鸡");
                    true
                }
            }
        };
        if !ready {
            return;
        }
        p.shot = true;
        let c = &self.camera;
        let v = &c.game.player.vitals;
        for (e, ticks, amp) in &v.effects {
            println!("效果试玩 效果 {e:?} 剩 {ticks} 刻 amplifier {amp}");
        }
        match p.what {
            What::Cookie => {
                if !p.checked {
                    p.fail("没赶上在抗火生效之前查着火");
                }
                if !v.has(Effect::FireResistance) {
                    p.fail("过了 80 刻身上没有抗火");
                }
            }
            What::Cake => {
                println!("效果试玩 血量 {} → {}", p.health, v.health);
                if v.health < p.health {
                    p.fail("苦力怕蛋糕炸掉了自己的血");
                }
                // 吃之前脚下往下 4 层、四周 3 格，原来都是实的
                let q = p.feet;
                let near = (-3..=3).flat_map(|x| (-4..=-1).flat_map(move |y| (-3..=3).map(move |z| IVec3::new(x, y, z) + q)));
                let n = near.filter(|q| self.streamer.block(q.x, q.y, q.z) == Some(world::AIR)).count();
                println!("效果试玩 脚边炸空 {n} 格");
                if n == 0 {
                    p.fail("地上没有坑");
                }
            }
            What::Steak => {
                let boom = crate::particles::vanilla_id("sonic_boom");
                let n = self.fx.world.fx.iter().filter(|x| x.0 == boom).count();
                println!("效果试玩 音爆粒子 {n} 个");
                if n != 1 {
                    p.fail("吃完幽匿牛排应该有一个音爆粒子");
                }
            }
            _ => {}
        }
        println!("效果试玩 出错 {} 处", p.errors);
        self.renderer.as_mut().unwrap().want_shot();
    }
}
