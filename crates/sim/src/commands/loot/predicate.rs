//! 位置、方块、流体、实体、伤害的谓词，照原版 26.3 `advancements/predicates/*`、`advancements/predicates/entity/*`。
//! 引擎答不出来的（结构、统计、看着谁、按着什么键）不成立（design.md D6、D8）。
//! 参考 Horizon 833aa39ae 的 `crates/horizon-client/src/game/administration/commands/execute.rs`。
//! 改动：在实体所在世界读取实体状态，位置谓词仍按原版在战利品上下文的世界检查。

use super::Env;
use super::cond::fits;
use super::read::{P, R, boolean, ids, list, map, opt, string, unknown};
use crate::commands::advancement::Want;
use crate::commands::args::{Bounds, Members};
use crate::commands::entity::{self, EType, Entity, EntityId};
use crate::commands::exec::Ctx;
use crate::commands::ids::{Registry, vanilla};
use crate::commands::item_test::{ItemPredicate, bounds};
use crate::commands::nbt::{Compound, Tag};
use crate::commands::{block_nbt, entity_nbt, slots};
use crate::mob::{Kind as MobKind, flag};
use crate::player::{GameMode, Pose};
use glam::{DVec3, IVec3};
use std::sync::Arc;
use world::BlockId;
use world::blocks::{NO_FLUID, WATER, fluid, reg};

/// 在哪个位置。
pub(in crate::commands) type At = Arc<dyn Fn(&mut Env, DVec3) -> bool + Send + Sync>;
/// 哪个实体，从哪里看（`distance` 要）。
pub(in crate::commands) type Test = Arc<dyn Fn(&mut Env, EntityId, Option<DVec3>) -> bool + Send + Sync>;

/// 只看实体本身的条件。
fn entity_check(f: impl Fn(&mut Ctx, Entity) -> bool + Send + Sync + 'static) -> Test {
    Arc::new(move |e, who, _| e.read_entity(who, &f).unwrap_or(false))
}

/// `MinMaxBounds.Doubles.CODEC`
fn doubles(t: &Tag) -> R<Bounds<f64>> {
    let num = |t: &Tag| t.as_f64().ok_or_else(|| format!("Not a number: {t}"));
    Ok(match t {
        Tag::Compound(c) => Bounds { min: opt(c, "min", num)?, max: opt(c, "max", num)? },
        t => {
            let v = num(t)?;
            Bounds { min: Some(v), max: Some(v) }
        }
    })
}

pub(in crate::commands) fn opt_doubles(c: &Compound, k: &str) -> R<Bounds<f64>> {
    Ok(opt(c, k, doubles)?.unwrap_or(Bounds { min: None, max: None }))
}

fn opt_ints(c: &Compound, k: &str) -> R<Bounds<i32>> {
    Ok(opt(c, k, bounds)?.unwrap_or(Bounds { min: None, max: None }))
}

/// `NbtPredicate`：NBT，或者写成文字的 NBT。
fn nbt(t: &Tag) -> R<Tag> {
    match t {
        Tag::Compound(_) => Ok(t.clone()),
        Tag::String(s) => crate::commands::snbt::parse(s).ok().filter(|t| t.as_compound().is_some()).ok_or_else(|| format!("Not a map: {t}")),
        _ => Err(format!("Not a map: {t}")),
    }
}

// ---------------- 方块、流体 ----------------

/// `StatePropertiesPredicate.ValueMatcher`
enum Value {
    Is(String),
    Range(Option<String>, Option<String>),
}

struct States(Vec<(String, Value)>);

impl States {
    fn read(t: &Tag) -> R<Self> {
        // 数字、真假的属性也可以直接写值
        let word = |t: &Tag| match t {
            Tag::String(s) => s.clone(),
            Tag::Byte(b) => if *b != 0 { "true" } else { "false" }.to_string(),
            t => t.to_string(),
        };
        let one = |(k, t): (&String, &Tag)| {
            let v = match t {
                Tag::Compound(c) => Value::Range(c.get("min").map(word), c.get("max").map(word)),
                t => Value::Is(word(t)),
            };
            (k.clone(), v)
        };
        Ok(Self(map(t)?.iter().map(one).collect()))
    }

