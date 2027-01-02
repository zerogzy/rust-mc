//! 目标选择器，照抄原版 26.3 `commands/arguments/selector/{EntitySelectorParser,EntitySelector}`、`options/EntitySelectorOptions`
//! （design.md D1）。选得到的是玩家、生物、掉落物和命令实体（`entity::all`）。
//! 移植 Horizon 833aa39ae，crates/horizon-client/src/game/administration/commands/selector.rs。
//! select_all、select_in_level 改用宿主访问各维度，按本局实际打开的次序合并。
//! 同版本 crates/horizon-client-render/src/random_source.rs 的 collections_shuffle 改为命令引擎独享随机源。

use super::advancement::Want;
use super::args::{Bounds, KindSet, read_id};
use super::exec::Ctx;
use super::loot::{Kind, Made, Params};
use super::coords::wrap;
use super::entity::{self, EType, Entity, EntityId};
use super::nbt::{Compound, Tag};
use super::function::TagBook;
use super::source::Source;
use super::tree::Missing;
use super::{Commands, Host, err, snbt};
use crate::Aabb;
use crate::hooks::command::reader::Reader;
use crate::hooks::command::{CommandError, PermissionLevel};
use crate::player::GameMode;
use glam::DVec3;

type Res<T> = Result<T, CommandError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Arbitrary,
    Nearest,
    Furthest,
    Random,
}

#[derive(Clone, Debug)]
enum Test {
    Kind(KindSet, bool),
    Tag(String, bool),
    Scores(Vec<(String, Bounds<i32>)>),
    /// None = 引擎没有的模式。
    Mode(Option<GameMode>, bool),
    Team(String, bool),
    Advancements(Vec<(String, Want)>),
}

/// `EntitySelector`
#[derive(Clone, Debug)]
pub(crate) struct Selector {
    limit: usize,
    entities: bool,
    /// `@s`
    current: bool,
    /// 用了 `@`（要 2 级权限）。
    at: bool,
    alive: bool,
    name: Option<String>,
    uuid: Option<[i32; 4]>,
    order: Order,
    distance: Option<Bounds<f64>>,
    level: Option<Bounds<i32>>,
    origin: [Option<f64>; 3],
    delta: [Option<f64>; 3],
    /// 俯仰、偏航。
    rot: [Option<Bounds<f32>>; 2],
    tests: Vec<Test>,
    names: Vec<(String, bool)>,
    /// `nbt=`：(要有的, 反过来)。
    nbt: Vec<(Compound, bool)>,
    /// `predicate=`：(谓词的 id, 反过来)。
    conds: Vec<(String, bool)>,
}

/// `InvertableSetOptionState`
#[derive(Default)]
struct Once {
    single: bool,
    multiple: bool,
    tags: Vec<String>,
}

impl Once {
    fn can(&self, inverted: bool) -> bool {
        !self.single && (inverted || !self.multiple)
    }
    fn mark(&mut self, inverted: bool) {
        (self.single, self.multiple) = (!inverted, inverted);
    }
}

#[derive(Default)]
struct Used {
    kind: Once,
    mode: Once,
    team: Once,
    name: Once,
    limit: bool,
    sort: bool,
    scores: bool,
    advancements: bool,
}

/// `EntityArgument.parse`：`single` 只要一个，`players` 只要玩家。
pub(crate) fn read_target(r: &mut Reader, single: bool, players: bool, tags: &TagBook, missing: &mut Missing) -> Res<Selector> {
    let s = read(r, tags, missing)?;
    if s.limit > 1 && single {
        return Err(r.error_at(0, if players { "argument.player.toomany" } else { "argument.entity.toomany" }, &[]));
    }
    if s.entities && players && !s.current {
        return Err(r.error_at(0, "argument.player.entities", &[]));
    }
    Ok(s)
}

