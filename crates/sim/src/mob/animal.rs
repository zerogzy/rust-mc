//! 模组给原有动物加行为的口子（openspec 变更 farmers-dislikes-mod，design.md D1）。
//!
//! 原模组用 mixin 往原版的 Goal 里插；引擎的动物不跑 Goal，换成在 `think` 的几个固定位置调 [`AnimalExt`]。
//! 一个模组登记一份，每局世界建一份，跨动物的状态放在它自己里面；每只动物自己的账放附件。

use super::ai::ctx::Dyn;
use super::{Env, Event, Kind, Land, Mob, Mobs, Used, path};
use crate::item::Stack;
use crate::hooks::{Cmd, Registrar};
use crate::level::{Level, View};
use crate::behavior::BlockCtx;
use crate::vitals::Cause;
use glam::{DVec3, IVec3};
use world::BlockId;

/// `think` 走到哪一步了。返回 true 的，这一次后面的都不做。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// 长大、倒计时之后，别的都没开始；坐着、睡着的也调。
    Start,
    /// 醒着、没在吃草，逃跑之前。
    Fight,
    /// 打架、求偶之后，跟着吃的走之前。蜜蜂只有这一步：跟着花之后，回巢、采花之前。
    Herd,
    /// 跟着大的走之后，跟主人、吃草、闲逛之前。
    Idle,
}

/// 模组给动物加的行为。方法都有什么也不做的默认写法；`m` 是正拿在手里的那只，`h` 的列表里它那一格是个空壳。
#[allow(unused_variables)]
pub trait AnimalExt: Send {
    /// 每刻一次，动物走之前。
    fn level_tick(&mut self, h: &mut Herd) {}
    /// 每刻一次，在 [`Self::level_tick`] 之前：看一眼地上的东西和方块实体。
    fn survey(&mut self, lv: &Level, items: &[(DVec3, Stack)], players: &[Env]) {}
    /// 每只活着的每刻一次。
    fn tick(&mut self, h: &mut Herd, m: &mut Mob) {}
    /// 想事情：`env` = 它理的那个玩家，`step` = 离上次想隔了几刻。
    fn think(&mut self, at: Moment, h: &mut Herd, env: &Env, m: &mut Mob, step: u16) -> bool {
        false
    }
    /// 这会儿躲 `env` 多远；None = 不躲。躲的时候吃的也哄不住。
    fn wary(&mut self, env: &Env, m: &Mob) -> Option<f64> {
        None
    }
    /// 玩家右键第 `i` 只，牵绳之后、引擎的喂食之前。None = 不归它管。
    fn interact(&mut self, h: &mut Herd, i: usize, held: Option<&'static str>, env: &Env) -> Option<Used> {
        None
    }
    /// `m` 和第 `mate` 只生了一只，编号是 `child`。
    fn born(&mut self, h: &mut Herd, m: &mut Mob, mate: usize, child: u32) {}
    /// 吃完了脚下的草。返回 true = 长毛、长大都由它管了。
    fn grazed(&mut self, h: &mut Herd, m: &mut Mob) -> bool {
        false
    }
    /// `m` 咬了第 `i` 只一口，伤害算完了。
    fn bit(&mut self, h: &mut Herd, m: &mut Mob, i: usize) {}
    /// `m` 正在打的那只死了、没了。
    fn killed(&mut self, m: &mut Mob) {}
    /// 第 `i` 只挨了 `by`（玩家或生物的编号）一下，还没判死没死。
    fn hurt(&mut self, h: &mut Herd, i: usize, by: u32) {}
    /// 会下蛋的每刻一次。返回 true = 下蛋由它管，引擎不下。
    fn lay(&mut self, h: &mut Herd, m: &mut Mob) -> bool {
        false
    }
    /// 蜂巢、蜂箱每隔几刻看一次：在哪、现在是什么方块、里面几只。返回 false = 这会儿出来的蜜蜂不酿蜜。
    fn hive(&mut self, h: &mut Herd, p: IVec3, id: BlockId, bees: usize) -> bool {
        true
    }
    /// 蜜蜂 `m` 飞进了 `p` 的巢（带没带花粉看 `NECTAR`）。
    fn came_home(&mut self, h: &mut Herd, p: IVec3, m: &mut Mob) {}
    /// `p` 的花还有没有蜜：没蜜的蜜蜂不去采。
    fn flower(&self, p: IVec3) -> bool {
        true
    }
    /// 有只蜜蜂在 `p` 的花上采好了粉。
    fn pollinated(&mut self, h: &mut Herd, p: IVec3) {}
    /// 扔出去的蛋孵不孵得出 `kind`。
    fn hatches(&self, kind: Kind) -> bool {
        true
    }
}

