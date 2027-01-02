// 照抄原版 26.3 net/minecraft/world/entity/ConversionTracker.java、ConversionType.java 的 SINGLE、Mob.java 的 convertTo、mobInteract
// 改动：写成 `GoalCtx` 的方法；没有的字段（骑着谁、队伍、睡着的床、自定义数据）不带

//! 一种生物变成另一种（尸壳泡水、骷髅冻着），和右键生物时实体类自己做的事
//! （openspec 变更 vanilla-extra-variants，design.md D2、D3）。

use super::monster::{EquipmentSlot, SpawnFinish};
use super::{Env, GONE, Mob, Mobs, Used, flag, types};
use crate::effect::MobEffectInstance;
use crate::hooks::{Cmd, Why};
use crate::item::Stack;
use crate::menu::MenuKey;
use super::ai::{EntityRef, GoalCtx};
use glam::{DVec3, IVec3};
use world::BlockId;

/// `ConversionTracker`：连着泡（冻）够 `total_affliction` 刻开始变，再过 `total_conversion` 刻变完；中间离开就从头来。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConversionTracker {
    pub affliction_time: i32,
    /// 正在变时还剩几刻。
    pub conversion_time: Option<i32>,
}

impl Default for ConversionTracker {
    fn default() -> Self {
        Self { affliction_time: 0, conversion_time: None }
    }
}

impl ConversionTracker {
    /// 走一刻，返回 true = 这一刻变过去。生物身上的 `CONVERTING` 由调用的一方跟着改。
    pub fn tick(&mut self, afflicted: bool, total_affliction: i32, total_conversion: i32) -> bool {
        if !afflicted {
            *self = Self { affliction_time: -1, conversion_time: None };
            return false;
        }
        match &mut self.conversion_time {
            Some(t) => {
                *t -= 1;
                *t < 0
            }
            None => {
                self.affliction_time += 1;
                if self.affliction_time >= total_affliction {
                    self.conversion_time = Some(total_conversion);
                }
                false
            }
        }
    }
}

impl GoalCtx<'_> {
    /// `isEyeInFluid(FluidTags.WATER)`
    pub fn is_eye_in_water(&self) -> bool {
        let eye = self.m.eye();
        let p = eye.floor().as_ivec3();
        crate::fluid::fluid_of(self.block(p)).is_some_and(|f| f.water()) && eye.y < p.y as f64 + crate::fluid::height(&|q| self.block(q), p) as f64
    }

    /// `isInPowderSnow`
    pub fn is_in_powder_snow(&self) -> bool {
        world::blocks::reg().block(self.block(self.m.cell())).name == "powder_snow"
    }

    /// `LivingEntity.addEffect`：紧跟在打中 `e` 的那一下（`super_do_hurt_target`）后面调。
    /// 玩家的伤害由持有玩家的一方结算，效果跟着那一下：没打伤（无敌时间、创造）就不加。
    pub fn add_effect_to(&mut self, e: EntityRef, effect: MobEffectInstance) {
        match e {
            EntityRef::Human(id) => match self.mobs.out.hits.iter().rposition(|h| h.3 == id) {
                Some(i) => self.mobs.out.hit_effects.push((i, effect)),
                None => self.mobs.out.asks.push((id, Cmd::AddEffect(effect))),
            },
            EntityRef::Mob(id) => self.mobs.give_effect(self.w.0, id, effect),
        }
    }

    /// `Mob.convertTo(type, ConversionParams.single(this, true, true), afterConversion)`：换成 `to`（全名），
    /// 位置、装备、效果、大小都带过去，自己当刻没了。返回新的编号；没有这种生物时什么都不做。
    pub fn convert_to(&mut self, to: &str, after: impl FnOnce(&mut SpawnFinish)) -> Option<u32> {
        self.convert(to, true, after)
    }

    /// 同 [`Self::convert_to`]，装备不带过去（`ConversionParams.single(this, false, false)`）：要留下的先用
    /// [`Self::drop_preserved_equipment`] 掉出来。
    pub fn convert_to_bare(&mut self, to: &str, after: impl FnOnce(&mut SpawnFinish)) -> Option<u32> {
        self.convert(to, false, after)
    }

    /// `dropPreservedEquipment`：捡来的（掉落机会大于 1）全掉在脚下。
    pub fn drop_preserved_equipment(&mut self) {
        let chances = self.m.drop_chances().0;
        for s in EquipmentSlot::ALL.into_iter().filter(|s| chances[*s as usize] > 1.0) {
            if let Some(stack) = self.m.item_by_slot(s) {
                self.m.set_item_slot(s, None);
                self.spawn_at_location(stack);
            }
        }
    }

    fn convert(&mut self, to: &str, keep_equipment: bool, after: impl FnOnce(&mut SpawnFinish)) -> Option<u32> {
        let kind = super::Kind::named(to)?;
        let id = self.mobs.spawn(kind, self.m.pos, false, false);
        let i = self.mobs.find(id)?;
        let mut new = self.mobs.take_shell(i);
        let from = &mut *self.m;
        (new.old, new.vel, new.on_ground, new.fall) = (from.old, from.vel, from.on_ground, from.fall);
        (new.yaw, new.yaw_o, new.head, new.head_o, new.pitch, new.pitch_o) = (from.yaw, from.yaw_o, from.head, from.head_o, from.pitch, from.pitch_o);
        // 着的火只带过去标记，剩几刻不带：新的下一刻就灭了
        (new.hurt, new.invul, new.last_hurt) = (from.hurt, from.invul, from.last_hurt);
        if keep_equipment {
            let (a, b) = (new.ext_mut(), from.ext_mut());
            (a.gear, a.drop_chances) = (b.gear.clone(), b.drop_chances);
        }
        new.leash = from.leash.take();
        new.effects.clone_from(&from.effects);
        if from.baby() {
            new.set_baby(true);
        }
        for f in [flag::LEFT_HANDED, flag::NO_AI] {
            new.set(f, from.has(f));
        }
        // 不会自己消失的那些种类，引擎放出来、被打过就标 `KEEP`，原版没标 `PersistenceRequired`：变成会消失的就不带
        new.set(flag::KEEP, from.has(flag::KEEP) && (super::goes_away(from.kind) || !super::goes_away(kind)));
        let difficulty = self.mobs.difficulty_at(new.pos);
        after(&mut SpawnFinish::new(self.mobs, &mut new, difficulty, Why::Conversion, &mut None));
        self.mobs.list[i] = new;
        self.mobs.out.converted.push((self.m.id, id));
        self.m.death = GONE;
        Some(id)
    }
}

