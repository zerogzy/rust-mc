//! Goal 看得见、动得了的东西（openspec 变更 mod-entity-ai，design.md D3）。内置的 Goal 也只用这里的方法。

use super::super::attributes::AttributeModifier;
use super::super::types::{self, Attribute};
use super::super::{Env, Kind, Land, Mob, Mobs, PLAYER, effects, is_player, nearest};
use super::Flags;
use crate::attach::{AttachData, AttachKey};
use crate::collide::Aabb;
use crate::enchantment::{Being, Value};
use crate::enchantment_helper::{self, Source};
use crate::hooks::Cmd;
use crate::level::{Event, View};
use crate::vitals::Cause;
use glam::{DVec3, IVec3};
use world::{BlockId, Identifier};

/// 擦掉类型的世界（Goal 是 trait 对象，方法不能带类型参数）。
pub(in crate::mob) struct Dyn<'a>(pub(in crate::mob) &'a dyn View);

impl View for Dyn<'_> {
    fn block(&self, p: IVec3) -> BlockId {
        self.0.block(p)
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        self.0.light(p)
    }
    fn loaded(&self, cx: i32, cz: i32) -> bool {
        self.0.loaded(cx, cz)
    }
    fn height(&self) -> world::LevelHeight {
        self.0.height()
    }
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        self.0.growing(cx, cz)
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        self.0.roof(x, z)
    }
    fn climate(&self, x: i32, z: i32) -> world::climate::Climate {
        self.0.climate(x, z)
    }
    fn biome_at(&self, p: IVec3) -> Option<world::BiomeKey> {
        self.0.biome_at(p)
    }
    fn biome_data(&self) -> Option<&std::sync::Arc<world::biome::Biomes>> {
        self.0.biome_data()
    }
    fn spawn_boxes(&self, cx: i32, cz: i32) -> &[world::biome::SpawnBox] {
        self.0.spawn_boxes(cx, cz)
    }
    fn is_biome(&self, p: IVec3, name: &str) -> Option<bool> {
        self.0.is_biome(p, name)
    }
    fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        self.0.biomes(x, z)
    }
    fn nests(&self, cx: i32, cz: i32) -> Vec<IVec3> {
        self.0.nests(cx, cz)
    }
    fn blocks_in(&self, cx: i32, cz: i32, want: &dyn Fn(BlockId) -> bool) -> Vec<(IVec3, BlockId)> {
        self.0.blocks_in(cx, cz, want)
    }
}

/// 指着一个实体。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityRef {
    /// 玩家（实体编号，见 `mob::player_id`）。
    Human(u32),
    /// 生物编号。
    Mob(u32),
}

#[allow(non_upper_case_globals)]
impl EntityRef {
    /// 0 号玩家；只有一个玩家时就是他。
    pub const Player: Self = Self::Human(PLAYER);
}

impl EntityRef {
    pub(in crate::mob) fn from_id(id: u32) -> Option<Self> {
        match id {
            0 => None,
            n if is_player(n) => Some(Self::Human(n)),
            n => Some(Self::Mob(n)),
        }
    }

    pub(in crate::mob) fn id(self) -> u32 {
        match self {
            Self::Human(n) | Self::Mob(n) => n,
        }
    }

    pub fn is_player(self) -> bool {
        matches!(self, Self::Human(_))
    }
}

/// 一个活着的实体这一刻的样子。
#[derive(Clone, Copy, Debug)]
pub struct EntityView {
    pub entity: EntityRef,
    pub pos: DVec3,
    pub eye: DVec3,
    pub bbox: Aabb,
}

fn view(p: &Env) -> EntityView {
    EntityView { entity: EntityRef::Human(p.who), pos: p.pos, eye: p.eye, bbox: p.bbox }
}

/// 实体的种类（Goal 构造参数里的 `Class<? extends LivingEntity>`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetType {
    Player,
    Mob(Kind),
    /// 哪种生物都行，玩家不算（`Mob.class`）。
    AnyMob,
    /// 引擎里没有的种类：谁都不是。
    Unknown,
}

impl TargetType {
    /// 按实体类型全名：`minecraft:player`、原有种类、模组类型。
    pub fn named(name: &str) -> Self {
        if name == "minecraft:player" {
            return Self::Player;
        }
        Identifier::parse(name).ok().and_then(effects::kind_of).map_or(Self::Unknown, Self::Mob)
    }
}

