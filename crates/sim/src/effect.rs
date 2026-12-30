//! 模组注册的状态效果（openspec 变更 mod-effects-particles，design.md D1～D5、D11）。
//!
//! - [`MobEffect`]：效果的行为，方法名和默认行为照 26.3 `net.minecraft.world.effect.MobEffect`；
//!   类别、颜色、粒子在 [`MobEffectProps`]。模组在初始化时用 [`Registrar::mob_effect`] 注册，得到 [`Effect`]。
//! - 类型表按注册顺序放，`hooks::Built::install` 装一次就冻结；[`Effect::Mod`] 里的编号是表的下标。
//! - 回调只读目标，要扣血、加血、交命令都记在 [`EffectCtx`] 里，回调返回后由持有目标的一方执行
//!   （玩家在本文件的 `impl Player`，生物在 `mob/effects.rs`）。

use crate::attribute::Attribute;
use crate::hooks::{Cmd, Hooks, Registrar};
use crate::mob::Mob;
use crate::mob::attributes::{AttributeModifier, ModifierOperation};
use crate::particle::ParticleCmd;
use crate::player::Player;
use crate::vitals::{Cause, Effect};
use glam::DVec3;
use std::sync::{Arc, OnceLock};
use world::Identifier;

/// 照 26.3 `MobEffectCategory`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobEffectCategory {
    Beneficial,
    Harmful,
    Neutral,
}

/// 效果的固定数据（`MobEffect` 构造函数的参数）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MobEffectProps {
    pub category: MobEffectCategory,
    /// `0xRRGGBB`。
    pub color: u32,
    /// 身上冒的粒子；不写是 `minecraft:entity_effect` 加上面的颜色。
    pub particle: Option<Identifier>,
    /// 有这个效果时玩家的属性加多少（`addAttributeModifier`），乘（等级 + 1）。
    pub modifiers: [Option<AttributeModifierTemplate>; 4],
}

/// 照 26.3 `MobEffect.AttributeTemplate`。修饰符的 id 是 `<模组 id>:effect.<效果路径>`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttributeModifierTemplate {
    pub attribute: Attribute,
    pub amount: f64,
    pub operation: ModifierOperation,
}

impl MobEffectProps {
    pub fn of(category: MobEffectCategory, color: u32) -> Self {
        Self { category, color, particle: None, modifiers: [None; 4] }
    }

    /// 照 26.3 `MobEffect.addAttributeModifier`，最多四条。只对玩家起作用。
    pub fn attribute_modifier(mut self, attribute: Attribute, amount: f64, operation: ModifierOperation) -> Self {
        let slot = self.modifiers.iter_mut().find(|m| m.is_none()).expect("一种效果最多四条属性修饰符");
        *slot = Some(AttributeModifierTemplate { attribute, amount, operation });
        self
    }

    /// 身上冒这种粒子（`MobEffect(category, color, particleOptions)`）。
    pub fn particle(mut self, id: Identifier) -> Self {
        self.particle = Some(id);
        self
    }
}