    /// `get` 是属性现在的值，`order` 是值在这个属性里排第几。
    fn has(&self, get: impl Fn(&str) -> Option<String>, order: impl Fn(&str, &str) -> Option<i64>) -> bool {
        self.0.iter().all(|(k, want)| {
            let Some(now) = get(k) else { return false };
            match want {
                Value::Is(v) => *v == now,
                Value::Range(min, max) => {
                    let Some(at) = order(k, &now) else { return false };
                    min.as_ref().is_none_or(|v| order(k, v).is_some_and(|v| at >= v)) && max.as_ref().is_none_or(|v| order(k, v).is_some_and(|v| at <= v))
                }
            }
        })
    }
}

enum Block {
    /// 默认状态；引擎没有的是 None。
    Id(Option<BlockId>),
    Tag(Members),
}

/// `BlockPredicate`
pub(in crate::commands) struct BlockTest {
    blocks: Option<Vec<Block>>,
    states: Option<States>,
    nbt: Option<Tag>,
    /// 写了 `components`、`predicates`：引擎的方块实体不带组件，不成立。
    components: bool,
}

impl BlockTest {
    /// `matchesState`
    pub fn state(&self, b: BlockId) -> bool {
        let r = reg();
        let of = |x: &Block| match x {
            Block::Id(i) => i.is_some_and(|i| r.same_block(i, b)),
            Block::Tag(t) => t.has_block(b),
        };
        let order = |k: &str, v: &str| {
            let p = r.block(b).props.iter().find(|p| p.name == k)?;
            v.parse().ok().or_else(|| p.values.iter().position(|x| *x == v).map(|i| i as i64))
        };
        self.blocks.as_ref().is_none_or(|l| l.iter().any(of)) && self.states.as_ref().is_none_or(|s| s.has(|k| r.get(b, k).map(str::to_string), order))
    }

    /// `willMatchBlockEntity`
    pub fn needs_entity(&self) -> bool {
        self.nbt.is_some() || self.components
    }

    /// `matchesBlockEntity`
    pub fn entity(&self, c: &mut Ctx, p: IVec3) -> bool {
        let mut got = None;
        c.host.edit(&mut |e| got = block_nbt::save(e, p));
        got.is_some_and(|t| !self.components && self.nbt.as_ref().is_none_or(|n| n.matches(Some(&Tag::Compound(t)))))
    }
}

/// 一格里的流体的 id（`FluidState`）；没有流体是 `minecraft:empty`。
fn fluid_id(b: BlockId) -> String {
    let s = reg().state(b);
    let flow = s.fluid & fluid::SOURCE == 0;
    let name = match s.liquid {
        NO_FLUID => "empty",
        WATER if flow => "flowing_water",
        WATER => "water",
        world::blocks::LAVA if flow => "flowing_lava",
        world::blocks::LAVA => "lava",
        _ => return reg().block_ident(b).as_str().to_string(),
    };
    format!("minecraft:{name}")
}

fn cell(p: DVec3) -> IVec3 {
    p.floor().as_ivec3()
}