/// 建一份 [`AnimalExt`]，每局世界一次。
pub type NewAnimalExt = Box<dyn Fn() -> Box<dyn AnimalExt> + Send + Sync>;

/// 各模组登记的，按登记的先后。
#[derive(Default)]
pub(crate) struct AnimalExts(pub(crate) Vec<NewAnimalExt>);

impl Registrar<'_> {
    /// 给原有动物加行为。
    pub fn animal_ext(&mut self, f: impl Fn() -> Box<dyn AnimalExt> + Send + Sync + 'static) {
        self.ext::<AnimalExts>().0.push(Box::new(f));
    }
}

/// 自己想事情的动物（[`super::kind::Wild::brain`]）：`env`、`step` 同 [`AnimalExt::think`]。
pub type Brain = fn(&mut Herd, &Env, &mut Mob, u16);

/// 自己管挨打（[`super::kind::Wild::struck`]）：`by` = 谁打的（玩家或生物的编号，0 = 环境）。
pub type Struck = fn(&mut Herd, &mut Mob, u32, Cause);

/// 一群动物和它们在的世界：走路、找路、转头、叫、掉东西，和引擎自带的行为用同一套。
pub struct Herd<'a> {
    mobs: &'a mut Mobs,
    w: Land<'a, Dyn<'a>>,
}

impl<'a> Herd<'a> {
    pub(super) fn new(mobs: &'a mut Mobs, view: &'a Dyn<'a>) -> Self {
        Self { mobs, w: Land(view) }
    }

    // ---- 世界 ----

    pub fn view(&self) -> &dyn View {
        self.w.0
    }

    pub fn block(&self, p: IVec3) -> BlockId {
        self.w.0.block(p)
    }

    /// 碰撞用的世界：方块的碰撞箱、有没有加载。
    pub fn blocks(&self) -> &impl crate::collide::Blocks {
        &self.w
    }

    /// 第几刻。
    pub fn tick_count(&self) -> u64 {
        self.mobs.tick
    }

    /// 在场的玩家。
    pub fn players(&self) -> &[Env] {
        &self.mobs.players
    }

    pub fn player(&self, who: u32) -> Option<&Env> {
        self.mobs.player(who)
    }

    /// 规则 `mob_griefing`。
    pub fn griefing(&self) -> bool {
        self.mobs.world.griefing
    }

    /// 规则 `spawn_mobs`。
    pub fn spawning(&self) -> bool {
        self.mobs.world.spawn
    }

    /// 离最近的玩家的距离的平方。
    pub fn reach2(&self, pos: DVec3) -> f64 {
        self.mobs.reach2(pos)
    }

    // ---- 随机数 ----

    /// 0..1
    pub fn float(&mut self) -> f32 {
        self.mobs.f()
    }

    /// 0..n
    pub fn int(&mut self, n: u32) -> u32 {
        self.mobs.n(n)
    }

    /// a..=b
    pub fn between(&mut self, a: u32, b: u32) -> u32 {
        self.mobs.between(a, b)
    }

    // ---- 别的动物 ----

    pub fn list(&self) -> &[Mob] {
        &self.mobs.list
    }

    pub fn list_mut(&mut self) -> &mut [Mob] {
        &mut self.mobs.list
    }

    /// 编号 → 第几只。
    pub fn find(&self, id: u32) -> Option<usize> {
        self.mobs.find(id)
    }

    /// `pos` 附近 `r` 格里 `pick` 点头的最近一只活的（`pick` 拿到它和距离的平方）。只在动物想事情时能用：格子表每刻排一次。
    pub fn closest(&self, pos: DVec3, r: f64, pick: impl Fn(&Mob, f64) -> bool) -> Option<&Mob> {
        let (list, mut best) = (&self.mobs.list, (f64::MAX, None));
        self.mobs.grid.near(pos, r, |j| {
            // 格子表排完以后又生出来的不在里面
            let Some(o) = list.get(j) else { return };
            let d = o.pos.distance_squared(pos);
            if o.alive() && d < best.0 && d <= r * r && pick(o, d) {
                best = (d, Some(o));
            }
        });
        best.1
    }

