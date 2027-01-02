//! 实体的 NBT，照原版 26.3 `Entity.saveWithoutId` / `load`、`LivingEntity`、`Mob`、`AgeableMob`、`TamableAnimal`、`Sheep`、
//! `ItemEntity`、`Player` 的 `addAdditionalSaveData` / `readAdditionalSaveData`（openspec 变更 commands-entity-data design.md D3）。
//! 引擎有对应字段的键读写字段，别的键放进 `Commands::extra`，读的时候并回去。

use super::entities::ItemView;
use super::entity::{self, EType, EntityId};
use super::nbt::{Compound, Tag};
use super::attribute_nbt;
use super::{ALL_SLOTS, ARMOR_SLOT, Commands, Host, MAIN_SLOTS, OFFHAND_SLOT};
use crate::effect::MobEffectInstance;
use crate::mob::monster::EquipmentSlot;
use crate::mob::{Kind, flag, goes_away};
use crate::player::GameMode;
use crate::vitals::Effect;
use glam::DVec3;
use serde_json::Value;

fn doubles(v: DVec3) -> Tag {
    Tag::List(v.to_array().iter().map(|x| Tag::Double(*x)).collect())
}

/// `Vec3.CODEC`：正好三个数。
fn vec3(t: &Tag) -> Option<DVec3> {
    if t.collection_len()? != 3 {
        return None;
    }
    let v: Vec<f64> = (0..3).filter_map(|i| t.element(i)?.as_f64()).collect();
    (v.len() == 3).then(|| DVec3::new(v[0], v[1], v[2]))
}

/// `Vec2.CODEC`：(偏航, 俯仰)。不是有限的数原版整条命令失败，这里当成没写。
fn rotation(t: &Tag) -> Option<(f32, f32)> {
    if t.collection_len()? != 2 {
        return None;
    }
    let v = (t.element(0)?.as_f64()? as f32, t.element(1)?.as_f64()? as f32);
    (v.0.is_finite() && v.1.is_finite()).then_some(v)
}

fn byte(v: bool) -> Tag {
    Tag::Byte(v as i8)
}

/// 模组字段的值写成 NBT；读的时候照现在这个值的类型认（NBT 的 `1b` 既是真也是 1）。对象、数组一项一项地认。
/// 正好四个整数的数组是 UUID（`UUIDUtil.CODEC`），写成 `[I; …]`。
fn field_tag(v: &Value) -> Option<Tag> {
    Some(match v {
        Value::Bool(b) => byte(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i32::try_from(i).map_or(Tag::Long(i), Tag::Int),
            None => Tag::Double(n.as_f64()?),
        },
        Value::String(s) => Tag::String(s.clone()),
        Value::Object(o) => Tag::Compound(o.iter().filter_map(|(k, v)| Some((k.clone(), field_tag(v)?))).collect()),
        Value::Array(l) => match l.iter().map(|v| v.as_i64().and_then(|n| i32::try_from(n).ok())).collect::<Option<Vec<i32>>>() {
            Some(id) if id.len() == 4 => Tag::IntArray(id),
            _ => Tag::List(l.iter().filter_map(field_tag).collect()),
        },
        Value::Null => return None,
    })
}

fn field_value(like: &Value, t: &Tag) -> Option<Value> {
    match like {
        Value::Bool(_) => Tag::as_bool(t).map(Value::Bool),
        Value::Number(n) if n.is_f64() => t.as_f64().map(Value::from),
        Value::Number(_) => t.as_f64().map(|v| Value::from(v as i64)),
        Value::String(_) => t.as_str().map(Value::from),
        // 没写的项不补，由模组给默认值
        Value::Object(o) => {
            let c = t.as_compound()?;
            Some(Value::Object(c.iter().filter_map(|(k, t)| Some((k.clone(), o.get(k).map_or_else(|| plain_value(t), |v| field_value(v, t))?))).collect()))
        }
        // 每一项都照现在的头一项认
        Value::Array(l) => elements(t, |t| l.first().map_or_else(|| plain_value(t), |v| field_value(v, t))),
        Value::Null => None,
    }
}

/// 列表、数组的每一项；认不出的跳过。
fn elements(t: &Tag, f: impl Fn(&Tag) -> Option<Value>) -> Option<Value> {
    Some(Value::Array((0..t.collection_len()?).filter_map(|i| f(&t.element(i)?)).collect()))
}