/// 挑落脚点时看得到的东西（`PathfinderMob.getWalkTargetValue(pos, level)`）。
pub struct WalkTarget<'a> {
    pub pos: IVec3,
    /// 是哪种生物在挑。
    pub kind: Kind,
    view: &'a dyn View,
    night: bool,
}

impl<'a> WalkTarget<'a> {
    pub fn new(kind: Kind, pos: IVec3, view: &'a dyn View, night: bool) -> Self {
        Self { pos, kind, view, night }
    }

    /// 读一格方块（`LevelReader.getBlockState`）。
    pub fn block(&self, p: IVec3) -> BlockId {
        self.view.block(p)
    }

    /// 一格的 (天空光, 方块光)。
    pub fn light(&self, p: IVec3) -> [u8; 2] {
        self.view.light(p)
    }

    /// 脚下那一格的方块在不在方块标签 `tag`（不带 `#`）里。
    pub fn below_is(&self, tag: &str) -> bool {
        world::blocks::reg().tag(self.view.block(self.pos - IVec3::Y), tag)
    }

    /// `LevelReader.getPathfindingCostFromLightLevels`：亮度曲线（`DimensionType` 主世界，环境光 0）减 0.5。
    pub fn light_cost(&self) -> f32 {
        let [sky, block] = self.view.light(self.pos);
        // 夜里天空光减 11（skyDarken）
        let l = sky.saturating_sub(if self.night { 11 } else { 0 }).max(block) as f32 / 15.0;
        l / (4.0 - 3.0 * l) - 0.5
    }

    /// `Animal.getWalkTargetValue`：脚下是草方块 10，否则看亮度。
    pub fn animal(&self) -> f32 {
        if world::blocks::reg().block(self.view.block(self.pos - IVec3::Y)).name == "grass_block" { 10.0 } else { self.light_cost() }
    }

    /// `Monster.getWalkTargetValue`：越暗越好。
    pub fn monster(&self) -> f32 {
        -self.light_cost()
    }
}

/// `Entity.getEyePosition`
pub(super) fn eye_of(m: &Mob) -> DVec3 {
    m.eye()
}

/// Goal 每个方法拿到的上下文：这只生物，加上它看得见的世界。
pub struct GoalCtx<'a> {
    pub(in crate::mob) mobs: &'a mut Mobs,
    pub(in crate::mob) w: Land<'a, Dyn<'a>>,
    pub(in crate::mob) env: &'a Env,
    pub(in crate::mob) m: &'a mut Mob,
    pub(in crate::mob) disabled: Flags,
}