/// 玩家右键一只时给实体类的（`Mob.mobInteract` 的参数）。
pub struct Interaction<'a> {
    pub(super) mobs: &'a mut Mobs,
    pub(super) i: usize,
    /// 手里拿着什么（原版物品不带命名空间）。
    pub held: Option<&'static str>,
    pub env: &'a Env,
    pub(super) get: &'a (dyn Fn(IVec3) -> BlockId + Sync),
    /// 这一次右键掷好的两个随机数。
    pub(super) rolls: (f32, f32),
    /// 引擎自己的那一半已经做过，或者实体类说了不要：返回 `Pass` 时直接轮到手里的物品。
    pub(super) settled: bool,
}

impl Interaction<'_> {
    pub fn mob(&self) -> &Mob {
        &self.mobs.list[self.i]
    }

    pub fn mob_mut(&mut self) -> &mut Mob {
        &mut self.mobs.list[self.i]
    }

    /// `super.mobInteract`：做引擎自己的那一半（喂食、驯服、骑……），返回它的结果，引擎就不再做一遍。
    /// 不调它、也不调 [`Self::skip_engine`] 的，返回 `Used::Pass` 时引擎照旧接着做。
    pub fn super_mob_interact(&mut self) -> Used {
        self.settled = true;
        self.mobs.engine_interact(self.i, self.held, self.env, self.get, self.rolls)
    }

    /// 不要引擎自己的那一半：重写了 `mobInteract`、没调 `super` 的就是这样。
    pub fn skip_engine(&mut self) {
        self.settled = true;
    }

    /// 右键的玩家的实体编号。
    pub fn player(&self) -> u32 {
        self.env.who
    }

    /// 实体类登记的第 `n` 种菜单（[`super::types::EntityClass::menu`] 的先后）。
    pub fn menu(&self, n: usize) -> Option<MenuKey> {
        types::get(self.mob().kind)?.builder.class.menus.get(n).map(|e| e.0)
    }

    /// `Player.openMenu`：给右键的玩家打开对着这只生物的菜单 `key`，要用 [`super::types::EntityClass::menu`] 登记过。
    /// 把它的返回值当成 `mobInteract` 的返回值。
    pub fn open_menu(&self, key: MenuKey) -> Used {
        Used::Open(key)
    }

    /// `random.nextFloat()`
    pub fn random_float(&mut self) -> f32 {
        self.mobs.f()
    }

    /// `random.nextInt(n)`
    pub fn random_int(&mut self, n: i32) -> i32 {
        self.mobs.n(n.max(1) as u32) as i32
    }

    /// 见 [`super::ai::GoalCtx::roll_offers`]；在打开对着它的菜单之前办好。
    pub fn roll_offers(&mut self, trade_set: &str, done: crate::trading::OffersDone) {
        let mob = self.mob().id;
        self.mobs.out.offers.push(crate::trading::OfferRequest { mob, trade_set: trade_set.into(), done });
    }

    /// `Level.playSound`
    pub fn play_sound(&mut self, name: &'static str, volume: f32, pitch: f32) {
        let at = self.mob().pos;
        self.mobs.out.cry(at, name, volume, pitch);
    }

    /// `dropFromShearingLootTable`：照 `table` 掷一次，从头顶掉出来。
    pub fn drop_from_shearing_loot_table(&mut self, table: &str) {
        let m = self.mob();
        let at = m.pos + DVec3::Y * m.height();
        let tool = self.held.and_then(|h| Stack::named(h, 1));
        for stack in crate::rules::rules().roll_table(table, tool, &mut || self.mobs.f() as f64) {
            self.mobs.out.events.push(crate::level::Event::Throw { pos: at, vel: DVec3::new(0.0, 0.2, 0.0), stack });
        }
    }
}

impl Mobs {
    /// 实体类重写的 `mobInteract`；没重写的返回 None。
    pub(super) fn class_interact(
        &mut self,
        i: usize,
        held: Option<&'static str>,
        env: &Env,
        get: &(dyn Fn(IVec3) -> BlockId + Sync),
        rolls: (f32, f32),
    ) -> Option<Used> {
        let f = types::get(self.list[i].kind)?.builder.class.mob_interact?;
        let mut it = Interaction { mobs: self, i, held, env, get, rolls, settled: false };
        let u = f(&mut it);
        (it.settled || !matches!(u, Used::Pass)).then_some(u)
    }
}