/// 效果的行为。
pub trait MobEffect: Send + Sync + 'static {
    /// 这一刻要不要作用；`tick_count` 是剩余刻数（照 `shouldApplyEffectTickThisTick`）。默认只有瞬时的每刻都作用。
    fn should_apply_effect_tick_this_tick(&self, tick_count: i32, amplifier: u8) -> bool {
        let _ = amplifier;
        self.is_instantaneous() && tick_count >= 1
    }
    /// 作用一次（照 `applyEffectTick`）。返回 false：效果当场去掉。瞬时的默认照强度 1 作用。
    fn apply_effect_tick(&self, c: &mut EffectCtx, amplifier: u8) -> bool {
        if self.is_instantaneous() {
            self.apply_instantaneous_effect(c, amplifier, 1.0);
        }
        true
    }
    /// 身上有它时随时能吃东西（代替模组自己给 `Player.canEat` 写的 mixin）。
    fn can_always_eat(&self) -> bool {
        false
    }
    /// 玩家脚下方块的速度系数换成多少（代替模组给 `LivingEntity.getBlockSpeedFactor` 写的 mixin）；`on` 查脚下是什么方块。
    /// None = 照方块自己的。客户端预测和服务端都调，只看参数。
    fn block_speed_factor(&self, on: &dyn Fn() -> world::BlockId) -> Option<f32> {
        let _ = on;
        None
    }
    /// 在蜘蛛网里速度乘多少（原版写死在 `WebBlock.entityInside` 里）；None = 照旧。客户端预测和服务端都调。
    fn cobweb_speed(&self) -> Option<DVec3> {
        None
    }
    /// 带着它的生物、玩家被杀以后从世界里拿走时（照 `onMobRemoved`，`RemovalReason.KILLED`）；别的原因拿走的不调。
    fn on_mob_removed(&self, c: &mut crate::behavior::BlockCtx, mob: &Removed, amplifier: u8) {
        let _ = (c, mob, amplifier);
    }
    /// 玩家刚按下潜行（代替模组在客户端听潜行键）。客户端预测和服务端都调，只改玩家自己。
    fn on_shift_pressed(&self, p: &mut Player) {
        let _ = p;
    }
    /// 这一级的属性修饰符加多少（照 `MobEffect.AttributeTemplate.create`）；`amount` 是登记时写的。
    fn modifier_amount(&self, amount: f64, amplifier: u8) -> f64 {
        amount * (amplifier as f64 + 1.0)
    }
    /// 喝牛奶解不解得掉（照 NeoForge `MobEffect.fillEffectCures`：默认解得掉）。
    fn curable(&self) -> bool {
        true
    }
    /// 瞬时的（照 `isInstantaneous`）：喝药水这类用 [`Cmd::InstantEffect`] 当场作用一次；加到身上的照剩余刻数每刻作用一次。
    fn is_instantaneous(&self) -> bool {
        false
    }
    /// 瞬时效果作用一次（照 `applyInstantaneousEffect`）；`scale` 是强度，0 到 1，喷溅按远近、药水云减半。
    fn apply_instantaneous_effect(&self, c: &mut EffectCtx, amplifier: u8, scale: f64) {
        let _ = (c, amplifier, scale);
    }
    /// 每次加都调，包括身上已经有的（照 `onEffectStarted`）。
    fn on_effect_started(&self, c: &mut EffectCtx, amplifier: u8) {
        let _ = (c, amplifier);
    }
    /// 身上原来没有、第一次加上时调，在 [`Self::on_effect_started`] 之前（照 `onEffectAdded`）。
    fn on_effect_added(&self, c: &mut EffectCtx, amplifier: u8) {
        let _ = (c, amplifier);
    }
}

/// 一次加上的效果（照 26.3 `MobEffectInstance`；没有的字段见变更的 debt.md）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MobEffectInstance {
    pub effect: Effect,
    /// 剩余刻数。
    pub duration: i32,
    /// 等级，从 0 数。
    pub amplifier: u8,
    /// 冒不冒粒子（`visible`）。
    pub visible: bool,
    /// 画不画图标（`showIcon`）。
    pub show_icon: bool,
    /// 信标这类给的，粒子少冒（`ambient`）。
    pub ambient: bool,
}

impl MobEffectInstance {
    /// 粒子和图标都开。
    pub fn new(effect: Effect, duration: i32, amplifier: u8) -> Self {
        Self { effect, duration, amplifier, visible: true, show_icon: true, ambient: false }
    }

    pub fn visible(mut self, on: bool) -> Self {
        self.visible = on;
        self
    }

    pub fn show_icon(mut self, on: bool) -> Self {
        self.show_icon = on;
        self
    }

    pub fn ambient(mut self, on: bool) -> Self {
        self.ambient = on;
        self
    }

    fn flags(&self) -> EffectFlags {
        EffectFlags { visible: self.visible, show_icon: self.show_icon, ambient: self.ambient }
    }

    /// `isShorterDurationThan`：−1 是一直有。
    fn shorter_than(&self, other: &Self) -> bool {
        self.duration != -1 && (self.duration < other.duration || other.duration == -1)
    }

