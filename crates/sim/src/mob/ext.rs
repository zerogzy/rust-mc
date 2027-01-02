//! 生物的附加数据（openspec 变更 mod-entity-ai，design.md D5、D6、D7）：模组实体的字段、数据附件、属性修饰符、
//! Goal 的运行状态和受伤的记忆。装在 `Mob::ext` 一个指针后面，原有种类平时是 None。

use super::types;
use super::{Mob, ai};
use crate::attach::{AnyKey, AttachData, AttachKey, Attachments, SyncHolder, SyncPlayer};
use crate::attribute::{Attribute, Attrs, SavedAttrs};
use crate::enchantment_ground::Ground;
use crate::enchantment_helper::Held;
use crate::vitals::Cause;
use glam::DVec3;
use serde_json::{Map, Value};
use std::any::Any;
use std::sync::Arc;
use world::Identifier;

/// 存在生物身上的字段（类型擦掉了）。
#[doc(hidden)]
pub trait Fields: Any + Send + Sync {
    fn clone_box(&self) -> Box<dyn Fields>;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: Clone + Send + Sync + 'static> Fields for T {
    fn clone_box(&self) -> Box<dyn Fields> {
        Box::new(self.clone())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

type SaveFn = Arc<dyn Fn(&dyn Any, &mut Map<String, Value>) + Send + Sync>;
type ReadFn = Arc<dyn Fn(&mut dyn Any, &Map<String, Value>) + Send + Sync>;
type SyncFn = Arc<dyn Fn(&dyn Any, &mut Vec<u8>) + Send + Sync>;
type ReadSyncFn = Arc<dyn Fn(&mut dyn Any, &[u8]) + Send + Sync>;

/// 实体类自己声明的字段：怎么建、怎么存、怎么读（[`EntityFields::of`] 建）。
#[derive(Clone)]
pub struct EntityFields {
    new: Arc<dyn Fn() -> Box<dyn Fields> + Send + Sync>,
    save: Option<SaveFn>,
    read: Option<ReadFn>,
    sync: Option<(SyncFn, ReadSyncFn)>,
}

impl std::fmt::Debug for EntityFields {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EntityFields {{ save: {}, read: {} }}", self.save.is_some(), self.read.is_some())
    }
}

impl EntityFields {
    /// `T` 是放字段的结构体，`new` 建默认值（对应 Java 里字段的初值）。不写存、读方法的不进存档。
    pub fn of<T: Clone + Send + Sync + 'static>(new: fn() -> T) -> EntityFieldsBuilder<T> {
        EntityFieldsBuilder { fields: Self { new: Arc::new(move || Box::new(new())), save: None, read: None, sync: None }, _t: std::marker::PhantomData }
    }
}

/// [`EntityFields::of`] 返回的；直接交给 `EntityClass::fields`。
pub struct EntityFieldsBuilder<T> {
    fields: EntityFields,
    _t: std::marker::PhantomData<fn() -> T>,
}

impl<T: Clone + Send + Sync + 'static> EntityFieldsBuilder<T> {
    /// `addAdditionalSaveData`：把要存的写进 `output`。
    pub fn save(mut self, f: fn(&T, &mut Map<String, Value>)) -> Self {
        self.fields.save = Some(Arc::new(move |t, out| {
            if let Some(t) = t.downcast_ref::<T>() {
                f(t, out);
            }
        }));
        self
    }

    /// `readAdditionalSaveData`：从 `input` 读回来；缺的键由模组自己给默认值（存档里没有这只的数据时不调）。
    pub fn read(mut self, f: fn(&mut T, &Map<String, Value>)) -> Self {
        self.fields.read = Some(Arc::new(move |t, input| {
            if let Some(t) = t.downcast_mut::<T>() {
                f(t, input);
            }
        }));
        self
    }

    /// 要发给客户端的字段（原版的 `defineSynchedData`）：`write` 每刻调一次，写出来的和上次不一样才发，`read` 在客户端放回去。
    /// 画法读到的字段都要写上，没写的在客户端是默认值。
    pub fn sync(mut self, write: fn(&T, &mut Vec<u8>), read: fn(&mut T, &[u8])) -> Self {
        self.fields.sync = Some((
            Arc::new(move |t, out| {
                if let Some(t) = t.downcast_ref::<T>() {
                    write(t, out);
                }
            }),
            Arc::new(move |t, input| {
                if let Some(t) = t.downcast_mut::<T>() {
                    read(t, input);
                }
            }),
        ));
        self
    }
}