impl P<'_> {
    /// `MinMaxBounds.Doubles` 的一个字段；没写是什么都行。
    pub(in crate::commands) fn doubles(&self, c: &Compound, k: &str) -> R<Bounds<f64>> {
        opt_doubles(c, k)
    }

    /// `DistancePredicate`：给它两个位置的差。
    pub(in crate::commands) fn distance_test(&self, t: &Tag) -> R<impl Fn(DVec3) -> bool + Send + Sync + use<>> {
        let c = map(t)?;
        let axis = [opt_doubles(c, "x")?, opt_doubles(c, "y")?, opt_doubles(c, "z")?];
        let (flat, all) = (opt_doubles(c, "horizontal")?, opt_doubles(c, "absolute")?);
        Ok(move |d: DVec3| {
            // 原版先换成 float
            let d = d.as_vec3();
            let near = axis.iter().zip(d.to_array()).all(|(b, v)| b.has(v.abs() as f64));
            near && flat.has_square((d.x * d.x + d.z * d.z) as f64) && all.has_square((d.x * d.x + d.y * d.y + d.z * d.z) as f64)
        })
    }

    pub(in crate::commands) fn block_test(&self, t: &Tag) -> R<BlockTest> {
        let c = map(t)?;
        let one = |id: String| match id.strip_prefix('#') {
            Some(tag) => self.book.block(tag).map(Block::Tag).ok_or_else(|| format!("Missing tag: '{tag}' in 'minecraft:block'")),
            None => {
                let at = reg().find(&id).map(|b| b.base);
                if at.is_none() && !vanilla(Registry::Block, &id) { Err(format!("Failed to get element {id}")) } else { Ok(Block::Id(at)) }
            }
        };
        Ok(BlockTest {
            blocks: opt(c, "blocks", |t| ids(t)?.into_iter().map(one).collect())?,
            states: opt(c, "state", States::read)?,
            nbt: opt(c, "nbt", nbt)?,
            components: ["components", "predicates"].iter().any(|k| c.get(*k).and_then(Tag::as_compound).is_some_and(|c| !c.is_empty())),
        })
    }

    /// `FluidPredicate`
    fn fluid_test(&self, t: &Tag) -> R<impl Fn(BlockId) -> bool + Send + Sync + use<>> {
        let c = map(t)?;
        let mut want: Option<Vec<String>> = None;
        for id in opt(c, "fluids", ids)?.into_iter().flatten() {
            let list = want.get_or_insert_default();
            match id.strip_prefix('#') {
                None => list.push(id),
                Some(tag) => match (self.book.loot.tag("fluid", tag), tag) {
                    (Some(l), _) => list.extend(l.iter().cloned()),
                    // 没有官方 jar 时也认的两个
                    (None, "minecraft:water") => list.extend(["minecraft:water", "minecraft:flowing_water"].map(str::to_string)),
                    (None, "minecraft:lava") => list.extend(["minecraft:lava", "minecraft:flowing_lava"].map(str::to_string)),
                    _ => return Err(format!("Missing tag: '{tag}' in 'minecraft:fluid'")),
                },
            }
        }
        let states = opt(c, "state", States::read)?;
        Ok(move |b: BlockId| {
            let s = reg().state(b);
            let get = |k: &str| match k {
                "level" if s.fluid != 0 && s.fluid & fluid::SOURCE == 0 => Some(s.fluid_amount().to_string()),
                "falling" if s.fluid != 0 => Some((s.fluid & fluid::FALLING != 0).to_string()),
                _ => None,
            };
            let order = |_: &str, v: &str| v.parse().ok().or(Some((v == "true") as i64));
            want.as_ref().is_none_or(|l| l.contains(&fluid_id(b))) && states.as_ref().is_none_or(|s| s.has(get, order))
        })
    }

    /// `LocationPredicate`
    pub(in crate::commands) fn place_test(&self, t: &Tag) -> R<At> {
        let c = map(t)?;
        let position = opt(c, "position", |t| {
            let c = map(t)?;
            Ok([opt_doubles(c, "x")?, opt_doubles(c, "y")?, opt_doubles(c, "z")?])
        })?;
        let biomes = opt(c, "biomes", ids)?;
        let structures = c.contains_key("structures");
        let dimension = opt(c, "dimension", super::read::id)?;
        let smokey = opt(c, "smokey", boolean)?;
        let light = opt(c, "light", |t| opt_ints(map(t)?, "light"))?;
        let block = opt(c, "block", |t| self.block_test(t))?;
        let fluid = opt(c, "fluid", |t| self.fluid_test(t))?;
        let sky = opt(c, "can_see_sky", boolean)?;
        Ok(Arc::new(move |e, at| {
            if let Some([x, y, z]) = &position
                && !(x.has(at.x) && y.has(at.y) && z.has(at.z))
            {
                return false;
            }
            if dimension.as_ref().is_some_and(|d| d != e.c.host.level().dimension.as_str()) || structures {
                return false;
            }
            let p = cell(at);
            let c = &mut *e.c;
            let loaded = c.host.view().loaded(p.x >> 4, p.z >> 4);
            let near = |c: &Ctx, d: i32| c.host.view().block(p - IVec3::Y * d);
            if let Some(l) = &biomes
                && !(loaded && l.iter().any(|b| crate::commands::cmd::execute::is_biome(c, p, b)))
            {
                return false;
            }
            if smokey.is_some_and(|want| !loaded || want != smoky(|d| near(c, d))) {
                return false;
            }
            if let Some(b) = &light {
                let [sky, block] = c.host.view().light(p);
                if !loaded || !b.has(sky.saturating_sub(c.host.level().sky_darken()).max(block) as i32) {
                    return false;
                }
            }
            if let Some(t) = &block
                && !(loaded && t.state(near(c, 0)) && (!t.needs_entity() || t.entity(c, p)))
            {
                return false;
            }
            if fluid.as_ref().is_some_and(|f| !loaded || !f(near(c, 0))) {
                return false;
            }
            sky.is_none_or(|want| want == (c.host.view().light(p)[0] == 15))
        }))
    }

    /// `DamageSourcePredicate`
    pub(in crate::commands) fn damage_test(&self, t: &Tag) -> R<At> {
        let c = map(t)?;
        let tags = opt(c, "tags", |t| {
            list(t)?
                .iter()
                .map(|t| {
                    let c = map(t)?;
                    let ids = self.set("damage_type", super::read::need(c, "id")?)?;
                    Ok((ids, boolean(super::read::need(c, "expected")?)?))
                })
                .collect::<R<Vec<_>>>()
        })?
        .unwrap_or_default();
        let direct = opt(c, "direct_entity", |t| self.entity_test(t))?;
        let source = opt(c, "source_entity", |t| self.entity_test(t))?;
        let is_direct = opt(c, "is_direct", boolean)?;
        Ok(Arc::new(move |e, at| {
            let Some(kind) = e.p.damage.clone() else { return false };
            let (near, far) = (e.p.direct_attacker, e.p.attacker);
            let ok = |e: &mut Env, t: &Option<Test>, who: Option<EntityId>| t.as_ref().is_none_or(|t| who.is_some_and(|w| t(e, w, Some(at))));
            tags.iter().all(|(l, want)| l.contains(&kind) == *want) && ok(e, &direct, near) && ok(e, &source, far) && is_direct.is_none_or(|v| v == (near == far))
        }))
    }

    // ---------------- 实体 ----------------

    /// `EntityPredicate`：每一项都要对得上。
    pub(in crate::commands) fn entity_test(&self, t: &Tag) -> R<Test> {
        let mut parts: Vec<(i32, Test)> = Vec::new();
        for (k, t) in map(t)? {
            let id = crate::commands::full_id(k);
            let name = id.strip_prefix("minecraft:").unwrap_or(&id);
            // 旧写法里种类叫 `type`，`type_specific` 里面再写是哪种
            let part = match name {
                "type" if self.old => self.entity_part("entity_type", t)?,
                "type_specific" if self.old => {
                    let c = map(t)?;
                    self.entity_part(&format!("type_specific/{}", self.kind(c, "type")?), t)?
                }
                n => self.entity_part(n, t)?,
            };
            // 便宜的先比（`PREDICATE_TYPE_ORDER`）
            let rank = match name {
                "entity_type" => -1,
                "vehicle" | "passenger" | "targeted_entity" | "type_specific/lightning" | "type_specific/player" => 1,
                "nbt" => 2,
                _ => 0,
            };
            parts.push((rank, part));
        }
        parts.sort_by_key(|p| p.0);
        if parts.is_empty() {
            return Ok(entity_check(|_, _| true));
        }
        Ok(Arc::new(move |e, who, from| parts.iter().all(|(_, f)| f(e, who, from))))
    }

    pub(in crate::commands) fn entity_part(&self, name: &str, t: &Tag) -> R<Test> {
        /// 有这个关系的实体里有一个对得上。
        fn related(relation: &'static str, test: Test) -> Test {
            Arc::new(move |e, who, from| crate::commands::cmd::on::related(e.c, who, relation).into_iter().any(|x| test(e, x, from)))
        }
        Ok(match name {
            "entity_type" => {
                let mut set = Vec::new();
                for id in ids(t)? {
                    match id.strip_prefix('#') {
                        Some(tag) => set.extend(self.book.kinds(tag).ok_or_else(|| format!("Missing tag: '{tag}' in 'minecraft:entity_type'"))?.0),
                        None => set.extend(EType::parse(&id).map_err(|()| format!("Failed to get element {id}"))?),
                    }
                }
                entity_check(move |_, x| set.contains(&x.ty))
            }
            "location" => {
                let f = self.place_test(t)?;
                Arc::new(move |e, who, _| e.read_entity(who, |_, x| x.pos).is_some_and(|pos| f(e, pos)))
            }
            // 脚下那一格的中心
            "stepping_on" | "movement_affected_by" => {
                let (f, step) = (self.place_test(t)?, name == "stepping_on");
                Arc::new(move |e, who, _| {
                    let down = if step { 1e-5 } else { 0.500001 };
                    let pos = e.read_entity(who, |c, x| {
                        (!step || on_ground(c, who)).then(|| cell(x.pos - DVec3::Y * down).as_dvec3() + DVec3::splat(0.5))
                    }).flatten();
                    pos.is_some_and(|pos| f(e, pos))
                })
            }
            "distance" => {
                let near = self.distance_test(t)?;
                Arc::new(move |e, who, from| {
                    from.is_some_and(|from| e.read_entity(who, |_, x| near(from - x.pos)).unwrap_or(false))
                })
            }
            "movement" => {
                let c = map(t)?;
                let axis = [opt_doubles(c, "x")?, opt_doubles(c, "y")?, opt_doubles(c, "z")?];
                let (speed, flat, up, fall) = (opt_doubles(c, "speed")?, opt_doubles(c, "horizontal_speed")?, opt_doubles(c, "vertical_speed")?, opt_doubles(c, "fall_distance")?);
                entity_check(move |c, x| {
                    let (v, dropped) = motion(c, x.id);
                    let v = v * 20.0;
                    axis.iter().zip(v.to_array()).all(|(b, v)| b.has(v)) && speed.has_square(v.length_squared()) && flat.has_square(v.x * v.x + v.z * v.z) && up.has(v.y.abs()) && fall.has(dropped)
                })
            }
            "effects" => {
                let one = |(k, t): (&String, &Tag)| {
                    let c = map(t)?;
                    let id = crate::commands::full_id(k);
                    if !vanilla(Registry::Effect, &id) && crate::vitals::Effect::parse(&id).is_none() {
                        return unknown("mob_effect", &id);
                    }
                    Ok((id, opt_ints(c, "amplifier")?, opt_ints(c, "duration")?, opt(c, "ambient", boolean)?, opt(c, "visible", boolean)?))
                };
                let want = map(t)?.iter().map(one).collect::<R<Vec<_>>>()?;
                entity_check(move |c, x| {
                    let now = entity_nbt::save(c.cmds, c.host, x.id).unwrap_or_default();
                    let living = matches!(x.id, EntityId::Player(_) | EntityId::Mob(_));
                    let have: &[Tag] = match now.get("active_effects") {
                        Some(Tag::List(l)) => l,
                        _ => &[],
                    };
                    living
                        && want.iter().all(|(id, amplifier, duration, ambient, visible)| {
                            let Some(x) = have.iter().filter_map(Tag::as_compound).find(|c| c.get("id").and_then(Tag::as_str) == Some(id)) else { return false };
                            let n = |k: &str| x.get(k).map_or(0, |t| t.as_i64() as i32);
                            amplifier.has(n("amplifier")) && duration.has(n("duration")) && ambient.is_none_or(|v| v == (n("ambient") != 0)) && visible.is_none_or(|v| v == (n("show_particles") != 0))
                        })
                })
            }
            "nbt" => {
                let want = nbt(t)?;
                entity_check(move |c, x| entity_nbt::for_test(c.cmds, c.host, x.id).is_some_and(|t| want.matches(Some(&Tag::Compound(t)))))
            }
            "flags" => self.flags(map(t)?)?,
            "equipment" => {
                let at = [("head", 103), ("chest", 102), ("legs", 101), ("feet", 100), ("body", 105), ("mainhand", 98), ("offhand", 99)];
                let c = map(t)?;
                let mut want = Vec::new();
                for (k, i) in at {
                    want.extend(opt(c, k, |t| ItemPredicate::read(t, self.book))?.map(|p| (i, p)));
                }
                entity_check(move |c, x| {
                    matches!(x.id, EntityId::Player(_) | EntityId::Mob(_)) && want.iter().all(|(i, p)| fits(p, &slots::entity_item(c, x.id, *i).flatten()))
                })
            }
            "slots" => {
                let one = |(k, t): (&String, &Tag)| Ok((slots::named(k).ok_or_else(|| format!("Unknown element name:{k}"))?, ItemPredicate::read(t, self.book)?));
                let want = map(t)?.iter().map(one).collect::<R<Vec<_>>>()?;
                entity_check(move |c, x| want.iter().all(|(l, p)| l.iter().any(|i| slots::entity_item(c, x.id, *i).is_some_and(|s| fits(p, &s)))))
            }
            "periodic_tick" => {
                let n = super::read::int(t)?;
                if n < 1 {
                    return Err(format!("Value must be positive: {n}"));
                }
                // 引擎的实体不记活了多少刻，用世界的时间
                entity_check(move |c, x| match x.id {
                    EntityId::Player(p) => c.host.body(p).is_some_and(|p| p.tick_count as i64 % n as i64 == 0),
                    _ => c.host.level().time as i64 % n as i64 == 0,
                })
            }
            "vehicle" => related("vehicle", self.entity_test(t)?),
            "passenger" => related("passengers", self.entity_test(t)?),
            "targeted_entity" => {
                let f = related("target", self.entity_test(t)?);
                // `Mob.getTarget`：只有生物有
                Arc::new(move |e, who, from| matches!(who, EntityId::Mob(_)) && f(e, who, from))
            }
            "team" => {
                let team = string(t)?;
                entity_check(move |c, x| c.cmds.team_of(x.id).is_some_and(|(n, _)| *n == team))
            }
            "entity_tags" => {
                let c = map(t)?;
                let l = |k: &str| opt(c, k, |t| super::read::all(t, string));
                let (any, all, none) = (l("any_of")?, l("all_of")?, l("none_of")?);
                entity_check(move |c, x| {
                    let tags = c.cmds.tags(x.id);
                    let has = |s: &String| tags.is_some_and(|t| t.contains(s));
                    any.as_ref().is_none_or(|l| l.iter().any(has)) && !none.as_ref().is_some_and(|l| l.iter().any(has)) && all.as_ref().is_none_or(|l| l.iter().all(has))
                })
            }
            // 实体只带写成一个 id 的组件（`villager/variant`），由实体类自己说（`EntityClass::component`）；别的都没有
            "components" | "predicates" => {
                let wants: Vec<(String, Vec<String>)> = map(t)?.iter().map(|(k, v)| (crate::commands::full_id(k), ids(v).unwrap_or_default())).collect();
                entity_check(move |c, x| {
                    let has = |key: &str| match x.id {
                        EntityId::Mob(n) => c.host.mobs().get(n).and_then(|m| m.component(key)),
                        _ => None,
                    };
                    wants.iter().all(|(k, l)| has(k).is_some_and(|v| l.contains(&v)))
                })
            }
            "type_specific/player" => self.player(map(t)?)?,
            "type_specific/sheep" => {
                let sheared = opt(map(t)?, "sheared", boolean)?;
                entity_check(move |c, x| {
                    let EntityId::Mob(n) = x.id else { return false };
                    c.host.mobs().get(n).is_some_and(|m| m.kind == MobKind::Sheep && sheared.is_none_or(|v| v == m.has(flag::SHEARED)))
                })
            }
            "type_specific/cube_mob" => {
                let size = opt_ints(map(t)?, "size")?;
                entity_check(move |c, x| {
                    let EntityId::Mob(n) = x.id else { return false };
                    c.host.mobs().get(n).and_then(crate::mob::Mob::cube_size).is_some_and(|v| size.has(v))
                })
            }
            // 引擎没有这些实体
            "type_specific/lightning" | "type_specific/fishing_hook" | "type_specific/raider" => {
                map(t)?;
                Arc::new(|_, _, _| false)
            }
            k => return unknown("entity_sub_predicate_type", k),
        })
    }

    /// `EntityFlagsPredicate`
    fn flags(&self, c: &Compound) -> R<Test> {
        let f = |k: &str| opt(c, k, boolean);
        let (ground, fire, sneak, sprint, swim, fly) = (f("is_on_ground")?, f("is_on_fire")?, f("is_sneaking")?, f("is_sprinting")?, f("is_swimming")?, f("is_flying")?);
        let (baby, wet, glide) = (f("is_baby")?, f("is_in_water")?, f("is_fall_flying")?);
        Ok(entity_check(move |c, x| {
            let who = x.id;
            let is = |want: Option<bool>, now: bool| want.is_none_or(|v| v == now);
            let alive = matches!(who, EntityId::Player(_) | EntityId::Mob(_));
            let gliding = matches!(who, EntityId::Player(n) if c.host.body(n).is_some_and(|p| p.pose == Pose::Gliding));
            if !is(ground, on_ground(c, who)) || alive && !is(glide, gliding) {
                return false;
            }
            match who {
                EntityId::Player(n) => {
                    let Some(p) = c.host.body(n) else { return false };
                    // 引擎不记“在游泳”，在水里疾跑着趴下就是
                    let swims = p.pose == Pose::Crawling && p.water > 0.0 && p.sprinting;
                    is(fire, p.vitals.fire > 0) && is(sneak, p.crouching) && is(sprint, p.sprinting) && is(swim, swims) && is(fly, p.flying) && is(wet, p.water > 0.0) && is(baby, false)
                }
                EntityId::Mob(n) => {
                    let Some(m) = c.host.mobs().get(n) else { return false };
                    let still = [fire, sneak, sprint, swim, fly].iter().all(|w| is(*w, false));
                    still && is(wet, m.wet) && is(baby, m.baby())
                }
                _ => [fire, sneak, sprint, swim, fly, wet].iter().all(|w| is(*w, false)),
            }
        }))
    }

    /// `PlayerPredicate`。统计都是 0。
    fn player(&self, c: &Compound) -> R<Test> {
        let level = opt_ints(c, "level")?;
        let (food, saturation) = match c.get("food") {
            Some(t) => (opt_ints(map(t)?, "level")?, opt_doubles(map(t)?, "saturation")?),
            None => (Bounds { min: None, max: None }, Bounds { min: None, max: None }),
        };
        let modes = opt(c, "gamemode", |t| super::read::all(t, string))?;
        let stats = opt(c, "stats", |t| super::read::all(t, |t| opt_ints(map(t)?, "value")))?.unwrap_or_default();
        let recipes = opt(c, "recipes", |t| map(t)?.iter().map(|(k, t)| Ok((crate::commands::full_id(k), boolean(t)?))).collect::<R<Vec<_>>>())?.unwrap_or_default();
        // 真假是整个进度完成没有，写成表的是各条条件
        let want = |t: &Tag| match t {
            Tag::Compound(c) => c.iter().map(|(k, t)| Ok((k.clone(), boolean(t)?))).collect::<R<Vec<_>>>().map(Want::Each),
            t => boolean(t).map(Want::Done),
        };
        let advancements = opt(c, "advancements", |t| map(t)?.iter().map(|(k, t)| Ok((crate::commands::full_id(k), want(t)?))).collect::<R<Vec<_>>>())?.unwrap_or_default();
        let never = c.contains_key("looking_at") || c.contains_key("input");
        Ok(entity_check(move |c, x| {
            if !x.id.is_player() || never {
                return false;
            }
            // 配方、进度一人一份，要换他上来才看得到
            entity::on(c.cmds, c.host, x.id, |cmds, host| {
                let p = host.player();
                let mode = match p.mode {
                    GameMode::Survival => "survival",
                    GameMode::Creative => "creative",
                    GameMode::Spectator => "spectator",
                };
                level.has(p.xp.level)
                    && food.has(p.vitals.food)
                    && saturation.has(p.vitals.saturation as f64)
                    && modes.as_ref().is_none_or(|l| l.iter().any(|m| m == mode))
                    && stats.iter().all(|b| b.has(0))
                    && recipes.iter().all(|(id, want)| cmds.knows_recipe(id) == *want)
                    && advancements.iter().all(|(id, want)| cmds.has_advancement(id, want))
            })
        }))
    }
}