    /// 照 `MobEffectInstance.update`（没有 `hiddenEffect`，design.md D3）。
    pub(crate) fn update(&mut self, new: &Self) {
        let changed = new.amplifier > self.amplifier || new.amplifier == self.amplifier && self.shorter_than(new);
        if changed {
            (self.amplifier, self.duration) = (new.amplifier, new.duration);
        }
        if changed || !new.ambient {
            self.ambient = new.ambient;
        }
        (self.visible, self.show_icon) = (new.visible, new.show_icon);
    }
}

/// 死了、正被拿走的是谁（[`MobEffect::on_mob_removed`]）。
#[derive(Clone, Copy, Debug)]
pub struct Removed {
    pub id: u32,
    pub pos: DVec3,
    pub bbox: crate::Aabb,
    pub player: bool,
}

impl crate::place::Edits<'_> {
    /// `LivingEntity.triggerOnDeathMobEffects`
    pub(crate) fn mob_removed(&mut self, mob: &Removed, effects: &[(Effect, u8)]) {
        for &(e, amplifier) in effects {
            if let Effect::Mod(n) = e
                && let Some(t) = get(n)
            {
                t.behaviour.on_mob_removed(&mut crate::behavior::BlockCtx { e: self }, mob, amplifier);
            }
        }
    }
}

/// 三个开关（只记不是默认的，`Vitals::flags`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectFlags {
    pub visible: bool,
    pub show_icon: bool,
    pub ambient: bool,
}

impl Default for EffectFlags {
    fn default() -> Self {
        Self { visible: true, show_icon: true, ambient: false }
    }
}

// ---------------- 回调的上下文 ----------------

/// 效果在谁身上。
#[derive(Clone, Copy)]
pub enum EffectTarget<'a> {
    Player(&'a Player),
    Mob(&'a Mob),
}

/// 扣血、加血，按回调里的先后。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    Hurt(f32),
    Heal(f32),
    Exhaustion(f32),
}

/// 回调拿到的东西：目标（只读）、确定的随机数、扣血、加血、交出命令。
pub struct EffectCtx<'a> {
    target: EffectTarget<'a>,
    rng: u64,
    pub(crate) ops: Vec<Op>,
    pub(crate) cmds: Vec<Cmd>,
}

impl<'a> EffectCtx<'a> {
    pub(crate) fn new(target: EffectTarget<'a>, rng: u64) -> Self {
        // xorshift 的状态不能是 0
        Self { target, rng: rng | 1, ops: Vec::new(), cmds: Vec::new() }
    }

    pub fn target(&self) -> EffectTarget<'a> {
        self.target
    }

    /// 脚下的位置。
    pub fn pos(&self) -> DVec3 {
        match self.target {
            EffectTarget::Player(p) => p.pos,
            EffectTarget::Mob(m) => m.pos,
        }
    }

    pub fn health(&self) -> f32 {
        match self.target {
            EffectTarget::Player(p) => p.vitals.health,
            EffectTarget::Mob(m) => m.health,
        }
    }

    pub fn max_health(&self) -> f32 {
        match self.target {
            EffectTarget::Player(p) => p.vitals.max_health(),
            EffectTarget::Mob(m) => m.max_hp(),
        }
    }

    /// 治疗和伤害反过来（`LivingEntity.isInvertedHealAndHarm`，实体标签 `inverted_healing_and_harm`）；玩家不反。
    pub fn inverted_heal_and_harm(&self) -> bool {
        matches!(self.target, EffectTarget::Mob(m) if crate::commands::kind_in_vanilla_tag(m.kind, "inverted_healing_and_harm"))
    }

    /// 随机小数 0..1。
    pub fn random_float(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    /// 扣目标的血（魔法伤害，`damageSources().magic()`）。
    pub fn hurt(&mut self, amount: f32) {
        self.ops.push(Op::Hurt(amount));
    }

    /// 给目标加血（`LivingEntity.heal`）。
    pub fn heal(&mut self, amount: f32) {
        self.ops.push(Op::Heal(amount));
    }

    /// 玩家的饥饿消耗改成这么多（`FoodData.setExhaustion`）；生物没有。
    pub fn set_exhaustion(&mut self, amount: f32) {
        self.ops.push(Op::Exhaustion(amount));
    }

    /// 交出一条命令。玩家命令总是给玩家的，目标是生物时也一样。
    pub fn cmd(&mut self, c: Cmd) {
        self.cmds.push(c);
    }

    pub(crate) fn rng(&self) -> u64 {
        self.rng
    }
}