/// 现在没存着、不知道该是什么类型的项（空着手的末影人没有 `carriedBlockState`）：照 NBT 自己的类型，数字就是数字。
fn plain_value(t: &Tag) -> Option<Value> {
    Some(match t {
        Tag::Compound(c) => Value::Object(c.iter().filter_map(|(k, t)| Some((k.clone(), plain_value(t)?))).collect()),
        Tag::String(s) => Value::from(s.as_str()),
        Tag::Float(_) | Tag::Double(_) => Value::from(t.as_f64()?),
        Tag::List(_) | Tag::ByteArray(_) | Tag::IntArray(_) | Tag::LongArray(_) => elements(t, plain_value)?,
        _ => Value::from(t.as_f64()? as i64),
    })
}

/// 效果的完整 id：语言键 `effect.<命名空间>.<路径>` 反过来。
fn effect_id(e: Effect) -> String {
    let key = e.key();
    let rest = key.strip_prefix("effect.").unwrap_or(&key);
    match rest.split_once('.') {
        Some((ns, path)) => format!("{ns}:{path}"),
        None => rest.to_string(),
    }
}

fn effect_of(id: &str) -> Option<Effect> {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    Effect::parse(path).filter(|e| effect_id(*e) == format!("{ns}:{path}")).or_else(|| Effect::parse(id))
}

/// `MobEffectInstance.CODEC`
fn effects_tag(list: &[MobEffectInstance]) -> Tag {
    Tag::List(
        list.iter()
            .map(|e| {
                Tag::Compound(Compound::from([
                    ("id".to_string(), Tag::String(effect_id(e.effect))),
                    ("amplifier".to_string(), Tag::Byte(e.amplifier as i8)),
                    ("duration".to_string(), Tag::Int(e.duration)),
                    ("ambient".to_string(), byte(e.ambient)),
                    ("show_particles".to_string(), byte(e.visible)),
                    ("show_icon".to_string(), byte(e.show_icon)),
                ]))
            })
            .collect(),
    )
}

fn effects_from(t: &Tag) -> Vec<MobEffectInstance> {
    let Tag::List(l) = t else { return Vec::new() };
    l.iter()
        .filter_map(|t| {
            let c = t.as_compound()?;
            let effect = effect_of(c.get("id")?.as_str()?)?;
            let n = |k: &str, d: f64| c.get(k).and_then(Tag::as_f64).unwrap_or(d);
            let show = n("show_particles", 1.0) != 0.0;
            Some(MobEffectInstance::new(effect, n("duration", 0.0) as i32, n("amplifier", 0.0) as i32 as u8).visible(show).show_icon(n("show_icon", show as i32 as f64) != 0.0).ambient(n("ambient", 0.0) != 0.0))
        })
        .collect()
}

/// 每种实体都有的键（`Entity.saveWithoutId` 开头那一段）。
fn base(cmds: &mut Commands, host: &mut dyn Host, id: EntityId, pos: DVec3, vel: DVec3, rot: (f32, f32), fall: f64, on_ground: bool) -> Compound {
    let mut c = Compound::from([
        ("Pos".to_string(), doubles(pos)),
        ("Motion".to_string(), doubles(vel)),
        ("Rotation".to_string(), Tag::List(vec![Tag::Float(rot.0), Tag::Float(rot.1)])),
        ("fall_distance".to_string(), Tag::Double(fall)),
        ("Fire".to_string(), Tag::Short(0)),
        ("Air".to_string(), Tag::Short(300)),
        ("OnGround".to_string(), byte(on_ground)),
        ("Invulnerable".to_string(), Tag::Byte(0)),
        ("PortalCooldown".to_string(), Tag::Int(0)),
        ("UUID".to_string(), Tag::IntArray(cmds.uuid(host, id).to_vec())),
    ]);
    if let Some(t) = cmds.tags(id).filter(|t| !t.is_empty()) {
        c.insert("Tags".into(), Tag::List(t.iter().map(|s| Tag::String(s.clone())).collect()));
    }
    c
}

/// 实体的整份 NBT；没有这个实体是 None。
pub(crate) fn save(cmds: &mut Commands, host: &mut dyn Host, id: EntityId) -> Option<Compound> {
    entity::on(cmds, host, id, |cmds, host| save_here(cmds, host, id))
}