/// `EntitySelectorParser.parse`
pub(crate) fn read(r: &mut Reader, tags: &TagBook, missing: &mut Missing) -> Res<Selector> {
    let mut s = Selector {
        limit: 1,
        entities: false,
        current: false,
        at: false,
        alive: false,
        name: None,
        uuid: None,
        order: Order::Arbitrary,
        distance: None,
        level: None,
        origin: [None; 3],
        delta: [None; 3],
        rot: [None, None],
        tests: Vec::new(),
        names: Vec::new(),
        nbt: Vec::new(),
        conds: Vec::new(),
    };
    if r.peek() != Some('@') {
        let start = r.cursor;
        let name = r.read_name()?;
        if let Some(u) = super::entities::parse_uuid(&name) {
            (s.entities, s.uuid) = (true, Some(u));
        } else if name.is_empty() || name.chars().count() > 16 {
            return Err(r.error_at(start, "argument.entity.invalid", &[]));
        } else {
            s.name = Some(name);
        }
        return Ok(s);
    }
    r.cursor += 1;
    s.at = true;
    let Some(kind) = r.peek() else { return Err(r.error("argument.entity.selector.missing", &[])) };
    (s.limit, s.entities, s.order) = match kind {
        'a' => (usize::MAX, false, Order::Arbitrary),
        'e' => (usize::MAX, true, Order::Arbitrary),
        'n' => (1, true, Order::Nearest),
        'p' => (1, false, Order::Nearest),
        'r' => (1, false, Order::Random),
        's' => (1, true, Order::Arbitrary),
        c => return Err(r.error("argument.entity.selector.unknown", &[&format!("@{c}")])),
    };
    r.cursor += 1;
    (s.current, s.alive) = (kind == 's', matches!(kind, 'e' | 'n'));
    if r.peek() == Some('[') {
        r.cursor += 1;
        s.options(r, tags, missing)?;
    }
    Ok(s)
}

/// `shouldInvertValue`、`isTag`
fn flag(r: &mut Reader, c: char) -> bool {
    r.skip_whitespace();
    let on = r.peek() == Some(c);
    if on {
        r.cursor += 1;
        r.skip_whitespace();
    }
    on
}

impl Selector {
    /// `parseOptions`
    fn options(&mut self, r: &mut Reader, tags: &TagBook, missing: &mut Missing) -> Res<()> {
        let mut used = Used::default();
        r.skip_whitespace();
        while r.peek().is_some_and(|c| c != ']') {
            r.skip_whitespace();
            let start = r.cursor;
            let key = r.read_string()?;
            if let Some(why) = self.refuses(&key, &used) {
                return Err(r.error_at(start, why, &[&key]));
            }
            r.skip_whitespace();
            if r.peek() != Some('=') {
                return Err(r.error_at(start, "argument.entity.options.valueless", &[&key]));
            }
            r.cursor += 1;
            r.skip_whitespace();
            self.option(&key, r, tags, missing, &mut used)?;
            r.skip_whitespace();
            match r.peek() {
                Some(',') => r.cursor += 1,
                Some(']') | None => break,
                _ => return Err(r.error("argument.entity.options.unterminated", &[])),
            }
        }
        if r.peek() != Some(']') {
            return Err(r.error("argument.entity.options.unterminated", &[]));
        }
        r.cursor += 1;
        Ok(())
    }