// ---------------- 注册和类型表 ----------------

/// 注册好的一种效果。
pub struct MobEffectType {
    pub id: Identifier,
    pub props: MobEffectProps,
    pub behaviour: Box<dyn MobEffect>,
}

/// 注册过的效果，按注册顺序（扩展槽里）。
#[derive(Default)]
struct Pending(Vec<Arc<MobEffectType>>);

impl Registrar<'_> {
    /// 注册状态效果 `<模组 id>:<path>`（`DeferredRegister<MobEffect>`）。同一个 id 注册两次、路径不合法时 `build` 报错。
    pub fn mob_effect(&mut self, path: &str, props: MobEffectProps, behaviour: impl MobEffect) -> Effect {
        let m = self.mod_id();
        let Some(id) = self.own_id("状态效果", path) else { return Effect::Mod(u16::MAX) };
        let list = &mut self.ext::<Pending>().0;
        if list.iter().any(|t| t.id == id) {
            self.error(format!("模组 {m} 注册状态效果 {id}：这个 id 已经注册过了"));
            return Effect::Mod(u16::MAX);
        }
        let n = list.len() as u16;
        list.push(Arc::new(MobEffectType { id, props, behaviour: Box::new(behaviour) }));
        Effect::Mod(n)
    }
}

static TABLE: OnceLock<Vec<Arc<MobEffectType>>> = OnceLock::new();

/// 装类型表，只能一次（`hooks::Built::install`）。
pub(crate) fn install(h: &Hooks) -> Result<(), String> {
    let list = h.ext::<Pending>().map_or_else(Vec::new, |p| p.0.clone());
    TABLE.set(list).map_err(|_| "状态效果表已经冻结：已经装过一次，不能再装".to_string())
}

/// 装好的模组效果，按编号。
pub fn all() -> &'static [Arc<MobEffectType>] {
    TABLE.get().map_or(&[], |t| t)
}

/// 有这个效果时随时能吃（[`MobEffect::can_always_eat`]）。
pub(crate) fn always_eats(e: Effect) -> bool {
    matches!(e, Effect::Mod(n) if get(n).is_some_and(|t| t.behaviour.can_always_eat()))
}

/// 身上模组效果的行为。
pub(crate) fn behaviours(v: &crate::vitals::Vitals) -> impl Iterator<Item = &'static dyn MobEffect> + '_ {
    v.effects.iter().filter_map(|e| match e.0 {
        Effect::Mod(n) => get(n).map(|t| &*t.behaviour),
        _ => None,
    })
}

/// 是不是瞬时的（`MobEffect.isInstantaneous`）；引擎自带的都不是。
pub fn is_instantaneous(e: Effect) -> bool {
    matches!(e, Effect::Mod(n) if get(n).is_some_and(|t| t.behaviour.is_instantaneous()))
}

/// 编号对应的类型；没装、编号不对时是 None。
pub fn get(n: u16) -> Option<&'static MobEffectType> {
    all().get(n as usize).map(|t| &**t)
}

/// 按完整 id 找。
pub(crate) fn parse(id: &str) -> Option<Effect> {
    all().iter().position(|t| t.id.as_str() == id).map(|i| Effect::Mod(i as u16))
}