impl<T> From<EntityFieldsBuilder<T>> for EntityFields {
    fn from(b: EntityFieldsBuilder<T>) -> Self {
        b.fields
    }
}

/// 一只生物的附加数据。
#[derive(Default)]
pub struct Ext {
    pub(super) fields: Option<Box<dyn Fields>>,
    pub(super) attachments: Attachments,
    /// 改过的属性。
    pub(crate) attrs: Attrs,
    /// 手里、身上的东西，按 `EquipmentSlot::ALL`（vanilla-extra-mobs design.md D8）。
    pub(super) gear: super::monster::Gear,
    /// 死了每格掉出来的机会（`DropChances`）。
    pub(super) drop_chances: super::monster::DropChances,
    /// 原版的 `Brain`（vanilla-extra-villagers design.md D6）；第一次想的时候建，把 `packed_mind` 里的记忆放回去。
    pub(super) mind: Option<Box<super::brain_ai::Brain>>,
    /// 还没建 `mind` 时，存档里它的记忆。
    pub(super) packed_mind: Option<Value>,
    /// 躺在哪张床上（`sleeping_pos`）；睡没睡看 `flag::IN_BED`。
    pub(super) sleeping: Option<glam::IVec3>,
    /// 有人要它从床上起来，下一刻办（[`crate::mob::Mobs::kick_out_of_bed`]）。
    pub(super) kicked: bool,
    // ----下面的不进存档，进世界时清空 ----
    /// 附魔给的属性是照这身装备算的，挂上了哪些。
    pub(super) geared: super::monster::Gear,
    pub(super) geared_by: Option<Arc<crate::enchantment::Enchantments>>,
    pub(super) from_gear: Vec<(Attribute, Identifier)>,
    /// 那身装备上起作用的附魔，和它们踩方块的那些。
    pub(super) held: Vec<Held>,
    pub(super) ground: Ground,
    /// 有 `Brain` 的寻路的状态（`PathNavigation`）。
    pub(super) nav: Option<Box<super::brain_ai::nav::Nav>>,
    /// Goal 的运行状态；第一次想的时候照实体类登记的建（原版构造时 `registerGoals`）。
    pub(super) brain: Option<Box<ai::Brain>>,
    /// 进世界以后过了几刻（`Entity.tickCount`）。
    pub(crate) tick_count: u32,
    /// 多久没有玩家靠近、没挨打（`noActionTime`）。
    pub(super) no_action: u32,
    /// 最近被谁打的、那是第几刻（`lastHurtByMob`、`lastHurtByMobTimestamp`）。
    pub(super) last_hurt_by: Option<(ai::EntityRef, u32)>,
    /// 最近一次受伤的原因和第几刻（`lastDamageSource`、`lastDamageStamp`）。
    pub(super) last_damage: Option<(Cause, u32)>,
    /// 那一次是谁打的（`DamageSource.getEntity`）；环境伤害是 None。
    pub(super) last_damage_by: Option<ai::EntityRef>,
    /// 在打的玩家走了：跑着的 Goal 自己也记着他，下次想之前先都停下。
    pub(super) foe_left: bool,
    /// 手里的东西用了几刻（`getTicksUsingItem`）。
    pub(super) using: u32,
    /// 这一刻往哪挪：左右、前后（`MoveControl.strafe`）。
    pub(super) strafe: Option<[f32; 2]>,
    /// 这一刻的速度和往前的输入（`setSpeed`、`zza`），自己写移动控制的用。
    pub(super) travel: Option<[f32; 2]>,
    /// 走路躲着太阳（`GroundPathNavigation.setAvoidSun`）。
    pub(super) avoid_sun: bool,
    /// 要看的点和还看几刻（`LookControl`）。
    pub(super) look: Option<(DVec3, u8)>,
    /// 副本：服务端发来的附件（id、内容）。
    pub(super) seen: Vec<(String, Vec<u8>)>,
}