/// [`save`]，是玩家的话他已经换在上面。
fn save_here(cmds: &mut Commands, host: &mut dyn Host, id: EntityId) -> Option<Compound> {
    let mut c = match id {
        EntityId::Player(n) => {
            host.body(n)?;
            let p = host.player();
            let (pos, vel, rot, fall, ground) = (p.pos, p.delta, (p.y_rot, p.x_rot), p.fall_distance, p.on_ground);
            let mut c = base(cmds, host, id, pos, vel, rot, fall, ground);
            let p = host.player();
            let v = &p.vitals;
            let mode = match p.mode {
                GameMode::Survival => 0,
                GameMode::Creative => 1,
                GameMode::Spectator => 3,
            };
            let effects: Vec<MobEffectInstance> = v.effects.iter().map(|x| MobEffectInstance::new(x.0, x.1, x.2)).collect();
            let abilities = Compound::from([
                ("flying".to_string(), byte(p.flying)),
                ("instabuild".to_string(), byte(p.mode == GameMode::Creative)),
                ("invulnerable".to_string(), byte(p.mode != GameMode::Survival)),
                ("mayfly".to_string(), byte(p.mode != GameMode::Survival)),
                ("mayBuild".to_string(), byte(p.mode != GameMode::Spectator)),
                ("walkSpeed".to_string(), Tag::Float(0.1)),
                ("flySpeed".to_string(), Tag::Float(0.05)),
            ]);
            c.extend([
                ("Health".to_string(), Tag::Float(v.health)),
                ("AbsorptionAmount".to_string(), Tag::Float(v.absorption)),
                ("HurtTime".to_string(), Tag::Short(v.hurt_time as i16)),
                ("DeathTime".to_string(), Tag::Short(0)),
                ("foodLevel".to_string(), Tag::Int(v.food)),
                ("foodSaturationLevel".to_string(), Tag::Float(v.saturation)),
                ("foodExhaustionLevel".to_string(), Tag::Float(v.exhaustion)),
                ("foodTickTimer".to_string(), Tag::Int(v.food_timer)),
                ("playerGameType".to_string(), Tag::Int(mode)),
                ("Dimension".to_string(), Tag::String(host.level().dimension.to_string())),
                ("SelectedItemSlot".to_string(), Tag::Int(host.selected() as i32)),
                ("XpLevel".to_string(), Tag::Int(p.xp.level)),
                ("XpP".to_string(), Tag::Float(p.xp.progress)),
                ("XpTotal".to_string(), Tag::Int(p.xp.total)),
                ("Score".to_string(), Tag::Int(p.xp.score)),
                ("abilities".to_string(), Tag::Compound(abilities)),
            ]);
            c.insert("Air".into(), Tag::Short(v.air as i16));
            if !effects.is_empty() {
                c.insert("active_effects".into(), effects_tag(&effects));
            }
            c.extend(attribute_nbt::write(&v.attrs, |a| p.attribute_base_value(a)).map(|t| ("attributes".to_string(), t)));
            // Inventory.save：主栏带 Slot；盔甲和副手在 equipment 里
            let inv = (0..MAIN_SLOTS).filter_map(|i| {
                let mut t = super::item_nbt::write(&host.slot(i)?);
                t.insert("Slot".into(), Tag::Byte(i as i8));
                Some(Tag::Compound(t))
            });
            c.insert("Inventory".into(), Tag::List(inv.collect()));
            let worn = [("head", ARMOR_SLOT), ("chest", ARMOR_SLOT + 1), ("legs", ARMOR_SLOT + 2), ("feet", ARMOR_SLOT + 3), ("offhand", OFFHAND_SLOT)];
            debug_assert!(OFFHAND_SLOT < ALL_SLOTS);
            let equipment: Compound = worn.into_iter().filter_map(|(k, i)| Some((k.to_string(), Tag::Compound(super::item_nbt::write(&host.slot(i)?))))).collect();
            if !equipment.is_empty() {
                c.insert("equipment".into(), Tag::Compound(equipment));
            }
            c
        }
        EntityId::Mob(n) => {
            let m = host.mobs().get(n)?.clone();
            let mut c = base(cmds, host, id, m.pos, m.vel, (m.yaw, m.pitch), m.fall as f64, m.on_ground);
            c.extend([
                ("Health".to_string(), Tag::Float(m.health)),
                ("HurtTime".to_string(), Tag::Short(m.hurt as i16)),
                ("DeathTime".to_string(), Tag::Short(m.death as i16)),
                ("AbsorptionAmount".to_string(), Tag::Float(0.0)),
                ("FallFlying".to_string(), Tag::Byte(0)),
                ("Age".to_string(), Tag::Int(m.age)),
                ("ForcedAge".to_string(), Tag::Int(0)),
                ("InLove".to_string(), Tag::Int(m.love as i32)),
                ("PersistenceRequired".to_string(), byte(m.has(flag::KEEP))),
                ("CanPickUpLoot".to_string(), Tag::Byte(0)),
                ("LeftHanded".to_string(), byte(m.has(flag::LEFT_HANDED))),
                ("Fire".to_string(), Tag::Short(m.fire)),
            ]);
            if m.has(flag::NO_AI) {
                c.insert("NoAI".into(), byte(true)); // 没设就不写（`Mob.addAdditionalSaveData`）
            }
            let gear = EquipmentSlot::ALL.into_iter().filter_map(|s| Some((s.name().to_string(), Tag::Compound(super::item_nbt::write(&m.item_by_slot(s)?)))));
            let mut gear: Compound = gear.collect();
            // 身体、鞍那两格只在这里记着
            if let Some(Tag::Compound(more)) = c.get("equipment") {
                gear.extend(more.clone());
            }
            if !gear.is_empty() {
                c.insert("equipment".into(), Tag::Compound(gear));
            }
            // 怪物不是 `AgeableMob`：没有年纪，小不小是 `IsBaby`
            if goes_away(m.kind) {
                ["Age", "ForcedAge", "InLove"].iter().for_each(|k| drop(c.remove(*k)));
                if crate::mob::types::get(m.kind).is_some_and(|t| t.builder.class.can_be_baby) {
                    c.insert("IsBaby".into(), byte(m.baby()));
                }
            }
            c.extend(m.save_fields().iter().filter_map(|(k, v)| Some((k.clone(), field_tag(v)?))));
            if !m.effects.is_empty() {
                c.insert("active_effects".into(), effects_tag(&m.effects));
            }
            c.extend(m.attrs().and_then(|t| attribute_nbt::write(t, |a| m.attribute_base_value(a))).map(|t| ("attributes".to_string(), t)));
            if m.kind.pet() {
                c.insert("Sitting".into(), byte(m.has(flag::SIT)));
                if m.has(flag::TAME) {
                    // 没记主人的归 0 号位的那个人
                    let host = || host.ids().first().and_then(|n| cmds.person(*n)).map(|p| p.uuid);
                    c.extend(m.owner.or_else(host).map(|u| ("Owner".to_string(), Tag::IntArray(u.to_vec()))));
                }
            }
            if m.kind == Kind::Sheep {
                c.insert("Sheared".into(), byte(m.has(flag::SHEARED)));
                c.insert("Color".into(), Tag::Byte(m.color as i8));
            }
            c
        }
        EntityId::Item(n) => {
            let v = host.item(n)?;
            let mut c = base(cmds, host, id, v.pos, v.vel, (0.0, 0.0), 0.0, v.on_ground);
            c.extend([
                ("Health".to_string(), Tag::Short(5)),
                ("Age".to_string(), Tag::Short(v.age.min(i16::MAX as u32) as i16)),
                ("PickupDelay".to_string(), Tag::Short(v.pickup_delay.min(i16::MAX as u32) as i16)),
                ("Item".to_string(), Tag::Compound(super::item_nbt::write(&v.stack))),
            ]);
            c
        }
        EntityId::Thing(n) => {
            let t = cmds.thing(n)?.clone();
            let mut c = base(cmds, host, id, t.pos, DVec3::ZERO, (t.yaw, t.pitch), 0.0, false);
            c.extend(t.data);
            c
        }
    };
    if let Some(extra) = cmds.extra.get(&id) {
        c.extend(extra.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    // 玩家不写（`saveAsPassenger`：存不了的种类）
    let mut riders = Vec::new();
    for p in cmds.passengers(host, id) {
        let Some(e) = entity::get(cmds, host, p).filter(|_| !p.is_player()) else { continue };
        if let Some(mut c) = save(cmds, host, p) {
            c.insert("id".into(), Tag::String(e.ty.id()));
            riders.push(Tag::Compound(c));
        }
    }
    if !riders.is_empty() {
        c.insert("Passengers".into(), Tag::List(riders));
    }
    Some(c)
}

/// 选择器的 `nbt=` 比的那一份：玩家多一个 `SelectedItem`（`EntitySelectorOptions` 的 `nbt`）。
pub(crate) fn for_test(cmds: &mut Commands, host: &mut dyn Host, id: EntityId) -> Option<Compound> {
    entity::on(cmds, host, id, |cmds, host| {
        let mut c = save_here(cmds, host, id)?;
        if id.is_player()
            && let Some(s) = host.slot(host.selected())
        {
            c.insert("SelectedItem".into(), Tag::Compound(super::item_nbt::write(&s)));
        }
        Some(c)
    })
}

/// 每种实体都认的键；`load` 里这些不进"多出来的"。
const BASE: [&str; 9] = ["Pos", "Motion", "Rotation", "fall_distance", "OnGround", "UUID", "Tags", "Passengers", "id"];

/// 把一份 NBT 载入实体（`Entity.load`）。玩家不能载入，什么也不做。认得的键写进字段，类型不对的忽略；别的键整份换掉"多出来的"。
/// `Tags` 没写就是没有标签；UUID 不改。
pub(crate) fn load(cmds: &mut Commands, host: &mut dyn Host, id: EntityId, tag: &Compound) {
    if id.is_player() {
        return;
    }
    let pos = tag.get("Pos").and_then(vec3).map(|p| p.clamp(DVec3::new(-3.0000512e7, -2.0e7, -3.0000512e7), DVec3::new(3.0000512e7, 2.0e7, 3.0000512e7)));
    let vel = tag.get("Motion").and_then(vec3).map(|v| DVec3::select(v.abs().cmpgt(DVec3::splat(10.0)), DVec3::ZERO, v));
    let rot = tag.get("Rotation").and_then(rotation);
    let ground = tag.get("OnGround").and_then(Tag::as_bool);
    let mut rest: Compound = tag.iter().filter(|(k, _)| !BASE.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    match id {
        EntityId::Player(_) => {}
        EntityId::Mob(n) => {
            let mut take = |k: &str| rest.remove(k);
            let num = |t: Option<Tag>| t.and_then(|t| t.as_f64());
            let (health, hurt, death) = (num(take("Health")), num(take("HurtTime")), num(take("DeathTime")));
            let (age, love, keep) = (num(take("Age")), num(take("InLove")), take("PersistenceRequired").as_ref().and_then(Tag::as_bool));
            let (sit, sheared, color) = (take("Sitting").as_ref().and_then(Tag::as_bool), take("Sheared").as_ref().and_then(Tag::as_bool), num(take("Color")));
            let (fire, left) = (num(take("Fire")), take("LeftHanded").as_ref().and_then(Tag::as_bool));
            let no_ai = take("NoAI").as_ref().and_then(Tag::as_bool).unwrap_or(false);
            let equipment = take("equipment");
            let worn = |s: EquipmentSlot| super::item_nbt::read(equipment.as_ref()?.as_compound()?.get(s.name())?.as_compound()?);
            let gear = EquipmentSlot::ALL.map(worn);
            let effects = take("active_effects").map(|t| effects_from(&t));
            let attributes = take("attributes");
            let owner = match take("Owner") {
                Some(Tag::IntArray(u)) => <[i32; 4]>::try_from(u).ok(),
                _ => None,
            };
            let baby = take("IsBaby").as_ref().and_then(Tag::as_bool).unwrap_or(false);
            let fall = tag.get("fall_distance").and_then(Tag::as_f64);
            host.with_mobs(&mut |mobs, _| {
                let Some(i) = mobs.find(n) else { return };
                let m = &mut mobs.list[i];
                if let Some(p) = pos {
                    (m.pos, m.old) = (p, p);
                }
                if let Some(v) = vel {
                    m.vel = v;
                }
                if let Some((yaw, pitch)) = rot {
                    (m.yaw, m.yaw_o, m.head, m.head_o) = (yaw, yaw, yaw, yaw);
                    (m.pitch, m.pitch_o) = (pitch, pitch);
                }
                if let Some(g) = ground {
                    m.on_ground = g;
                }
                if let Some(f) = fall {
                    m.fall = f as f32;
                }
                // 自己的字段先读：个头这些会换属性的基础值，再由写着的属性盖过去
                let fields = m.save_fields();
                if !fields.is_empty() {
                    let mut new: serde_json::Map<String, Value> = fields.iter().filter_map(|(k, v)| Some((k.clone(), field_value(v, &rest.remove(k)?)?))).collect();
                    // 现在没存着的也给模组看一眼；它认了的（读完会存出来）就不再当成多余的键
                    new.extend(rest.iter().filter(|(k, _)| !fields.contains_key(k.as_str())).filter_map(|(k, t)| Some((k.clone(), plain_value(t)?))));
                    m.load_fields(&new);
                    m.save_fields().keys().for_each(|k| {
                        rest.remove(k);
                    });
                }
                // 先套属性：血的上限看它
                if let Some(t) = &attributes {
                    attribute_nbt::apply(t, m);
                }
                // 没写、类型不对的回到默认值（getFloatOr、getShortOr、getIntOr）；血夹在 0 和上限之间
                m.health = health.map_or(m.max_hp(), |h| (h as f32).clamp(0.0, m.max_hp()));
                m.hurt = hurt.unwrap_or(0.0).clamp(0.0, 255.0) as u8;
                m.death = death.unwrap_or(0.0).clamp(0.0, 255.0) as u8;
                if goes_away(m.kind) {
                    m.set_baby(baby);
                } else {
                    m.age = age.unwrap_or(0.0) as i32;
                }
                m.love = love.unwrap_or(0.0).clamp(0.0, u16::MAX as f64) as u16;
                if let Some(v) = keep {
                    m.set(flag::KEEP, v);
                }
                m.fire = fire.unwrap_or(0.0).clamp(0.0, i16::MAX as f64) as i16;
                m.set(flag::LEFT_HANDED, left.unwrap_or(false));
                m.set(flag::NO_AI, no_ai);
                for (s, item) in EquipmentSlot::ALL.into_iter().zip(gear.clone()) {
                    m.set_item_slot(s, item);
                }
                if m.kind.pet() {
                    m.set(flag::SIT, sit.unwrap_or(false));
                    // TamableAnimal.readAdditionalSaveData：写了主人就是驯服的
                    m.set(flag::TAME, owner.is_some());
                    m.owner = owner;
                }
                if m.kind == Kind::Sheep {
                    m.set(flag::SHEARED, sheared.unwrap_or(false));
                    if let Some(v) = color {
                        m.color = (v as i64 & 15) as u8;
                    }
                }
                m.effects = effects.clone().unwrap_or_default();
            });
        }
        EntityId::Item(n) => {
            let Some(mut v) = host.item(n) else { return };
            let stack = rest.remove("Item").and_then(|t| super::item_nbt::read(t.as_compound()?));
            let Some(stack) = stack else {
                // 没有物品的掉落物自己消失（`ItemEntity.readAdditionalSaveData`）
                host.remove_item(n);
                cmds.forget(id);
                return;
            };
            let short = |t: Option<Tag>| t.and_then(|t| t.as_f64()).map(|v| v.clamp(0.0, i16::MAX as f64) as u32);
            v.stack = stack;
            if let Some(a) = short(rest.remove("Age")) {
                v.age = a;
            }
            if let Some(d) = short(rest.remove("PickupDelay")) {
                v.pickup_delay = d;
            }
            (v.pos, v.vel, v.on_ground) = (pos.unwrap_or(v.pos), vel.unwrap_or(v.vel), ground.unwrap_or(v.on_ground));
            host.set_item(&v);
        }
        EntityId::Thing(n) => {
            let Some(t) = cmds.thing_mut(n) else { return };
            if let Some(p) = pos {
                t.pos = p;
            }
            if let Some((yaw, pitch)) = rot {
                (t.yaw, t.pitch) = (yaw, pitch);
            }
            rest = t.load(&rest);
        }
    }
    // 引擎自己会算出来的几样不记
    for k in ["Fire", "Air", "Invulnerable", "PortalCooldown"] {
        let default = match k {
            "Air" => 300.0,
            _ => 0.0,
        };
        if rest.get(k).and_then(Tag::as_f64) == Some(default) {
            rest.remove(k);
        }
    }
    for k in ["AbsorptionAmount", "FallFlying", "ForcedAge", "CanPickUpLoot", "LeftHanded"] {
        if rest.get(k).and_then(Tag::as_f64) == Some(0.0) {
            rest.remove(k);
        }
    }
    if matches!(id, EntityId::Item(_)) && rest.get("Health").and_then(Tag::as_f64) == Some(5.0) {
        rest.remove("Health");
    }
    match tag.get("Tags") {
        Some(Tag::List(l)) => {
            cmds.tags.insert(id, l.iter().filter_map(|t| t.as_str().map(str::to_string)).take(1024).collect());
        }
        _ => {
            cmds.tags.remove(&id);
        }
    }
    if let Some(team) = rest.remove("Team").as_ref().and_then(Tag::as_str) {
        let name = cmds.scoreboard_name(host, id);
        if cmds.scoreboard.join(&name, team) {
            cmds.teams_changed = true;
        } else {
            world::log::warn(format!("实体加不进队伍 {team}：没有这个队伍"));
        }
    }
    if rest.is_empty() {
        cmds.extra.remove(&id);
    } else {
        cmds.extra.insert(id, rest);
    }
}

/// `Passengers` 里的每一项：种类和它的 NBT。种类不认识、引擎没有的跳过（`EntityType.loadEntityRecursive`）。
fn riders(nbt: &Compound) -> Vec<(EType, &Compound)> {
    let Some(Tag::List(l)) = nbt.get("Passengers") else { return Vec::new() };
    fn one(t: &Tag) -> Option<(EType, &Compound)> {
        let c = t.as_compound()?;
        let ty = EType::parse(&super::full_id(c.get("id")?.as_str()?)).ok()??;
        (ty != EType::Player).then_some((ty, c))
    }
    l.iter().filter_map(one).collect()
}

fn uuid_in(nbt: &Compound) -> Option<[i32; 4]> {
    match nbt.get("UUID") {
        Some(Tag::IntArray(v)) => <[i32; 4]>::try_from(v.as_slice()).ok(),
        _ => None,
    }
}

/// 召唤一个实体并载入 NBT，连同骑着它的（`SummonCommand.createEntity`）。Err：这种实体召唤不了；Ok(None)：召唤了，但它随即消失
/// （没给物品的掉落物）。
pub(crate) fn spawn(cmds: &mut Commands, host: &mut dyn Host, ty: EType, pos: DVec3, nbt: &Compound) -> Result<Option<EntityId>, &'static str> {
    // 已经有实体用着这个 UUID 时召唤不了，骑着的也查（`tryAddFreshEntityWithPassengers`）
    fn taken(cmds: &Commands, nbt: &Compound) -> bool {
        uuid_in(nbt).is_some_and(|u| cmds.by_uuid(u).is_some()) || riders(nbt).iter().any(|r| taken(cmds, r.1))
    }
    if taken(cmds, nbt) {
        return Err("commands.summon.failed.uuid");
    }
    spawn_tree(cmds, host, ty, pos, nbt)
}

fn spawn_tree(cmds: &mut Commands, host: &mut dyn Host, ty: EType, pos: DVec3, nbt: &Compound) -> Result<Option<EntityId>, &'static str> {
    let Some(id) = spawn_one(cmds, host, ty, pos, nbt)? else { return Ok(None) };
    // 坐不上去的乘客不进世界（`addFreshEntityWithPassengers` 只放骑着的）；`marker` 不收乘客
    if ty == EType::Thing(super::entities::ThingKind::Marker) {
        return Ok(Some(id));
    }
    for (ty, nbt) in riders(nbt) {
        if let Ok(Some(rider)) = spawn_tree(cmds, host, ty, pos, nbt) {
            cmds.mount(host, rider, id);
        }
    }
    Ok(Some(id))
}

fn spawn_one(cmds: &mut Commands, host: &mut dyn Host, ty: EType, pos: DVec3, nbt: &Compound) -> Result<Option<EntityId>, &'static str> {
    const FAILED: &str = "commands.summon.failed";
    // NBT 里写了 UUID 就用它
    let uuid = uuid_in(nbt);
    let id = match ty {
        EType::Player | EType::Arrow => return Err(FAILED),
        EType::Mob(kind) => {
            let mut id = 0;
            host.with_mobs(&mut |mobs, v| {
                let p = pos.floor().as_ivec3();
                id = mobs.spawn(kind, pos, false, v.climate(p.x, p.z).cold(p.y));
                if let Some(i) = mobs.find(id) {
                    // 原版召唤的不标 `PersistenceRequired`：怪物照样走远消失
                    mobs.list[i].set(flag::KEEP, !crate::mob::goes_away(kind));
                }
            });
            EntityId::Mob(id)
        }
        EType::Item => {
            // 先有个东西占着，载入时没给 Item 就去掉
            let stack = nbt.get("Item").and_then(|t| super::item_nbt::read(t.as_compound()?));
            let Some(stack) = stack else { return Ok(None) };
            EntityId::Item(host.add_item(ItemView { id: 0, pos, vel: DVec3::ZERO, stack, age: 0, pickup_delay: 0, on_ground: false }).ok_or(FAILED)?)
        }
        EType::Thing(kind) => EntityId::Thing(cmds.add_thing(kind, pos)),
    };
    if let Some(u) = uuid {
        cmds.uuids.insert(id, u);
        cmds.uuid_index.insert(u, id);
    }
    // 召唤的位置盖过 NBT 里的 Pos，朝向用 NBT 里的；生物没写的键留着刚生出来的样子
    let plain = nbt.is_empty();
    let mut nbt = nbt.clone();
    nbt.insert("Pos".into(), doubles(pos));
    load(cmds, host, id, &nbt);
    // 没写 NBT 的才 `finalizeSpawn`
    if let EntityId::Mob(n) = id
        && plain
    {
        host.with_mobs(&mut |mobs, _| mobs.finalize_spawn(n, crate::hooks::Why::Command, &mut None));
    }
    Ok(Some(id))
}