/// 原版效果的颜色（26.3 `MobEffects`）；没有颜色数据的（别的模组的）是 None。
fn vanilla_color(e: Effect) -> Option<u32> {
    Some(match e {
        Effect::Speed => 3402751,
        Effect::Slowness => 9154528,
        Effect::Haste => 14270531,
        Effect::MiningFatigue => 4866583,
        Effect::Strength => 16762624,
        Effect::JumpBoost => 16646020,
        Effect::Nausea => 5578058,
        Effect::Regeneration => 13458603,
        Effect::Resistance => 9520880,
        Effect::FireResistance => 16750848,
        Effect::WaterBreathing => 10017472,
        Effect::Blindness => 2039587,
        Effect::NightVision => 12779366,
        Effect::Hunger => 5797459,
        Effect::Weakness => 4738376,
        Effect::Poison => 8889187,
        Effect::Absorption => 2445989,
        Effect::Glowing => 9740385,
        Effect::Luck => 5882118,
        Effect::Unluck => 12624973,
        Effect::SlowFalling => 15978425,
        Effect::BadOmen => 745784,
        Effect::Invisibility => 16185078,
        _ => return None,
    })
}

/// 效果的颜色 0xRRGGBB（`MobEffect.getColor`）；没有颜色数据的是 None。
pub fn color(e: Effect) -> Option<u32> {
    match e {
        Effect::Mod(n) => get(n).map(|t| t.props.color),
        e => vanilla_color(e),
    }
}

/// 身上的效果冒的一个粒子：(粒子, 颜色)；没有颜色数据的效果是 None（design.md D11）。
pub(crate) fn particle_of(e: Effect) -> Option<(Identifier, Option<u32>)> {
    let color = match e {
        Effect::Mod(n) => {
            let p = &get(n)?.props;
            if let Some(id) = p.particle {
                return Some((id, None));
            }
            p.color
        }
        e => vanilla_color(e)?,
    };
    Some((crate::particle::entity_effect(), Some(color)))
}

/// 每刻冒粒子的概率（`tickEffects`）：平常 1/4，隐身 1/15；看得见的效果全是 `ambient` 的再乘 1/5。`list` 是每种的 (冒不冒, `ambient`)。
pub(crate) fn puff_odds(invisible: bool, mut list: impl Iterator<Item = (bool, bool)>) -> f32 {
    let ambient = list.all(|(visible, ambient)| !visible || ambient);
    1.0 / ((if invisible { 15 } else { 4 }) * if ambient { 5 } else { 1 }) as f32
}

/// `LivingEntity.tickEffects` 客户端那半：`odds` 的概率，从 `list` 里随机挑一种，在 `min`～`max` 里随机一个位置冒一个。
/// `rand` 给 0..1 的随机数；`list` 是空的时一次也不取。
pub(crate) fn puff(list: &[(Identifier, Option<u32>)], odds: f32, min: DVec3, max: DVec3, mut rand: impl FnMut() -> f32) -> Option<ParticleCmd> {
    if list.is_empty() || rand() >= odds {
        return None;
    }
    let (particle, color) = list[((rand() * list.len() as f32) as usize).min(list.len() - 1)];
    let k = DVec3::new(rand() as f64, rand() as f64, rand() as f64);
    Some(ParticleCmd { particle, color, scale: 1.0, thing: None, pos: min + (max - min) * k, count: 0, dist: DVec3::ONE, speed: 1.0 })
}

// ---------------- 玩家 ----------------

impl Player {
    /// 加一个效果（照 `LivingEntity.addEffect`）：规则见 [`MobEffectInstance::update`]，再调模组效果的回调。
    pub fn add_effect(&mut self, new: MobEffectInstance) {
        let e = new.effect;
        if let Effect::Mod(n) = e
            && get(n).is_none()
        {
            return;
        }
        let v = &mut self.vitals;
        let mut flags = new.flags();
        let was = v.effect_flags(e);
        let fresh = match v.effects.iter_mut().find(|x| x.0 == e) {
            Some(x) => {
                let mut cur = MobEffectInstance::new(e, x.1, x.2).ambient(was.ambient);
                cur.update(&new);
                flags = cur.flags();
                (x.1, x.2) = (cur.duration, cur.amplifier);
                false
            }
            None => {
                v.effects.push((e, new.duration, new.amplifier));
                true
            }
        };
        v.flags.retain(|f| f.0 != e);
        if flags != EffectFlags::default() {
            v.flags.push((e, flags));
        }
        if e == Effect::Absorption {
            v.absorption = v.absorption.max(4.0 * (new.amplifier as f32 + 1.0));
        }
        if let Effect::Mod(n) = e {
            self.effect_attributes();
            self.effect_call(n, |b, c| {
                if fresh {
                    b.on_effect_added(c, new.amplifier);
                }
                b.on_effect_started(c, new.amplifier);
            });
        }
    }