    /// 放一只，返回编号。`cold` = 雪地里（皮毛不一样）。
    pub fn spawn(&mut self, kind: Kind, pos: DVec3, baby: bool, cold: bool) -> u32 {
        self.mobs.spawn(kind, pos, baby, cold)
    }

    /// 照着给的放一只（换一个新编号），返回编号。
    pub fn add(&mut self, m: Mob) -> u32 {
        self.mobs.add(m)
    }

    /// 是不是玩家 `who` 驯服的。
    pub fn owned_by(&self, m: &Mob, who: u32) -> bool {
        self.mobs.owned_by(m, who)
    }

    /// 打不打得着这个玩家（生存模式，不是和平难度）。
    pub fn can_hit(&self, env: &Env) -> bool {
        self.mobs.can_hit(env)
    }

    /// 怕人的、主动打人的该看哪个玩家：打得着的里最近的。None = 就看它正理的那个。
    pub fn rival(&self, m: &Mob) -> Option<Env> {
        self.mobs.rival(m)
    }

    // ---- 走路、转头 ----

    /// 去 `p`：直着能走就直走，不行且 `must` 时才找路。`pace` 是种类速度的倍数。
    pub fn go(&mut self, m: &mut Mob, p: DVec3, pace: f32, must: bool) {
        self.mobs.go(&self.w, m, p, pace, must);
    }

    /// 随便走走；`from` = 要远离的地方。
    pub fn wander(&mut self, m: &mut Mob, range: u32, pace: f32, from: Option<DVec3>) {
        self.mobs.wander(&self.w, m, range, pace, from);
    }

    /// 蜜蜂飞过去，挡着的绕开。
    pub fn fly(&mut self, m: &mut Mob, p: DVec3, pace: f32) {
        self.mobs.head_for(&self.w, m, p, pace);
    }

    /// 停下，忘掉要去哪。
    pub fn stop(&self, m: &mut Mob) {
        m.stop();
    }

    /// 看玩家、东张西望。
    pub fn gaze(&mut self, env: &Env, m: &mut Mob, step: u16) {
        let d2 = env.flat2(m.pos);
        self.mobs.gaze(env, m, step, d2);
    }

    /// 转头看 `p`。
    pub fn look_at(&mut self, m: &mut Mob, p: DVec3, step: u16) {
        let (yaw, pitch) = super::brain::facing(p - m.pos);
        self.mobs.face(m, yaw, pitch, step);
    }

    /// 看得见 `p` 吗。
    pub fn sees(&self, m: &Mob, p: DVec3) -> bool {
        self.mobs.sees(&self.w, m, p)
    }

    /// 从 `a` 到 `b` 中间没有方块挡着。
    pub fn clear(&self, a: DVec3, b: DVec3) -> bool {
        crate::collide::raycast(&self.w, a, b).is_none()
    }

    /// 这种动物站得进这一格吗。
    pub fn stands(&self, kind: Kind, p: IVec3) -> bool {
        path::stands(&self.w, kind, p)
    }

    // ---- 做的事 ----

    /// 在 `pos` 放声音。
    pub fn cry(&mut self, pos: DVec3, name: &'static str, volume: f32, pitch: f32) {
        self.mobs.out.cry(pos, name, volume, pitch);
    }

    /// 随口叫一声，该叫哪种由引擎挑。
    pub fn ambient(&mut self, m: &Mob) {
        self.mobs.say(m);
    }

    /// `pos` 附近冒一团粒子。
    pub fn puff(&mut self, kind: &'static str, pos: DVec3, spread: DVec3, count: u32) {
        self.mobs.out.events.push(Event::Puff { kind, pos, spread, count });
    }

    /// `pos` 附近崩出几片物品 `name` 的碎屑。
    pub fn bits(&mut self, name: &str, pos: DVec3, count: u32) {
        if let Some(id) = world::blocks::reg().item(name) {
            self.mobs.out.events.push(Event::Bits { id, pos, count });
        }
    }

    /// 掉一样东西。
    pub fn drop(&mut self, pos: DVec3, name: &str, n: u32) {
        self.mobs.out.drop(pos, name, n);
    }