impl Commands {
    /// 结构模板里带的一只放进世界（`StructureTemplate.placeEntities`）：先载入模板里写的，再 `finalizeSpawn`，不会走远就消失。
    /// 引擎没有这种生物时什么也不做，返回假。
    pub fn load_structure_mob(&mut self, host: &mut dyn Host, m: &::world::generator::Mob) -> bool {
        let Some(kind) = ::world::Identifier::try_parse(&m.id).and_then(crate::mob::kind_of) else { return false };
        let mut nbt: Compound = m.nbt.iter().map(|(k, t)| (k.clone(), super::block_nbt::from_template(t))).collect();
        nbt.remove("UUID");
        if m.finalize && kind == Kind::Sheep {
            // `Sheep.finalizeSpawn` 重新挑颜色：引擎自己的羊放出来时已经挑好了
            nbt.remove("Color");
        }
        let Ok(Some(EntityId::Mob(id))) = spawn(self, host, EType::Mob(kind), DVec3::from_array(m.pos), &nbt) else { return true };
        // 模板是旧版本存的，带着一堆没有用的键（`HandItems`、`HurtByTimestamp`、猫的 `variant`……）：不像命令写的那样留着，
        // 不然 `/data get` 看到的不是真的，每只还要占一份存档。只留引擎会读的
        let me = EntityId::Mob(id);
        if let Some(rest) = self.extra.get_mut(&me) {
            rest.retain(|k, _| ["CustomName", "DeathLootTable", "Invulnerable"].contains(&k.as_str()));
            if rest.is_empty() {
                self.extra.remove(&me);
            }
        }
        host.with_mobs(&mut |mobs, _| {
            let Some(i) = mobs.find(id) else { return };
            let b = &mut mobs.list[i];
            (b.yaw, b.yaw_o, b.head, b.head_o) = (m.yaw, m.yaw, m.yaw, m.yaw);
            b.set(flag::KEEP, true);
            if m.finalize {
                mobs.finalize_spawn(id, crate::hooks::Why::Structure, &mut None);
            }
        });
        true
    }
}

/// 记分板、反馈里把 UUID 的名字换成实体的名字。
pub(crate) fn holder_name(cmds: &Commands, host: &dyn Host, name: &str) -> crate::text::Text {
    let thing = super::entities::parse_uuid(name).and_then(|u| cmds.by_uuid(u)).filter(|id| !id.is_player());
    thing.or_else(|| cmds.named(name)).map_or_else(|| name.into(), |id| entity::display_name(cmds, host, id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 模组字段里的列表写得出去、读得回来；空列表、现在没有的也照 NBT 的样子读。
    #[test]
    fn field_lists() {
        let v = json!([{ "Target": [1, -2, 3, 4], "Type": "trading", "Value": 2 }]);
        let t = field_tag(&v).unwrap();
        let Tag::List(l) = &t else { panic!("应是列表：{t:?}") };
        assert_eq!(l[0].as_compound().unwrap()["Target"], Tag::IntArray(vec![1, -2, 3, 4]));
        for like in [v.clone(), json!([])] {
            assert_eq!(field_value(&like, &t), Some(v.clone()), "照着 {like} 读");
        }
        assert_eq!(plain_value(&t), Some(v));
        assert_eq!(field_value(&json!([]), &Tag::Int(1)), None, "不是列表的不认");
    }
}