impl GoalCtx<'_> {
    // ---- 这只生物 ----

    pub fn mob(&self) -> &Mob {
        self.m
    }

    /// `AbstractVillager.addOffersFromTradeSet`：照 `trade_set` 掷几笔交易交给 `done`。战利品函数要整个世界才掷得了，
    /// 所以不是当场给，全部生物走完这一刻时办。
    pub fn roll_offers(&mut self, trade_set: &str, done: crate::trading::OffersDone) {
        self.mobs.out.offers.push(crate::trading::OfferRequest { mob: self.m.id, trade_set: trade_set.into(), done });
    }

    pub fn position(&self) -> DVec3 {
        self.m.pos
    }

    /// 这一刻开始时的位置（`xo`、`yo`、`zo`）。
    pub fn old_position(&self) -> DVec3 {
        self.m.old
    }

    pub fn eye_position(&self) -> DVec3 {
        eye_of(self.m)
    }

    /// `tickCount`：进世界以后第几刻，从 1 数。
    pub fn tick_count(&self) -> u32 {
        self.m.ext.as_ref().map_or(0, |e| e.tick_count)
    }

    /// `getNoActionTime`
    pub fn no_action_time(&self) -> u32 {
        self.m.ext.as_ref().map_or(0, |e| e.no_action)
    }

    /// `random.nextInt(n)`：0..n。
    pub fn random_int(&mut self, n: i32) -> i32 {
        self.mobs.n(n.max(1) as u32) as i32
    }

    /// `random.nextFloat()`：0..1。
    pub fn random_float(&mut self) -> f32 {
        self.mobs.f()
    }

    /// `getAttributeValue`
    pub fn attribute_value(&self, a: Attribute) -> f64 {
        self.m.attribute_value(a)
    }

    /// 加修饰符，同一个 id 的换掉；`permanent` = 随存档。
    pub fn add_modifier(&mut self, a: Attribute, m: AttributeModifier, permanent: bool) {
        self.m.add_modifier(a, m, permanent);
    }

    pub fn remove_modifier(&mut self, a: Attribute, id: Identifier) -> bool {
        self.m.remove_modifier(a, id)
    }

    /// 实体类声明的字段（`EntityClass::fields`）；没有声明、类型对不上时是 None。
    pub fn data<T: 'static>(&self) -> Option<&T> {
        self.m.data()
    }

    pub fn data_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.m.data_mut()
    }

    /// 读附件，没有时是默认值。
    pub fn get_data<T: AttachData>(&self, key: AttachKey<T>) -> T {
        self.m.get_data(key)
    }

    pub fn set_data<T: AttachData>(&mut self, key: AttachKey<T>, value: T) -> Option<T> {
        self.m.set_data(key, value)
    }

    /// 最近一次受伤的原因（`getLastDamageSource`）：40 刻以内的。
    pub fn last_damage_source(&self) -> Option<Cause> {
        let e = self.m.ext.as_ref()?;
        e.last_damage.filter(|d| e.tick_count.saturating_sub(d.1) <= 40).map(|d| d.0)
    }

    /// 最近一次受伤是谁打的（`DamageSource.getEntity`）；环境伤害是 None。
    pub fn last_damage_attacker(&self) -> Option<EntityRef> {
        self.m.ext.as_ref()?.last_damage_by
    }

    /// 最近被谁打的、那是第几刻（`getLastHurtByMob`、`getLastHurtByMobTimestamp`）；100 刻后忘掉。
    pub fn last_hurt_by(&self) -> Option<(EntityRef, u32)> {
        self.m.ext.as_ref()?.last_hurt_by
    }

    /// 开关行为选择器的标志（`goalSelector.setControlFlag`）：关掉的标志，占着它的 Goal 停下、不再开始。
    pub fn set_control_flag(&mut self, flags: Flags, enabled: bool) {
        self.disabled = self.disabled.with(flags, !enabled);
    }

    // ---- 世界 ----

    pub fn block(&self, p: IVec3) -> BlockId {
        self.w.0.block(p)
    }

    /// 累计的时刻（`getDayTime`，不取余）。
    pub fn clock(&self) -> i64 {
        self.env.clock
    }

    /// 交一条命令（改世界、改玩家的事都走命令，和事件处理器一样）。
    pub fn cmd(&mut self, c: Cmd) {
        self.mobs.out.events.push(Event::Cmd(c));
    }

    /// 在这只生物的位置放声音（`playSound`）。
    pub fn play_sound(&mut self, name: &'static str, volume: f32, pitch: f32) {
        let pos = self.m.pos;
        self.mobs.out.cry(pos, name, volume, pitch);
    }

    // ---- 别的实体 ----

    /// 最近的玩家；死了、旁观、藏起来的不算。
    pub fn player(&self) -> Option<EntityView> {
        self.nearest_player(|_, _| true)
    }

    /// `pick` 点头的玩家里最近的（`getNearestPlayer`）；死了、旁观、藏起来的不算。
    pub(super) fn nearest_player(&self, pick: impl Fn(&Env, &EntityView) -> bool) -> Option<EntityView> {
        nearest(&self.mobs.players, self.m.pos, |p| p.seen && pick(p, &view(p))).map(view)
    }

    /// 看得见的玩家；不是玩家、死了、旁观的是 None。
    fn human(&self, e: EntityRef) -> Option<&Env> {
        let EntityRef::Human(id) = e else { return None };
        self.mobs.player(id).filter(|p| p.seen)
    }

    /// 活着的实体这一刻的样子；死了、不在了是 None。
    pub fn entity(&self, e: EntityRef) -> Option<EntityView> {
        let dying = |id| self.mobs.get(id).is_some_and(|o| !o.alive());
        self.present(e).filter(|_| !matches!(e, EntityRef::Mob(id) if dying(id)))
    }

    /// 同上，正在死、还没从世界里拿走的生物也算。
    pub(in crate::mob) fn present(&self, e: EntityRef) -> Option<EntityView> {
        match e {
            EntityRef::Human(_) => self.human(e).map(view),
            EntityRef::Mob(id) => self.mobs.get(id).map(|o| EntityView { entity: e, pos: o.pos, eye: eye_of(o), bbox: o.bbox() }),
        }
    }

    /// 生物的种类；玩家、不在了的是 None。
    pub fn kind_of(&self, e: EntityRef) -> Option<Kind> {
        match e {
            EntityRef::Human(_) => None,
            EntityRef::Mob(id) => self.mobs.get(id).map(|o| o.kind),
        }
    }

    /// 能不能打它（`LivingEntity.canAttack`）：玩家要是生存模式，实体类另外说的见 [`types::EntityClass::can_attack`]。
    pub fn can_attack(&self, e: EntityRef) -> bool {
        let rule = types::get(self.m.kind).and_then(|t| t.builder.class.can_attack);
        let there = match e {
            EntityRef::Human(_) => self.human(e).is_some_and(|p| self.mobs.can_hit(p)),
            EntityRef::Mob(id) => id != self.m.id && self.entity(e).is_some(),
        };
        there && rule.is_none_or(|f| f(self.m, self.kind_of(e)))
    }

    /// `isAlliedTo`：和它是一个队的。
    pub fn is_allied_to(&self, e: EntityRef) -> bool {
        self.mobs.teams.allied(self.m.id, e.id())
    }

    /// 能打、而且不是一个队的（`TargetingConditions.forCombat` 里的那两条）。
    pub fn hostile_to(&self, e: EntityRef) -> bool {
        self.can_attack(e) && !self.is_allied_to(e)
    }

    /// 最近的、`pick` 点头的那种实体（`getNearestEntity`、`getNearestPlayer`）：水平 `range` 格、上下 `vertical` 格以内，不算自己。
    pub fn nearest(&self, what: TargetType, range: f64, vertical: f64, pick: impl Fn(&Self, &EntityView) -> bool) -> Option<EntityView> {
        let area = self.m.bbox().inflate(DVec3::new(range, vertical, range));
        let good = |v: &EntityView| area.intersects(&v.bbox) && pick(self, v);
        match what {
            TargetType::Unknown => None,
            TargetType::Player => self.nearest_player(|_, v| good(v)),
            TargetType::AnyMob | TargetType::Mob(_) => {
                let only = if let TargetType::Mob(k) = what { Some(k) } else { None };
                // 一样远的取编号小的：结果和格子表的顺序无关
                let mut best: Option<(f64, u32, EntityView)> = None;
                self.mobs.grid.near(self.m.pos, range + 2.0, |j| {
                    let Some(o) = self.mobs.list.get(j).filter(|o| only.is_none_or(|k| o.kind == k) && o.alive() && o.id != self.m.id) else { return };
                    let d = o.pos.distance_squared(self.m.pos);
                    if best.as_ref().is_none_or(|b| (d, o.id) < (b.0, b.1))
                        && let Some(v) = self.entity(EntityRef::Mob(o.id)).filter(good)
                    {
                        best = Some((d, o.id, v));
                    }
                });
                best.map(|b| b.2)
            }
        }
    }

    /// 看不看得见（`Sensing.hasLineOfSight`：眼睛到眼睛没有方块挡着）。
    pub fn has_line_of_sight(&self, e: EntityRef) -> bool {
        self.entity(e).is_some_and(|v| self.mobs.sees(&self.w, self.m, v.eye))
    }

    /// `LivingEntity.getVisibilityPercent`：潜行、隐身（穿得越多越显眼）、戴着这种生物的头，都让它从更近才看得到。
    fn visibility(&self, e: EntityRef) -> f64 {
        let (sneaking, invisible, worn, head) = match e {
            EntityRef::Human(id) => {
                let Some(p) = self.human(e) else { return 1.0 };
                (p.sneaking, self.mobs.invisible_players.contains(&id), p.worn.iter().flatten().count(), p.worn[3])
            }
            EntityRef::Mob(id) => {
                let Some(o) = self.mobs.get(id) else { return 1.0 };
                let [_, _, worn @ ..] = o.gear();
                (false, o.invisible(), worn.iter().flatten().count(), worn[3].map(|s| s.name()))
            }
        };
        let mut v = if sneaking { 0.8 } else { 1.0 };
        if invisible {
            v *= 0.7 * (worn as f64 / 4.0).max(0.1);
        }
        // Items 里 loweredMobVisibility 的四种头
        let fooled: &[&str] = match head {
            Some("skeleton_skull") => &["skeleton"],
            Some("zombie_head") => &["zombie"],
            Some("creeper_head") => &["creeper"],
            Some("piglin_head") => &["piglin", "piglin_brute"],
            _ => &[],
        };
        if !fooled.is_empty() && fooled.iter().any(|n| TargetType::named(&format!("minecraft:{n}")) == TargetType::Mob(self.m.kind)) {
            v *= 0.5;
        }
        v
    }

    /// `TargetingConditions.test`：距离（照 [`Self::visibility`] 打折，至少 2 格）和看不看得见。
    pub fn targeting(&self, v: &EntityView, range: f64, must_see: bool) -> bool {
        let visible = self.visibility(v.entity);
        v.pos.distance_squared(self.m.pos) <= (range * visible).max(2.0).powi(2) && (!must_see || self.has_line_of_sight(v.entity))
    }

    // ---- 目标 ----

    /// `getTarget`：死了、不在了是 None。
    pub fn target(&self) -> Option<EntityRef> {
        self.m.target_ref().filter(|&t| self.entity(t).is_some())
    }

    pub fn set_target(&mut self, t: Option<EntityRef>) {
        self.m.target = t.map_or(0, EntityRef::id);
        if let Some(f) = types::get(self.m.kind).and_then(|k| k.builder.class.on_set_target) {
            f(self, t);
        }
    }

    /// 碰撞箱往外扩 `grow` 的地方里有没有一只 `kind`、`pick` 说算的（`getEntitiesOfClass`），不算自己。
    pub fn any_nearby(&self, kind: Kind, grow: DVec3, pick: impl Fn(&Mob) -> bool) -> bool {
        let area = self.m.bbox().inflate(grow);
        self.mobs.list.iter().any(|o| o.kind == kind && o.id != self.m.id && o.death == 0 && o.bbox().intersects(&area) && pick(o))
    }

    /// `HurtByTargetGoal.alertOthers`：水平跟踪距离、上下 10 格里还没有目标的同类，`pick` 说算的（重写的 `alertOther`）目标都设成 `t`。
    pub fn alert_others_if(&mut self, t: EntityRef, pick: impl Fn(&Mob) -> bool) {
        let within = self.attribute_value(Attribute::FollowRange);
        let (kind, me) = (self.m.kind, self.m.id);
        let area = Aabb { min: self.m.pos, max: self.m.pos + DVec3::ONE }.inflate(DVec3::new(within, 10.0, within));
        let teams = &self.mobs.teams;
        for o in &mut self.mobs.list {
            if o.kind == kind && o.id != me && o.id != t.id() && o.alive() && o.target == 0 && o.bbox().intersects(&area) && !teams.allied(o.id, t.id()) && pick(o) {
                o.target = t.id();
            }
        }
    }

    /// `Mob.isWithinMeleeAttackRange`：碰撞箱水平外扩 `sqrt(2.04) - 0.6` 以后碰得到。
    pub fn within_melee_range(&self, e: EntityRef) -> bool {
        let reach = 2.04f32.sqrt() as f64 - 0.6;
        self.entity(e).is_some_and(|v| self.m.bbox().inflate(DVec3::new(reach, 0.0, reach)).intersects(&v.bbox))
    }

    /// `doHurtTarget`：实体类重写了的走它的，没有的见 [`Self::super_do_hurt_target`]。挥一下手。
    pub fn do_hurt_target(&mut self, e: EntityRef) -> bool {
        self.m.cooldown = 6;
        match types::get(self.m.kind).and_then(|t| t.builder.class.do_hurt_target) {
            Some(f) => f(self, e),
            None => self.super_do_hurt_target(e),
        }
    }

    /// `Mob.doHurtTarget`：按攻击伤害属性打一下，击退 0.4。打玩家的交给持有玩家的一方结算（护甲、无敌时间都算）。
    pub fn super_do_hurt_target(&mut self, e: EntityRef) -> bool {
        let mut damage = self.m.attribute_value(Attribute::AttackDamage) as f32;
        let weapon = self.mobs.weapon(self.m, false);
        let target = match e {
            EntityRef::Human(_) => Some(Being::some_player()),
            EntityRef::Mob(id) => self.mobs.get(id).map(Being::mob),
        };
        if let Some(this) = target.filter(|_| !weapon.is_empty()) {
            let src = Source::melee(Cause::Mob(self.m.kind), Being::mob(self.m));
            let mobs = &mut *self.mobs;
            damage = enchantment_helper::change(&weapon, Value::Damage, this, &src, &mut || mobs.f(), damage);
        }
        self.strike_entity(e, damage, true)
    }

    /// `hurtServer(level, damageSources().mobAttack(this), damage)`
    pub fn hurt_entity(&mut self, e: EntityRef, damage: f32) -> bool {
        self.strike_entity(e, damage, false)
    }

    /// 同 [`Self::hurt_entity`]，`effects` = 打伤了接着算附魔的事（`EnchantmentHelper.doPostAttackEffects`：荆棘、火焰附加）。
    pub fn strike_entity(&mut self, e: EntityRef, damage: f32, effects: bool) -> bool {
        match e {
            EntityRef::Human(id) => {
                if !self.can_attack(e) {
                    return false;
                }
                if effects {
                    self.mobs.out.hit(self.m.kind, self.m.id, damage, self.m.pos, id);
                } else {
                    self.mobs.out.hits.push((self.m.kind, damage, self.m.pos, id));
                }
                self.mobs.quarrel(id, self.m.id); // 狗来帮主人
                true
            }
            EntityRef::Mob(id) => {
                let Some(j) = self.mobs.find(id) else { return false };
                let grounded = self.mobs.list[j].on_ground;
                let hurt = self.mobs.hurt_from(self.w.0, j, damage, Cause::Mob(self.m.kind), self.m.id, Some(self.m.pos), 0.4);
                if hurt && effects {
                    self.mobs.extra_push(self.m, j, grounded);
                    self.mobs.after_bite(self.w.0, self.m, j);
                }
                hurt
            }
        }
    }

    /// 扔出一个物品（[`crate::Level::throw_item`]），从眼睛下 0.1 处，扔的人是它自己。
    pub fn throw_item(&mut self, item: crate::item::Stack, velocity: DVec3, gravity: f64) {
        let (at, by) = (self.m.pos + DVec3::Y * (self.m.eye_height() - 0.1), self.m.id);
        self.mobs.out.edits.push(Box::new(move |e| e.lv.throw_item(at, velocity, item, gravity, by)));
    }

    // ---- 走、看、跳 ----

    /// `PathNavigation.moveTo(x, y, z, speedModifier)`：走得到（或者能走近一点）时返回 true。
    pub fn move_to(&mut self, p: DVec3, speed: f64) -> bool {
        self.mobs.go(&self.w, self.m, p, speed as f32, true);
        self.m.goal.is_some()
    }

    /// `PathNavigation.setSpeedModifier`
    pub fn set_speed(&mut self, speed: f64) {
        self.m.pace = speed as f32;
    }

    /// `PathNavigation.stop`
    pub fn stop_navigation(&mut self) {
        self.m.stop();
    }

    /// `PathNavigation.isDone`
    pub fn navigation_done(&self) -> bool {
        self.m.goal.is_none()
    }

    /// `LookControl.setLookAt`：接下来 2 刻把头转向这个点。
    pub fn look_at(&mut self, p: DVec3) {
        self.m.ext_mut().look = Some((p, 2));
    }

    /// `JumpControl.jump`
    pub fn jump(&mut self) {
        if self.m.on_ground {
            self.m.vel.y = 0.42;
            self.m.on_ground = false;
        }
    }

    /// 有没有自己的主意（`isEffectiveAi`）：`NoAI` 的没有。
    pub fn is_effective_ai(&self) -> bool {
        !self.m.has(super::flag::NO_AI)
    }

    /// 在水里（`isInWater`）。
    pub fn in_water(&self) -> bool {
        self.m.wet
    }

    /// 这一格当落脚点有多好：实体类登记的，没登记照 `Animal`。
    pub fn walk_target_value(&self, pos: IVec3) -> f32 {
        let t = WalkTarget { pos, kind: self.m.kind, view: self.w.0, night: self.env.night() };
        match types::get(self.m.kind).and_then(|t| t.builder.class.walk_target_value) {
            Some(f) => f(&t),
            None => t.animal(),
        }
    }

    /// `DefaultRandomPos.getPos`（`away` 给了时是 `getPosAway`）：试 10 次，取站得住的里面落脚点最好的；
    /// 一次也没有时是 None（平地上也常有：上下也是随机的，只有正好落在地面上的才算）。
    pub fn random_pos(&mut self, horizontal: i32, vertical: i32, away: Option<DVec3>) -> Option<DVec3> {
        let mut best: Option<(f32, IVec3)> = None;
        for _ in 0..10 {
            let h = horizontal as f64;
            let (x, z) = match away {
                None => ((self.random_int(2 * horizontal + 1) - horizontal) as f64, 0.0),
                Some(from) => {
                    // RandomPos.generateRandomDirectionWithinRadians，左右各 90 度
                    let d = self.m.pos - from;
                    let a = d.z.atan2(d.x) - std::f64::consts::FRAC_PI_2 + (2.0 * self.random_float() as f64 - 1.0) * std::f64::consts::FRAC_PI_2;
                    let dist = (self.random_float() as f64).sqrt() * h * std::f64::consts::SQRT_2;
                    (-dist * a.sin(), dist * a.cos())
                }
            };
            if x.abs() > h || z.abs() > h {
                continue;
            }
            let y = (self.random_int(2 * vertical + 1) - vertical) as f64;
            let z = if away.is_none() { (self.random_int(2 * horizontal + 1) - horizontal) as f64 } else { z };
            // BlockPos.containing(方向取整 + 生物的坐标)
            let p = (self.m.pos + DVec3::new(x.floor(), y, z.floor())).floor().as_ivec3();
            if !self.w.0.loaded(p.x >> 4, p.z >> 4) || !self.stable(p) {
                continue;
            }
            let v = self.walk_target_value(p);
            if best.is_none_or(|b| v > b.0) {
                best = Some((v, p));
            }
        }
        best.map(|(_, p)| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))
    }

    // ---- 繁殖（内置的 BreedGoal 用） ----

    /// `BreedGoal.getFreePartner`：8 格里在求偶、没受惊的同类。
    pub(super) fn has_partner(&self) -> bool {
        self.m.love > 0 && {
            let kind = self.m.kind;
            let courting = |c: &Self, v: &EntityView| matches!(v.entity, EntityRef::Mob(id) if c.mobs.get(id).is_some_and(|o| o.love > 0 && o.act != super::Act::Flee));
            self.nearest(TargetType::Mob(kind), 8.0, 8.0, courting).is_some_and(|v| v.pos.distance_squared(self.m.pos) < 64.0)
        }
    }

    /// 走近、对看、满 60 刻生一只（`Mobs::mate`，速度是登记的 `BreedGoal` 的）。
    pub(super) fn mate(&mut self) {
        self.mobs.mate(&self.w, self.m, 2);
    }

    /// `FollowParentGoal`：水平 8、上下 4 格里最近的成体同类。
    pub(super) fn parent(&self) -> Option<EntityView> {
        self.nearest(TargetType::Mob(self.m.kind), 8.0, 4.0, |c, v| matches!(v.entity, EntityRef::Mob(id) if c.mobs.get(id).is_some_and(|o| !o.baby())))
    }

    /// 被人引着走过的不再自己消失（引擎的规矩，原有种类也这样）。
    pub(super) fn keep(&mut self) {
        self.m.set(super::flag::KEEP, true);
    }

    /// 带条件的 `PanicGoal` 用。
    pub(super) fn check(&self, f: types::PanicWhen) -> bool {
        f(&types::MobView { mob: self.m })
    }

    pub(super) fn food(&self) -> &'static [&'static str] {
        self.m.kind.spec().food
    }

    /// 水平朝 `yaw`（弧度）方向 1 格、和眼睛一样高的点（`RandomLookAroundGoal`）。
    pub(super) fn ahead(&self, angle: f64) -> DVec3 {
        self.eye_position() + DVec3::new(angle.cos(), 0.0, angle.sin())
    }
}