    /// 瞬时效果当场作用一次（`MobEffect.applyInstantaneousEffect`）；不是瞬时的什么都不做。
    pub fn apply_instant(&mut self, e: Effect, amplifier: u8, scale: f64) {
        self.apply_instant_with(e, amplifier, scale, |p, d| _ = p.hurt(Cause::Magic, d));
    }

    /// 同上，扣血交给 `hurt` 做（有人扔的药水，伤害算他的）。
    pub fn apply_instant_with(&mut self, e: Effect, amplifier: u8, scale: f64, hurt: impl FnMut(&mut Player, f32)) {
        if let (Effect::Mod(n), true) = (e, is_instantaneous(e)) {
            self.effect_call_with(n, |b, c| b.apply_instantaneous_effect(c, amplifier, scale), hurt);
        }
    }

    /// 模组效果带的属性修饰符和身上的效果对上（`addAttributeModifiers`、`removeAttributeModifiers`）。
    /// 去掉效果的地方有好几处，所以加效果时和每刻各对一次；没有哪种效果带修饰符时什么也不做。
    pub(crate) fn effect_attributes(&mut self) {
        for (n, t) in all().iter().enumerate() {
            let Some(id) = t.props.modifiers[0].and_then(|_| Identifier::of(t.id.namespace(), &format!("effect.{}", t.id.path())).ok()) else { continue };
            let amp = self.vitals.amp(Effect::Mod(n as u16));
            for m in t.props.modifiers.iter().flatten() {
                let want = amp.map(|a| t.behaviour.modifier_amount(m.amount, a));
                if want == self.vitals.attrs.modifier(m.attribute, id).map(|x| x.amount) {
                    continue;
                }
                match want {
                    Some(amount) => self.add_attribute_modifier(m.attribute, AttributeModifier { id, amount, operation: m.operation }, false),
                    None => _ = self.remove_attribute_modifier(m.attribute, id),
                }
            }
        }
    }

    /// 调一次模组效果的回调，做掉它记下的扣血、加血，命令放进 [`Player::fx_cmds`]。
    pub(crate) fn effect_call<R: Default>(&mut self, n: u16, f: impl FnOnce(&dyn MobEffect, &mut EffectCtx) -> R) -> R {
        self.effect_call_with(n, f, |p, d| _ = p.hurt(Cause::Magic, d))
    }

    fn effect_call_with<R: Default>(&mut self, n: u16, f: impl FnOnce(&dyn MobEffect, &mut EffectCtx) -> R, mut hurt: impl FnMut(&mut Player, f32)) -> R {
        let Some(t) = get(n) else { return R::default() };
        let mut c = EffectCtx::new(EffectTarget::Player(self), self.vitals.rng);
        let r = f(&*t.behaviour, &mut c);
        let (rng, ops, cmds) = (c.rng(), std::mem::take(&mut c.ops), std::mem::take(&mut c.cmds));
        self.vitals.rng = rng;
        for op in ops {
            match op {
                Op::Hurt(d) => hurt(self, d),
                Op::Heal(d) => {
                    self.vitals.heal_by(d);
                    // 「加」负的（瞬间治疗的等级大到移位溢出）：血最低是 0（LivingEntity.setHealth），到 0 就死
                    if d < 0.0 && self.vitals.health <= 0.0 && self.alive() {
                        self.vitals.health = 0.0;
                        self.die(Cause::Magic);
                    }
                }
                Op::Exhaustion(x) => self.vitals.exhaustion = x,
            }
        }
        self.fx_cmds.extend(cmds);
        r
    }

    /// 模组效果 `n` 走一刻的作用；返回 false：该去掉了。
    pub(crate) fn tick_mod_effect(&mut self, n: u16, left: i32, amp: u8) -> bool {
        let Some(t) = get(n) else { return false };
        if !t.behaviour.should_apply_effect_tick_this_tick(left, amp) {
            return true;
        }
        self.effect_call(n, |b, c| b.apply_effect_tick(c, amp))
    }