/// `CampfireBlock.isSmokeyPos`：下面五格里有点着的营火，中间没有挡住烟的。
fn smoky(below: impl Fn(i32) -> BlockId) -> bool {
    let r = reg();
    let lit = |b: BlockId| r.tag(b, "minecraft:campfires") && r.get(b, "lit") == Some("true");
    for d in 1..=5 {
        let b = below(d);
        if lit(b) {
            return true;
        }
        // 中间 4×4 像素的柱子碰到碰撞箱
        if r.collision(b).iter().any(|[x, _, z, x1, _, z1]| *x < 0.625 && *x1 > 0.375 && *z < 0.625 && *z1 > 0.375) {
            return lit(below(d + 1));
        }
    }
    false
}

fn on_ground(c: &Ctx, who: EntityId) -> bool {
    match who {
        EntityId::Player(n) => c.host.body(n).is_some_and(|p| p.on_ground),
        EntityId::Mob(n) => c.host.mobs().get(n).is_some_and(|m| m.on_ground),
        EntityId::Item(n) => c.host.item(n).is_some_and(|v| v.on_ground),
        EntityId::Thing(_) => false,
    }
}

/// 一刻走多少，摔了多高。
fn motion(c: &Ctx, who: EntityId) -> (DVec3, f64) {
    match who {
        EntityId::Player(n) => c.host.body(n).map_or((DVec3::ZERO, 0.0), |p| (p.delta, p.fall_distance)),
        EntityId::Mob(n) => c.host.mobs().get(n).map_or((DVec3::ZERO, 0.0), |m| (m.vel, m.fall as f64)),
        EntityId::Item(n) => (c.host.item(n).map_or(DVec3::ZERO, |v| v.vel), 0.0),
        EntityId::Thing(_) => (DVec3::ZERO, 0.0),
    }
}