    /// `EntitySelectorOptions.get`：这个条件现在能不能写；不能时是报错的键。
    fn refuses(&self, key: &str, u: &Used) -> Option<&'static str> {
        let ok = match key {
            "distance" => self.distance.is_none(),
            "level" => self.level.is_none(),
            "x" => self.origin[0].is_none(),
            "y" => self.origin[1].is_none(),
            "z" => self.origin[2].is_none(),
            "dx" => self.delta[0].is_none(),
            "dy" => self.delta[1].is_none(),
            "dz" => self.delta[2].is_none(),
            "x_rotation" => self.rot[0].is_none(),
            "y_rotation" => self.rot[1].is_none(),
            "limit" => !self.current && !u.limit,
            "sort" => !self.current && !u.sort,
            "name" => !u.name.single,
            "gamemode" => !u.mode.single,
            "team" => !u.team.single,
            "type" => !u.kind.single,
            "scores" => !u.scores,
            "advancements" => !u.advancements,
            "tag" | "nbt" | "predicate" => true,
            _ => return Some("argument.entity.options.unknown"),
        };
        (!ok).then_some("argument.entity.options.inapplicable")
    }

    fn option(&mut self, key: &str, r: &mut Reader, tags: &TagBook, missing: &mut Missing, u: &mut Used) -> Res<()> {
        let start = r.cursor;
        let twice = |r: &Reader| r.error_at(start, "argument.entity.options.inapplicable", &[key]);
        let double = |r: &mut Reader| r.read_number::<f64>("parsing.double.expected", "parsing.double.invalid");
        match key {
            "distance" => {
                let b = Bounds::<f64>::read(r, "parsing.double.invalid", true)?;
                if [b.min, b.max].into_iter().flatten().any(|v| v < 0.0) {
                    return Err(r.error_at(start, "argument.entity.options.distance.negative", &[]));
                }
                self.distance = Some(b);
            }
            "level" => {
                let b = Bounds::<i32>::read(r, "parsing.int.invalid", true)?;
                if [b.min, b.max].into_iter().flatten().any(|v| v < 0) {
                    return Err(r.error_at(start, "argument.entity.options.level.negative", &[]));
                }
                (self.level, self.entities) = (Some(b), false);
            }
            "x" => self.origin[0] = Some(double(r)?),
            "y" => self.origin[1] = Some(double(r)?),
            "z" => self.origin[2] = Some(double(r)?),
            "dx" => self.delta[0] = Some(double(r)?),
            "dy" => self.delta[1] = Some(double(r)?),
            "dz" => self.delta[2] = Some(double(r)?),
            "x_rotation" => self.rot[0] = Some(Bounds::<f32>::read(r, "parsing.float.invalid", false)?),
            "y_rotation" => self.rot[1] = Some(Bounds::<f32>::read(r, "parsing.float.invalid", false)?),
            "limit" => {
                let n = r.read_number::<i32>("parsing.int.expected", "parsing.int.invalid")?;
                if n < 1 {
                    return Err(r.error_at(start, "argument.entity.options.limit.toosmall", &[]));
                }
                (self.limit, u.limit) = (n as usize, true);
            }
            "sort" => {
                let name = r.read_unquoted();
                self.order = match name.as_str() {
                    "nearest" => Order::Nearest,
                    "furthest" => Order::Furthest,
                    "random" => Order::Random,
                    "arbitrary" => Order::Arbitrary,
                    _ => return Err(r.error_at(start, "argument.entity.options.sort.irreversible", &[&name])),
                };
                u.sort = true;
            }
            "name" => {
                let not = flag(r, '!');
                let name = r.read_name()?;
                if !u.name.can(not) {
                    return Err(twice(r));
                }
                u.name.mark(not);
                self.names.push((name, not));
            }
            "gamemode" => {
                let not = flag(r, '!');
                if !u.mode.can(not) {
                    return Err(twice(r));
                }
                let name = r.read_unquoted();
                let mode = match name.as_str() {
                    "survival" => Some(GameMode::Survival),
                    "creative" => Some(GameMode::Creative),
                    "spectator" => Some(GameMode::Spectator),
                    "adventure" => None,
                    _ => return Err(r.error_at(start, "argument.entity.options.mode.invalid", &[&name])),
                };
                u.mode.mark(not);
                self.entities = false;
                self.tests.push(Test::Mode(mode, not));
            }
            "team" => {
                let not = flag(r, '!');
                let name = r.read_unquoted();
                if !u.team.can(not) {
                    return Err(twice(r));
                }
                u.team.mark(not);
                self.tests.push(Test::Team(name, not));
            }
            "type" => {
                let not = flag(r, '!');
                if flag(r, '#') {
                    let id = read_id(r)?;
                    if u.kind.single || u.kind.tags.contains(&id) {
                        return Err(twice(r));
                    }
                    u.kind.mark(true);
                    // 没有这个标签：一个都选不到（`TagKey` 解析时不查）
                    let set = tags.kinds(&id).unwrap_or_default();
                    u.kind.tags.push(id);
                    self.tests.push(Test::Kind(set, not));
                } else {
                    if !u.kind.can(not) {
                        return Err(twice(r));
                    }
                    let id = read_id(r)?;
                    let set = match EType::parse(&id) {
                        Ok(Some(EType::Player)) => {
                            self.entities &= not;
                            KindSet(vec![EType::Player])
                        }
                        Ok(Some(t)) => KindSet(vec![t]),
                        Ok(None) => {
                            missing.ignored.push(format!("实体 {id}"));
                            KindSet::default()
                        }
                        Err(()) => return Err(r.error_at(start, "argument.entity.options.type.invalid", &[&id])),
                    };
                    u.kind.mark(not);
                    self.tests.push(Test::Kind(set, not));
                }
            }
            "tag" => {
                let not = flag(r, '!');
                self.tests.push(Test::Tag(r.read_unquoted(), not));
            }
            "nbt" => {
                let not = flag(r, '!');
                self.nbt.push((snbt::read_compound(r)?, not));
            }
            "scores" => {
                r.expect('{')?;
                r.skip_whitespace();
                let mut list: Vec<(String, Bounds<i32>)> = Vec::new();
                while r.peek().is_some_and(|c| c != '}') {
                    r.skip_whitespace();
                    let name = r.read_unquoted();
                    r.skip_whitespace();
                    r.expect('=')?;
                    r.skip_whitespace();
                    let b = Bounds::<i32>::read(r, "parsing.int.invalid", true)?;
                    list.retain(|x| x.0 != name);
                    list.push((name, b));
                    r.skip_whitespace();
                    if r.peek() == Some(',') {
                        r.cursor += 1;
                    }
                }
                r.expect('}')?;
                u.scores = true;
                self.tests.push(Test::Scores(list));
            }
            "advancements" => {
                self.tests.push(Test::Advancements(advancements(r)?));
                (self.entities, u.advancements) = (false, true);
            }
            _ => {
                let not = flag(r, '!');
                self.conds.push((read_id(r)?, not));
            }
        }
        Ok(())
    }

    /// 选得到玩家以外的（`includesEntities`）。
    pub fn selects_entities(&self) -> bool {
        self.entities
    }

    /// 只能选到一个。
    pub fn is_single(&self) -> bool {
        self.limit <= 1
    }

    /// EntitySelectorOptions 设置了位置、范围或距离时才限于一个世界。
    fn world_limited(&self) -> bool {
        self.distance.is_some() || self.origin.iter().chain(&self.delta).any(Option::is_some)
    }

    pub fn find(&self, c: &mut Commands, host: &mut dyn Host, s: &Source, players: bool) -> Res<Vec<EntityId>> {
        if self.at && s.level < PermissionLevel::Gamemasters {
            return Err(err("argument.entity.selector.not_allowed", &[]));
        }
        let here = host.level().dimension;
        if host.dimensions().is_empty() || (!self.current && self.world_limited()) {
            return self.select_all(c, host, s, players, &[here]);
        }
        if self.current {
            let Some(id) = s.entity else { return Ok(Vec::new()) };
            let dim = entity::resident(c, host, id);
            return self.select_all(c, host, s, players, &[dim]);
        }
        let dims = host.dimensions().to_vec();
        self.select_all(c, host, s, players, &dims)
    }

    fn select_all(&self, c: &mut Commands, host: &mut dyn Host, s: &Source, players: bool, dims: &[world::Identifier]) -> Res<Vec<EntityId>> {
        let online = (players || !self.entities) && !self.world_limited() && !self.current;
        let mut found = Vec::new();
        for &dim in dims {
            if !online && self.order == Order::Arbitrary && found.len() >= self.limit {
                break;
            }
            let mut collect = |c: &mut Commands, host: &mut dyn Host| self.select_in_level(c, host, s, players, &mut found);
            if dim == host.level().dimension {
                collect(c, host);
            } else {
                let mut visited = false;
                host.visit_dimension(dim, c, &mut |c, host| {
                    visited = true;
                    collect(c, host);
                });
                if !visited {
                    return Err(err("argument.dimension.invalid", &[dim.as_str()]));
                }
            }
        }
        if online && found.len() > 1 && !c.people.is_empty() {
            let order: std::collections::HashMap<_, _> = c.people.iter().enumerate().map(|(i, p)| (EntityId::Player(p.0), i)).collect();
            found.sort_by_key(|p| order.get(&p.0).copied().unwrap_or(usize::MAX));
        }
        match self.order {
            Order::Arbitrary => {}
            Order::Nearest => found.sort_by(|a, b| a.1.total_cmp(&b.1)),
            Order::Furthest => found.sort_by(|a, b| b.1.total_cmp(&a.1)),
            Order::Random => {
                let random = c.selector_rng.get_or_insert_with(|| {
                    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i64);
                    levelgen::RandomSource::legacy(nanos)
                });
                for i in (1..found.len()).rev() {
                    found.swap(i, random.next_int_bounded(i as i32 + 1) as usize);
                }
            }
        }
        Ok(found.into_iter().take(self.limit).map(|(id, _)| id).collect())
    }

    fn select_in_level(&self, c: &mut Commands, host: &mut dyn Host, s: &Source, players: bool, found: &mut Vec<(EntityId, f64)>) {
        if let Some(n) = &self.name {
            // PlayerList.getPlayerByName 不分大小写
            let id = host.ids().into_iter().find(|id| c.person(*id).is_some_and(|m| m.name.eq_ignore_ascii_case(n)));
            found.extend(id.map(|n| (EntityId::Player(n), 0.0)));
            return;
        }
        if let Some(u) = self.uuid {
            let id = c.by_uuid(u).filter(|id| (!players || id.is_player()) && entity::get(c, host, *id).is_some());
            found.extend(id.map(|e| (e, 0.0)));
            return;
        }
        let players = players || !self.entities;
        let at = DVec3::new(self.origin[0].unwrap_or(s.pos.x), self.origin[1].unwrap_or(s.pos.y), self.origin[2].unwrap_or(s.pos.z));
        let area = self.area().map(|(min, max)| Aabb { min: min + at, max: max + at });
        if self.current {
            let e = s.entity.filter(|e| !players || e.is_player()).and_then(|id| {
                entity::get(c, host, id).or_else(|| s.snapshot(id).map(|(_, e)| e))
            });
            if let Some(e) = e.filter(|e| self.fits(c, host, e, at, &area)) {
                found.push((e.id, 0.0));
            }
            return;
        }
        let stop = if self.order == Order::Arbitrary && (!players || self.world_limited()) { self.limit } else { usize::MAX };
        let list = if players { entity::players(host) } else { entity::all(c, host) };
        for e in list {
            if found.len() >= stop {
                break;
            }
            // 掉落物、命令实体在就是活着
            let alive = matches!(e.id, EntityId::Item(_) | EntityId::Thing(_)) || !self.alive || entity::alive(c, host, e.id);
            if alive && self.fits(c, host, &e, at, &area) {
                found.push((e.id, e.pos.distance_squared(at)));
            }
        }
    }

    fn fits(&self, c: &mut Commands, host: &mut dyn Host, e: &Entity, at: DVec3, area: &Option<Aabb>) -> bool {
        // 位置不用换人就看得到，先比
        self.distance.is_none_or(|b| b.has_square(e.pos.distance_squared(at)))
            && area.as_ref().is_none_or(|a| a.intersects(&e.bbox))
            && entity::on(c, host, e.id, |c, host| self.own(c, host, e))
    }

    /// 看实体自己的那些条件；是玩家的话他已经换在上面。
    fn own(&self, c: &mut Commands, host: &mut dyn Host, e: &Entity) -> bool {
        self.test(c, host, e)
            && self.nbt.iter().all(|(pattern, not)| {
                // NbtUtils.compareNbt(pattern, 实体的, true)
                let got = super::entity_nbt::for_test(c, host, e.id);
                got.is_some_and(|g| Tag::Compound(pattern.clone()).matches(Some(&Tag::Compound(g)))) != *not
            })
            && self.conds.iter().all(|(id, not)| holds(c, host, id, *not, e, e.pos))
    }

    /// `getSelector` 里的 AABB（相对于起点）。
    fn area(&self) -> Option<(DVec3, DVec3)> {
        if self.delta.iter().all(Option::is_none) {
            let r = self.distance?.max?;
            return Some((DVec3::splat(-r), DVec3::splat(r + 1.0)));
        }
        let d = DVec3::from_array(self.delta.map(|d| d.unwrap_or(0.0)));
        Some((d.min(DVec3::ZERO), d.max(DVec3::ZERO) + 1.0))
    }

    fn test(&self, c: &Commands, host: &dyn Host, e: &Entity) -> bool {
        let turned = |b: &Option<Bounds<f32>>, v: f32| {
            b.as_ref().is_none_or(|b| {
                let (min, max, v) = (wrap(b.min.unwrap_or(0.0)), wrap(b.max.unwrap_or(359.0)), wrap(v));
                if min > max { v >= min || v <= max } else { v >= min && v <= max }
            })
        };
        self.level.is_none_or(|b| e.ty == EType::Player && b.has(host.player().xp.level))
            && turned(&self.rot[0], e.pitch)
            && turned(&self.rot[1], e.yaw)
            && self.names.iter().all(|(n, not)| (entity::plain_name(c, host, e.id) == *n) != *not)
            && self.tests.iter().all(|t| match t {
                Test::Kind(set, not) => set.has(e.ty) != *not,
                Test::Tag(tag, not) => {
                    let own = c.tags(e.id);
                    (if tag.is_empty() { own.is_none_or(|t| t.is_empty()) } else { own.is_some_and(|t| t.contains(tag)) }) != *not
                }
                Test::Scores(list) => {
                    // 还没有 UUID 的实体不会有分数
                    c.known_name(e.id).is_some_and(|name| list.iter().all(|(o, b)| c.scoreboard.get(&name, o).is_some_and(|v| b.has(v))))
                }
                Test::Mode(mode, not) => e.mode.is_some_and(|m| (Some(m) == *mode) != *not),
                Test::Advancements(list) => e.ty == EType::Player && list.iter().all(|(id, want)| c.has_advancement(id, want)),
                Test::Team(name, not) => (c.team_of(e.id).map_or("", |t| t.0) == name) != *not,
            })
    }
}