    /// 身上的效果冒粒子，顺便清掉已经没有的效果的开关（design.md D4、D11）。
    pub(crate) fn effect_puffs(&mut self) {
        let v = &mut self.vitals;
        if !v.flags.is_empty() {
            let has = &v.effects;
            v.flags.retain(|f| has.iter().any(|x| x.0 == f.0));
        }
        let list: Vec<_> = v.effects.iter().filter(|x| v.effect_flags(x.0).visible).filter_map(|x| particle_of(x.0)).collect();
        if list.is_empty() || !self.alive() {
            return;
        }
        let v = &self.vitals;
        let odds = puff_odds(v.has(Effect::Invisibility), v.effects.iter().map(|x| v.effect_flags(x.0)).map(|f| (f.visible, f.ambient)));
        let b = self.bbox();
        if let Some(p) = puff(&list, odds, b.min, b.max, || self.vitals.rand()) {
            self.fx_cmds.push(Cmd::Particles(p));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_follows_vanilla() {
        let e = Effect::Speed;
        let mut a = MobEffectInstance::new(e, 200, 1).visible(false).show_icon(false);
        a.update(&MobEffectInstance::new(e, 300, 0));
        assert_eq!(a, MobEffectInstance::new(e, 200, 1), "等级低的只换开关");
        a.update(&MobEffectInstance::new(e, 50, 1));
        assert_eq!(a.duration, 200);
        a.update(&MobEffectInstance::new(e, 250, 1));
        assert_eq!(a.duration, 250);
        a.update(&MobEffectInstance::new(e, 5, 2));
        assert_eq!((a.duration, a.amplifier), (5, 2));
        a.update(&MobEffectInstance::new(e, -1, 2));
        assert_eq!(a.duration, -1, "一直有的比多长的都长");
        a.update(&MobEffectInstance::new(e, 9999, 2));
        assert_eq!(a.duration, -1);
    }

    #[test]
    fn ambient_follows_vanilla() {
        let e = Effect::Speed;
        let mut a = MobEffectInstance::new(e, 200, 1).ambient(true);
        a.update(&MobEffectInstance::new(e, 100, 1).ambient(true));
        assert!(a.ambient);
        a.update(&MobEffectInstance::new(e, 100, 0));
        assert!(!a.ambient, "弱的也能把它去掉");
        a.update(&MobEffectInstance::new(e, 100, 1).ambient(true));
        assert!(!a.ambient, "没换掉时长和等级的加不上");
        a.update(&MobEffectInstance::new(e, 300, 1).ambient(true));
        assert!(a.ambient);
        let odds = |inv, l: &[(bool, bool)]| (1.0 / puff_odds(inv, l.iter().copied())).round() as i32;
        assert_eq!([odds(false, &[(true, false)]), odds(true, &[(true, false)]), odds(false, &[(true, true)]), odds(true, &[(true, true)])], [4, 15, 20, 75]);
        assert_eq!([odds(false, &[(true, true), (true, false)]), odds(false, &[(true, true), (false, false)])], [4, 20]);
    }

    #[test]
    fn puff_empty_takes_no_random() {
        assert!(puff(&[], 0.25, DVec3::ZERO, DVec3::ONE, || panic!("不该取随机数")).is_none());
    }

    #[test]
    fn puff_quarter_inside_box() {
        let list = [(crate::particle::entity_effect(), Some(1))];
        let mut seed = 1u64;
        let mut r = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        let got: Vec<_> = (0..4000).filter_map(|_| puff(&list, 0.25, DVec3::ZERO, DVec3::new(1.0, 2.0, 1.0), &mut r)).collect();
        assert!((850..1150).contains(&got.len()), "{}", got.len());
        assert!(got.iter().all(|p| p.pos.cmpge(DVec3::ZERO).all() && p.pos.cmple(DVec3::new(1.0, 2.0, 1.0)).all()));
    }
}