/// Goal 和 `Brain` 的运行状态不复制：副本第一次想的时候重新建，`Brain` 能存的记忆带过去。
impl Clone for Ext {
    fn clone(&self) -> Self {
        Self {
            fields: self.fields.as_ref().map(|f| (**f).clone_box()),
            attachments: self.attachments.clone(),
            attrs: self.attrs.clone(),
            gear: self.gear.clone(),
            drop_chances: self.drop_chances,
            geared: self.geared.clone(),
            geared_by: self.geared_by.clone(),
            from_gear: self.from_gear.clone(),
            held: self.held.clone(),
            ground: self.ground.clone(),
            using: self.using,
            strafe: self.strafe,
            travel: self.travel,
            avoid_sun: self.avoid_sun,
            brain: None,
            mind: None,
            packed_mind: self.packed_mind(),
            sleeping: self.sleeping,
            kicked: false,
            nav: None,
            tick_count: self.tick_count,
            no_action: self.no_action,
            last_hurt_by: self.last_hurt_by,
            last_damage: self.last_damage,
            last_damage_by: self.last_damage_by,
            foe_left: false,
            look: self.look,
            seen: self.seen.clone(),
        }
    }
}

impl Ext {
    /// `Brain` 里能存的记忆。
    fn packed_mind(&self) -> Option<Value> {
        self.mind.as_ref().map_or_else(|| self.packed_mind.clone(), |b| b.pack())
    }
}

impl std::fmt::Debug for Ext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ext").field("attachments", &self.attachments).field("attrs", &self.attrs).field("tick_count", &self.tick_count).finish_non_exhaustive()
    }
}

/// 存档里一个永久修饰符。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedModifier {
    pub attribute: String,
    pub id: String,
    pub amount: f64,
    pub operation: String,
}

/// 一只生物的附加数据在存档里的样子；空的不写。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedExt {
    pub attachments: Option<Map<String, Value>>,
    pub mod_data: Option<Map<String, Value>>,
    pub modifiers: Vec<SavedModifier>,
    /// 改过的属性基础值。
    pub bases: Vec<(String, f64)>,
    /// `Brain` 的记忆（原版的 `Brain`）：`{"memories": {…}}`。
    pub brain: Option<Value>,
    /// 躺在哪张床上（`sleeping_pos`）。
    pub sleeping_pos: Option<[i32; 3]>,
}

impl Mob {
    pub(crate) fn ext_mut(&mut self) -> &mut Ext {
        self.ext.get_or_insert_default()
    }

    /// 正在用手里的东西的话，用了几刻（`isUsingItem`、`getTicksUsingItem`）。
    pub fn using_item(&self) -> Option<u32> {
        self.has(super::flag::USING_ITEM).then(|| self.ext.as_ref().map_or(0, |e| e.using))
    }

    /// 进世界：模组类型的字段建好（渲染第一帧就读得到）、运行状态清空。
    pub(super) fn enter_world(&mut self) {
        if self.ext.is_none() && self.kind.is_builtin() {
            return;
        }
        self.init_fields();
        self.set(super::flag::AGGRESSIVE | super::flag::USING_ITEM, false);
        let e = self.ext_mut();
        (e.brain, e.tick_count, e.no_action, e.last_hurt_by, e.last_damage, e.look) = (None, 0, 0, None, None, None);
        (e.last_damage_by, e.nav) = (None, None);
        if let Some(b) = e.mind.take() {
            e.packed_mind = b.pack();
        }
    }

    /// 还没进世界的一只，这个种类自己的数据已经是初值（`EntityType.create`）；给 [`crate::hooks::Cmd::AddMob`] 用。
    pub fn create(kind: super::Kind) -> Self {
        let mut m = Self { kind, ..Self::default() };
        m.init_fields();
        m
    }

    pub(super) fn init_fields(&mut self) {
        let Some(class) = types::get(self.kind).map(|t| &t.builder.class) else { return };
        let e = self.ext_mut();
        if e.fields.is_none() {
            e.fields = class.fields.as_ref().map(|f| (f.new)());
        }
    }

    /// 记下这次受伤，给 Goal 看（`LivingEntity.hurtServer`）。`by` 是谁打的，0 是环境。原有种类不记。
    pub(super) fn remember_hurt(&mut self, cause: Cause, by: u32) {
        if self.kind.is_builtin() {
            return;
        }
        let e = self.ext_mut();
        e.no_action = 0;
        e.last_damage = Some((cause, e.tick_count));
        e.last_damage_by = ai::EntityRef::from_id(by);
        if let Some(by) = e.last_damage_by {
            e.last_hurt_by = Some((by, e.tick_count));
        }
    }