    /// 换掉一格方块。
    pub fn set_block(&mut self, p: IVec3, id: BlockId) {
        self.mobs.out.blocks.push((p.to_array(), id));
    }

    /// 弄坏一格方块：没了，冒碎屑，不掉东西。
    pub fn destroy(&mut self, p: IVec3) {
        let id = self.block(p);
        self.mobs.out.events.push(Event::Broke { pos: p, id });
        self.set_block(p, world::AIR);
    }

    /// 掀开、合上箱子盖。
    pub fn lid(&mut self, p: IVec3, open: bool) {
        self.mobs.out.events.push(Event::Lid { pos: p, open });
    }

    /// 动物都走完以后拿着能写的世界做一步。
    pub fn edit(&mut self, f: impl FnOnce(&mut BlockCtx) + Send + 'static) {
        self.mobs.out.edits.push(Box::new(|e| f(&mut BlockCtx { e })));
    }

    /// 吃掉地上 `pos` 那里的一个 `name`。
    pub fn eat_item(&mut self, pos: DVec3, name: &'static str) {
        self.mobs.out.eaten.push((pos, name));
    }

    /// 打玩家 `who` 一下。
    pub fn hit_player(&mut self, m: &Mob, damage: f32, who: u32) {
        self.mobs.out.hit(m.kind, m.id, damage, m.pos, who, true);
    }

    /// 正拿在手里的这只自己受伤（饿的、烧的）。
    pub fn wound(&mut self, m: &mut Mob, cause: Cause, damage: f32) {
        self.mobs.wound(self.w.0, m, cause, damage);
    }

    /// 让玩家 `who` 执行一条命令（提示、给东西、改附件）。
    pub fn tell(&mut self, who: u32, c: Cmd) {
        self.mobs.out.asks.push((who, c));
    }
}

impl Mobs {
    /// 装着的模组给动物加的行为；没有模组登记时是空的。
    pub(super) fn new_exts(hooks: &crate::hooks::Hooks) -> Vec<Box<dyn AnimalExt>> {
        hooks.ext::<AnimalExts>().map_or_else(Vec::new, |l| l.0.iter().map(|f| f()).collect())
    }

    /// 把登记的逐个叫一遍，第一个返回 Some 的作数。没有登记时只有一次判断。
    #[inline]
    pub(super) fn ask<R>(&mut self, v: &dyn View, f: impl FnMut(&mut dyn AnimalExt, &mut Herd) -> Option<R>) -> Option<R> {
        if self.exts.is_empty() {
            return None;
        }
        self.ask_slow(v, f)
    }

    #[inline(never)]
    fn ask_slow<R>(&mut self, v: &dyn View, mut f: impl FnMut(&mut dyn AnimalExt, &mut Herd) -> Option<R>) -> Option<R> {
        // 取出来：它要用整个 `Mobs`。它里面再惹出来的（比如打伤别的）不再叫它
        let mut exts = std::mem::take(&mut self.exts);
        let view = Dyn(v);
        let mut h = Herd::new(self, &view);
        let r = exts.iter_mut().find_map(|x| f(&mut **x, &mut h));
        self.exts = exts;
        r
    }

    /// 同 [`Self::ask`]，每个都叫。
    #[inline]
    pub(super) fn tell_exts(&mut self, v: &dyn View, mut f: impl FnMut(&mut dyn AnimalExt, &mut Herd)) {
        self.ask(v, |x, h| {
            f(x, h);
            None::<()>
        });
    }

    /// 走到 `at` 这一步：有模组接手了就是 true。
    #[inline]
    pub(super) fn step_in(&mut self, v: &dyn View, at: Moment, env: &Env, m: &mut Mob, step: u16) -> bool {
        self.ask(v, |x, h| x.think(at, h, env, m, step).then_some(())).is_some()
    }

    /// 见 [`AnimalExt::wary`]。
    pub(super) fn wary(&mut self, env: &Env, m: &Mob) -> Option<f64> {
        self.exts.iter_mut().find_map(|x| x.wary(env, m))
    }

    /// 见 [`AnimalExt::survey`]。拿着整局游戏的一方每刻在 [`Mobs::tick_all`] 之前调。
    pub fn survey(&mut self, lv: &Level, items: &[(DVec3, Stack)], players: &[Env]) {
        self.exts.iter_mut().for_each(|x| x.survey(lv, items, players));
    }
}
