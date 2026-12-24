//! 测试模组 `rmc_test_a` 的状态效果和粒子（openspec 变更 mod-effects-particles，规格 mod-effects、mod-particles），
//! 和走“活着的一刻”的 [`Game::live`]。
//!
//! 效果：
//! - `bleeding`：有害，颜色 `0xAA0000`；剩余刻数能被 10 整除时扣 1 点血；
//! - `fuse`：有害；每刻都作用，第一次作用就返回 false；
//! - `midas`：有益；每刻作用时交出“把脚下那格换成 `minecraft:gold_block`”；
//! - `marked`：中性，注册时写了粒子 `rmc_test_a:ember`；没有作用。
//!
//! 四种效果的回调每被调一次，都按先后记进本线程的 [`fx_calls`]。
//!
//! 粒子类型：`ember`（没有“远处也显示”）、`ghost`（同左，规格里它没有定义文件）。两种的样子都是 [`Ember`]：
//! 寿命 20 刻，速度参数原样当速度，没有重力、不碰撞、不减速，按年龄换图。

use crate::Game;
use glam::{DVec3, IVec3};
use modapi::client::particle::{ParticleCtx, ParticleProvider, ParticleRegistrar, Sprite, SpriteParticle};
use sim::effect::{EffectCtx, EffectTarget, MobEffect, MobEffectCategory, MobEffectProps};
use sim::hooks::{Cmd, Registrar};
use std::cell::RefCell;

/// 效果的回调被调了一次。
#[derive(Clone, Debug, PartialEq)]
pub struct FxCall {
    /// 效果的路径，例如 `bleeding`。
    pub effect: &'static str,
    /// `added`（`on_effect_added`）、`started`（`on_effect_started`）、`tick`（`apply_effect_tick`）。
    pub what: &'static str,
    pub amplifier: u8,
    /// 目标：玩家是 None，生物是它的编号。
    pub mob: Option<u32>,
}

thread_local! {
    static CALLS: RefCell<Vec<FxCall>> = const { RefCell::new(Vec::new()) };
}

/// 本线程里测试效果的回调记录，按先后。
pub fn fx_calls() -> Vec<FxCall> {
    CALLS.with(|c| c.borrow().clone())
}

/// 清空本线程的回调记录。
pub fn clear_fx_calls() {
    CALLS.with(|c| c.borrow_mut().clear());
}

fn log(effect: &'static str, what: &'static str, amplifier: u8, c: &EffectCtx) {
    let mob = match c.target() {
        EffectTarget::Player(_) => None,
        EffectTarget::Mob(m) => Some(m.id),
    };
    CALLS.with(|l| l.borrow_mut().push(FxCall { effect, what, amplifier, mob }));
}

struct Fx {
    name: &'static str,
    /// 剩余刻数 → 这一刻作用不作用。
    due: fn(i32) -> bool,
    act: fn(&mut EffectCtx) -> bool,
}

impl MobEffect for Fx {
    fn should_apply_effect_tick_this_tick(&self, tick_count: i32, _: u8) -> bool {
        (self.due)(tick_count)
    }
    fn apply_effect_tick(&self, c: &mut EffectCtx, amplifier: u8) -> bool {
        log(self.name, "tick", amplifier, c);
        (self.act)(c)
    }
    fn on_effect_started(&self, c: &mut EffectCtx, amplifier: u8) {
        log(self.name, "started", amplifier, c);
    }
    fn on_effect_added(&self, c: &mut EffectCtx, amplifier: u8) {
        log(self.name, "added", amplifier, c);
    }
}

/// `ember`、`ghost` 的样子。
pub struct Ember;

impl ParticleProvider for Ember {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let mut p = SpriteParticle::new(c);
        p.vel = c.vel;
        p.lifetime = 20;
        p.friction = 1.0;
        p.has_physics = false;
        p.sprite = Sprite::FromAge;
        p
    }
}

pub(crate) fn register(r: &mut Registrar) {
    use MobEffectCategory::*;
    let ember = r.particle_type("ember", false);
    let ghost = r.particle_type("ghost", false);
    r.register_particle_provider(ember, Ember);
    r.register_particle_provider(ghost, Ember);
    let bleed = |c: &mut EffectCtx| {
        c.hurt(1.0);
        true
    };
    r.mob_effect("bleeding", MobEffectProps::of(Harmful, 0xAA0000), Fx { name: "bleeding", due: |n| n % 10 == 0, act: bleed });
    r.mob_effect("fuse", MobEffectProps::of(Harmful, 0x333333), Fx { name: "fuse", due: |_| true, act: |_| false });
    let gild = |c: &mut EffectCtx| {
        let below = (c.pos() - DVec3::Y * 0.5).floor().as_ivec3();
        c.cmd(Cmd::SetBlock(below, crate::block("gold_block")));
        true
    };
    r.mob_effect("midas", MobEffectProps::of(Beneficial, 0xFFCC00), Fx { name: "midas", due: |_| true, act: gild });
    r.mob_effect("marked", MobEffectProps::of(Neutral, 0x00FFFF).particle(ember), Fx { name: "marked", due: |_| false, act: |_| true });
}

impl Game {
    /// 玩家活着地走 `n` 刻，像 client 的一刻：玩家的 `live`（着火、冻结、效果……）→ 效果交出的命令 → 世界走一刻
    /// （[`Game::tick`]）→ 这一刻事件交出的命令 → 延后到时间的命令。命令都用 [`Game::apply`] 当场执行。
    /// 生物不走（用 [`Game::mob_ticks`]）。
    ///
    /// 延后的算法：在 `live` 之外 `apply` 的 `Cmd::After`，算是在下一次 `live` 的那一刻交出的。所以交出“延后 n 刻”以后，
    /// `live(n)` 还没执行（这 n 次里第一次是交出的那一刻），再 `live(1)` 就执行了。
    ///
    /// 放出的粒子事件（`Event::Particles`）留在 `lv.events`、`mobs.out.events` 里。
    pub fn live(&mut self, n: u32) {
        for _ in 0..n {
            self.player.live(&self.world);
            let cmds = std::mem::take(&mut self.player.fx_cmds);
            self.apply(cmds);
            self.tick(1);
            let cmds = self.take_cmds();
            self.apply(cmds);
            let cmds = self.lv.release_later();
            self.apply(cmds);
        }
    }

    /// `lv.events` 和 `mobs.out.events` 里到现在为止放出的粒子。
    pub fn particles(&self) -> Vec<sim::particle::ParticleCmd> {
        self.lv.events.iter().chain(&self.mobs.out.events).filter_map(|e| if let sim::level::Event::Particles(p) = e { Some(*p) } else { None }).collect()
    }

    /// 编号 `id` 的生物；没有是 None。
    pub fn mob(&self, id: u32) -> Option<&sim::mob::Mob> {
        self.mobs.find(id).map(|i| &self.mobs.list[i])
    }

    /// 测试世界里这一格的方块。
    pub fn at(&self, p: IVec3) -> world::BlockId {
        sim::level::View::block(&self.world, p)
    }
}