/// `advancements={…}`；同一个进度写了几次的算最后一次。
fn advancements(r: &mut Reader) -> Res<Vec<(String, Want)>> {
    let mut all: Vec<(String, Want)> = Vec::new();
    r.expect('{')?;
    r.skip_whitespace();
    while r.peek().is_some_and(|c| c != '}') {
        r.skip_whitespace();
        let id = read_id(r)?;
        r.skip_whitespace();
        r.expect('=')?;
        r.skip_whitespace();
        let want = if r.peek() == Some('{') {
            let mut each: Vec<(String, bool)> = Vec::new();
            r.cursor += 1;
            r.skip_whitespace();
            while r.peek().is_some_and(|c| c != '}') {
                r.skip_whitespace();
                let name = r.read_unquoted();
                r.skip_whitespace();
                r.expect('=')?;
                r.skip_whitespace();
                let v = r.read_bool()?;
                each.retain(|x| x.0 != name);
                each.push((name, v));
                r.skip_whitespace();
                if r.peek() == Some(',') {
                    r.cursor += 1;
                }
            }
            r.skip_whitespace();
            r.expect('}')?;
            Want::Each(each)
        } else {
            Want::Done(r.read_bool()?)
        };
        all.retain(|x| x.0 != id);
        all.push((id, want));
        r.skip_whitespace();
        if r.peek() == Some(',') {
            r.cursor += 1;
        }
    }
    r.expect('}')?;
    Ok(all)
}

/// `predicate=`：没有这个谓词时，反过来写也不成立。
fn holds(c: &mut Commands, host: &mut dyn Host, id: &str, not: bool, e: &Entity, at: DVec3) -> bool {
    let book = c.lib.book.clone();
    let Some(Made::Cond(f)) = book.loot.get(Kind::Predicate, id, &book) else { return false };
    Ctx::new(c, host).test_loot(&f, Params { origin: at, this: Some(e.id), ..Params::default() }) != not
}