    /// 实体类声明的字段；没有声明、类型对不上时是 None。
    pub fn data<T: 'static>(&self) -> Option<&T> {
        self.ext.as_ref()?.fields.as_ref().and_then(|f| (**f).as_any().downcast_ref())
    }

    pub fn data_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.ext.as_mut()?.fields.as_mut().and_then(|f| (**f).as_any_mut().downcast_mut())
    }

    fn synced(&self) -> Option<&'static (SyncFn, ReadSyncFn)> {
        types::get(self.kind)?.builder.class.fields.as_ref()?.sync.as_ref()
    }

    /// [`Self::mod_data`] 会不会写出东西来；说会的不一定有。
    pub fn has_mod_data(&self) -> bool {
        self.ext.is_some()
    }

    /// 模组要发给客户端的，写在 `out` 后面：先是实体类声明的字段，再是一个个要同步的附件（id、内容），各带长度。
    /// 一样也没有时什么都不写。`to` = 发给谁，处理器说不发给他的不写。
    pub fn mod_data(&self, to: &SyncPlayer, out: &mut Vec<u8>) {
        let Some(e) = &self.ext else { return };
        let from = out.len();
        out.extend([0; 2]);
        if let (Some((write, _)), Some(f)) = (self.synced(), &e.fields) {
            write((**f).as_any(), out);
        }
        let n = (out.len() - from - 2).min(u16::MAX as usize);
        out.truncate(from + 2 + n);
        out[from..from + 2].copy_from_slice(&(n as u16).to_le_bytes());
        e.attachments.sync_all(&SyncHolder::Mob(self), to, |id, v| {
            let id = id.to_string();
            // 太长的不发：都是几个数，长到这样是模组写错了
            if let (Ok(a), Ok(b)) = (u16::try_from(id.len()), u16::try_from(v.len())) {
                out.extend(a.to_le_bytes());
                out.extend(id.bytes());
                out.extend(b.to_le_bytes());
                out.extend(v);
            }
        });
        if out.len() == from + 2 {
            out.truncate(from);
        }
    }

    /// [`Mob::mod_data`] 的反面，客户端用。附件先原样留着，[`Mob::get_data`] 时才知道是什么类型。
    pub fn read_mod_data(&mut self, mut data: &[u8]) {
        let mut part = || {
            let (n, rest) = data.split_first_chunk::<2>()?;
            let (part, rest) = rest.split_at_checked(u16::from_le_bytes(*n) as usize)?;
            data = rest;
            Some(part)
        };
        if let Some(fields) = part()
            && let (Some((_, read)), Some(f)) = (self.synced(), self.ext.as_mut().and_then(|e| e.fields.as_mut()))
        {
            read((**f).as_any_mut(), fields);
        }
        let mut seen = Vec::new();
        while let (Some(id), Some(v)) = (part(), part()) {
            seen.push((String::from_utf8_lossy(id).into_owned(), v.to_vec()));
        }
        if !seen.is_empty() || self.ext.is_some() {
            self.ext_mut().seen = seen;
        }
    }

    /// 挂着的附件；一个也没有时可能是 None。
    pub fn attachments(&self) -> Option<&Attachments> {
        self.ext.as_ref().map(|e| &e.attachments)
    }

    /// 读附件，没有时是默认值（只读，不存下默认值）。
    pub fn get_data<T: AttachData>(&self, key: AttachKey<T>) -> T {
        let own = self.attachments().and_then(|a| a.get(key)).cloned();
        own.or_else(|| self.seen_data(key)).unwrap_or_else(|| key.default_value())
    }

    /// 副本上服务端发来的那份。
    fn seen_data<T: AttachData>(&self, key: AttachKey<T>) -> Option<T> {
        let seen = &self.ext.as_ref()?.seen;
        if seen.is_empty() {
            return None;
        }
        let id = key.id().to_string();
        key.read_sync(&seen.iter().find(|s| s.0 == id)?.1)
    }

    /// 改附件，没有时先存下默认值（`getData` 返回的那份在 Java 里就能改）；副本上从服务端发来的那份改起，和 [`Self::get_data`] 读到的一样。
    pub fn data_of<T: AttachData>(&mut self, key: AttachKey<T>) -> &mut T {
        if !self.has_data(key)
            && let Some(v) = self.seen_data(key)
        {
            self.set_data(key, v);
        }
        self.ext_mut().attachments.get_data(key)
    }

    pub fn has_data<T>(&self, key: AttachKey<T>) -> bool {
        self.attachments().is_some_and(|a| a.has_data(key))
    }

    /// 设附件（`setData`），返回原来的值。
    pub fn set_data<T: AttachData>(&mut self, key: AttachKey<T>, value: T) -> Option<T> {
        self.ext_mut().attachments.set_data(key, value)
    }

    pub(crate) fn set_any_data(&mut self, key: AnyKey, value: &(dyn Any + Send + Sync)) {
        self.ext_mut().attachments.set_any(key, value);
    }

    /// 模组写的字段（`addAdditionalSaveData`）。
    pub(crate) fn save_fields(&self) -> Map<String, Value> {
        let save = types::get(self.kind).and_then(|t| t.builder.class.fields.as_ref()).and_then(|f| f.save.as_ref());
        let mut data = Map::new();
        if let (Some(f), Some(fields)) = (save, self.ext.as_ref().and_then(|e| e.fields.as_ref())) {
            f((**fields).as_any(), &mut data);
        }
        data
    }

    /// [`Self::save_fields`] 的反面（`readAdditionalSaveData`），没写的键由模组给默认值。
    pub(crate) fn load_fields(&mut self, data: &Map<String, Value>) {
        self.init_fields();
        let read = types::get(self.kind).and_then(|t| t.builder.class.fields.as_ref()).and_then(|f| f.read.as_ref());
        if let (Some(f), Some(fields)) = (read, self.ext.as_mut().and_then(|e| e.fields.as_mut())) {
            f((**fields).as_any_mut(), data);
        }
        if let Some(f) = types::get(self.kind).and_then(|t| t.builder.class.loaded) {
            f(self);
        }
    }

    /// 存档：附件、字段、改过的属性。
    pub fn save_ext(&self) -> SavedExt {
        let Some(e) = &self.ext else { return SavedExt::default() };
        let data = self.save_fields();
        let SavedAttrs { bases, modifiers } = e.attrs.save();
        SavedExt {
            attachments: e.attachments.save(),
            mod_data: (!data.is_empty()).then_some(data),
            modifiers,
            bases,
            brain: e.packed_mind(),
            sleeping_pos: e.sleeping.map(Into::into),
        }
    }

    /// 读档：认不得的附件、属性、算法写警告后跳过。
    pub fn load_ext(&mut self, s: &SavedExt, hooks: &crate::hooks::Hooks) {
        self.init_fields();
        if let Some(a) = &s.attachments {
            let a = Attachments::load(a, hooks);
            if !a.is_empty() {
                self.ext_mut().attachments = a;
            }
        }
        if let Some(data) = &s.mod_data {
            self.load_fields(data);
        }
        // 躺着的标志在 `flags` 里
        if let Some(p) = s.sleeping_pos {
            self.ext_mut().sleeping = Some(p.into());
        }
        if s.brain.is_some() {
            self.ext_mut().packed_mind = s.brain.clone();
        }
        // 不走 add_modifier：血量是存档里的，不在这里压
        let attrs = Attrs::load(&SavedAttrs { bases: s.bases.clone(), modifiers: s.modifiers.clone() });
        if !attrs.is_empty() {
            self.ext_mut().attrs = attrs;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob::attributes::{AttributeModifier, ModifierOperation};
    use crate::mob::types::Attribute;
    use world::Identifier;

    /// NaN、无穷在 JSON 里是 null，存进去整份存档就读不回来了。
    #[test]
    fn non_finite_modifiers_are_not_saved() {
        let mut cow = Mob::default();
        for (id, amount) in [("t:nan", f64::NAN), ("t:inf", f64::INFINITY), ("t:ok", 2.0)] {
            cow.add_modifier(Attribute::Armor, AttributeModifier { id: Identifier::parse(id).unwrap(), amount, operation: ModifierOperation::AddValue }, true);
        }
        let ids: Vec<String> = cow.save_ext().modifiers.into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["t:ok"]);
    }
}
