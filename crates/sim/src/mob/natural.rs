// 照抄原版 26.3 net/minecraft/world/level/NaturalSpawner.java、LocalMobCapCalculator.java、PotentialCalculator.java，
// net/minecraft/world/entity/SpawnPlacementTypes.java，net/minecraft/server/level/ServerChunkCache.java 的 tickChunks，
// Animal、Wolf、Fox 的 check…SpawnRules 和 AgeableMob、Fox 的 finalizeSpawn
// 改动：引擎没有的生物抽中时什么也不放；某个分类里引擎一种都不认识时整个分类不试（结果一样）；随机数是引擎自己的。

//! 有群系的世界的自然生成（openspec 变更 vanilla-biome-spawns，design.md D4、D5）。

use super::biome_spawns::{BiomeSpawns, Entry, Lists, category, find_entity};
use super::kind::Kind;
use super::types::{self, Heightmap, MobCategory, SpawnPlacementType};
use super::{Env, Land, Mobs, flag, monster, who_of};
use crate::collide::{self, Aabb, Ctx};
use crate::level::View;
use crate::place::conductor;
use glam::{DVec3, IVec3};
use levelgen::RandomSource;
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;
use world::BlockId;
use world::blocks::{Support, flag as block_flag, fluid, reg};

/// `NaturalSpawner.SPAWN_DISTANCE_CHUNK`。
const SPAWN_CHUNKS: i32 = 8;
/// `NaturalSpawner.MAGIC_NUMBER`：17 × 17。
const MAGIC: usize = 289;
/// 方向编号里的上。
const UP: usize = 2;

/// 只有有群系的世界用的状态。单独装箱，理由同 `Mobs::hs`。
#[derive(Default)]
pub(super) struct Nature {
    spawns: Option<Arc<BiomeSpawns>>,
    /// 去过的区块里，结构的名单用到了哪些分类（[`Mobs::note_boxes`]）。
    boxed: [bool; MobCategory::ALL.len()],
    /// 各个玩家在哪个区块，和按它数出来的可生成区块数。
    around: Vec<(i32, i32)>,
    chunks: usize,
    /// 天黑了多少（`Level.getSkyDarken`）。
    dark: u8,
    /// 世界出生点：24 格以内不生成。
    spawn_point: Option<IVec3>,
}

/// 一群里各只共用的（`SpawnGroupData`）。
#[derive(Default)]
struct Group {
    size: usize,
    /// 第一只的花色。
    first: Option<u8>,
    snowy: bool,
    /// 实体类的 `finalizeSpawn` 放的。
    data: types::GroupData,
}

/// 离玩家够近、能生成的区块（`ChunkMap.playerIsCloseEnoughForSpawning`）：区块中心的水平距离不到 128 格。
pub(super) fn close(p: &Env, c: (i32, i32)) -> bool {
    p.flat2(DVec3::new((c.0 * 16 + 8) as f64, 0.0, (c.1 * 16 + 8) as f64)) < 16384.0
}

fn chunk(pos: DVec3) -> (i32, i32) {
    ((pos.x.floor() as i32) >> 4, (pos.z.floor() as i32) >> 4)
}

/// 这一格这个分类的名单（`ChunkGenerator.getMobsAt`）：在写了这个分类的结构里用结构的，空的就是不许生成；不然用群系的。
fn mobs_at<'a>(v: &impl View, lists: &'a Lists, cat: MobCategory, p: IVec3) -> Cow<'a, [Entry]> {
    let boxes = v.spawn_boxes(p.x >> 4, p.z >> 4);
    match boxes.iter().find_map(|b| b.at(p.to_array(), cat.name())) {
        Some(l) => Cow::Owned(l.iter().map(|e| Entry::new(e, types::all())).collect()),
        None => Cow::Borrowed(lists.of(cat)),
    }
}

/// 按权重抽一项（`WeightedList.getRandom`）。
fn pick(list: &[Entry], next: impl FnOnce(u32) -> u32) -> Option<&Entry> {
    let total: u32 = list.iter().map(|e| e.weight).sum();
    if total == 0 {
        return None;
    }
    let mut k = next(total);
    list.iter().find(|e| {
        let hit = k < e.weight;
        k = k.wrapping_sub(if hit { 0 } else { e.weight });
        hit
    })
}

fn placement_type(k: Kind) -> SpawnPlacementType {
    match types::get(k) {
        // 26.3 只有狐狸在原有几种里是 NO_RESTRICTIONS；没登记的模组类型也是
        Some(t) => t.placed.map_or(SpawnPlacementType::NoRestrictions, |p| p.0),
        None if k == Kind::Fox => SpawnPlacementType::NoRestrictions,
        None => SpawnPlacementType::OnGround,
    }
}

/// 着着火的方块（`NodeEvaluator.isBurningBlock`）。
pub(super) fn burning(id: BlockId) -> bool {
    let r = reg();
    r.tag(id, "fire") || matches!(r.block(id).name, "lava" | "magma_block" | "lava_cauldron") || (r.tag(id, "campfires") && r.is(id, "lit", "true"))
}

/// 会伤到它的方块（`EntityType.isBlockDangerous`）。
fn dangerous(k: Kind, id: BlockId) -> bool {
    let r = reg();
    if types::get(k).and_then(|t| t.builder.immune_to).is_some_and(|tag| r.tag(id, tag)) {
        return false;
    }
    let immune = types::get(k).is_some_and(|t| t.builder.fire_immune);
    let name = r.block(id).name;
    !immune && burning(id) || matches!(name, "wither_rose" | "sweet_berry_bush" | "cactus" | "powder_snow")
}

/// `NaturalSpawner.isValidEmptySpawnBlock`。
pub(super) fn empty(k: Kind, id: BlockId) -> bool {
    reg().state(id).fluid == 0 && empty_dry(k, id)
}

/// 同上，不看流体。
pub(super) fn empty_dry(k: Kind, id: BlockId) -> bool {
    let s = reg().state(id);
    !s.flag(block_flag::COLLISION_FULL) && !s.flag(block_flag::SIGNAL_SOURCE) && !reg().tag(id, "prevent_mob_spawning_inside") && !dangerous(k, id)
}

/// 脚下的方块能不能站着生成（`BlockState.isValidSpawn`）：默认是顶面结实、亮度小于 14，几种方块另有规定。
pub(super) fn valid_floor(k: Kind, id: BlockId) -> bool {
    let b = reg().block(id);
    match b.name {
        "soul_sand" | "carved_pumpkin" | "jack_o_lantern" => return true,
        "magma_block" => return types::get(k).is_some_and(|t| t.builder.fire_immune),
        "ice" | "frosted_ice" => return k.spec().name == "minecraft:polar_bear",
        "bedrock" | "barrier" | "moving_piston" => return false,
        // 树叶只有豹猫和鹦鹉能站，引擎里没有这两种
        n if b.is("LeavesBlock") || b.is("TrapDoorBlock") || n.ends_with("glass") || n.ends_with("_grate") => return false,
        _ => {}
    }
    let s = reg().state(id);
    s.sturdy(UP, Support::Full) && s.light < 14
}

/// 最高的一格下面能不能走过去（`isPathfindable(LAND)`）：没有碰撞箱的都能。
fn walkable(id: BlockId) -> bool {
    let s = reg().state(id);
    s.fluid == 0 && reg().collision(id).is_empty()
}

impl Mobs {
    /// 这个世界的群系名单；没有群系的世界是 None。
    pub(super) fn biome_spawns(&mut self, v: &impl View) -> Option<Arc<BiomeSpawns>> {
        let data = v.biome_data()?;
        if self.nature.spawns.as_ref().is_none_or(|s| !Arc::ptr_eq(&s.biomes, data)) {
            self.nature.spawns = Some(Arc::new(BiomeSpawns::installed(data)));
        }
        self.nature.spawns.clone()
    }

    /// 换一份名单用（测试里拿自己的修改器建的）。
    pub fn use_biome_spawns(&mut self, s: Arc<BiomeSpawns>) {
        self.nature.spawns = Some(s);
    }

    /// 天黑了多少（`Level.getSkyDarken`）。
    pub(super) fn sky_darken(&self) -> u8 {
        self.nature.dark
    }

    /// `Level.isBrightOutside`
    pub fn is_bright_outside(&self) -> bool {
        self.sky_darken() < 4
    }

    /// 天黑了多少，`Level::brief_mobs` 每刻抄来。
    pub fn set_sky_darken(&mut self, dark: u8) {
        self.nature.dark = dark;
    }

    /// 世界出生点（`LevelData.getRespawnData`），拿着整局游戏的一方每刻写。
    pub fn set_spawn_point(&mut self, p: Option<IVec3>) {
        self.nature.spawn_point = p;
    }

    /// 一个区块刚进范围：记下它里面的结构用到了哪些分类。群系里谁都不用的分类平时整个跳过，结构用到了就得试。
    pub(super) fn note_boxes(&mut self, v: &impl View, c: (i32, i32)) {
        for o in v.spawn_boxes(c.0, c.1).iter().flat_map(|b| b.overrides.iter()) {
            if let Some(cat) = MobCategory::named(&o.category)
                && o.spawns.iter().any(|e| e.weight > 0 && find_entity(types::all(), &e.kind).is_some())
            {
                self.nature.boxed[cat as usize] = true;
            }
        }
    }

    /// 一个区块第一次有的动物（`NaturalSpawner.spawnMobsForChunkGeneration`）。种子和区块定了，放出来的就一样。
    pub fn spawn_original(&mut self, v: &impl View, c: (i32, i32), s: &BiomeSpawns, players: &[Env]) {
        let (xo, zo) = (c.0 * 16, c.1 * 16);
        let Some(lists) = v.biome_at(IVec3::new(xo, v.height().end() - 1, zo)).and_then(|b| s.get(b)) else { return };
        let mobs = lists.of(MobCategory::Creature);
        if mobs.is_empty() || !self.border.has_column(c.0, c.1) {
            return;
        }
        // `WorldgenRandom.setDecorationSeed`
        let mut r = RandomSource::legacy(self.seed as i64);
        let (sx, sz) = (r.next_long() | 1, r.next_long() | 1);
        let seed = (xo as i64).wrapping_mul(sx).wrapping_add((zo as i64).wrapping_mul(sz)) ^ self.seed as i64;
        let mut r = RandomSource::legacy(seed);
        // 出生时的花色、朝向也要每次一样
        let keep = std::mem::replace(&mut self.rng, (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        while r.next_float() < lists.probability {
            let Some(e) = pick(mobs, |n| r.next_int_bounded(n as i32) as u32) else { continue };
            let count = if e.count[0] == e.count[1] { e.count[0] } else { r.next_int_between_inclusive(e.count[0] as i32, e.count[1] as i32) as u32 };
            let (x0, z0) = (xo + r.next_int_bounded(16), zo + r.next_int_bounded(16));
            let Some(kind) = e.kind else { continue };
            let (mut x, mut z) = (x0, z0);
            let mut group = Group::default();
            for _ in 0..count {
                for _ in 0..4 {
                    let done = self.settle_one(v, s, kind, x, z, c, &mut group, players, &mut r);
                    // 原文的 `continue`：碰着方块、规则不过时原地再试，不挪
                    let Some(done) = done else { continue };
                    let mut step = || r.next_int_bounded(5) - r.next_int_bounded(5);
                    (x, z) = (x + step(), z + step());
                    while (x >> 4, z >> 4) != c {
                        (x, z) = (x0 + step(), z0 + step());
                    }
                    if done {
                        break;
                    }
                }
            }
        }
        self.rng = keep;
    }

    /// 试着放一只：放成了、没放成；None = 没放成，而且原地再试。
    #[allow(clippy::too_many_arguments)]
    fn settle_one(&mut self, v: &impl View, s: &BiomeSpawns, kind: Kind, x: i32, z: i32, c: (i32, i32), group: &mut Group, players: &[Env], r: &mut RandomSource) -> Option<bool> {
        let mut p = IVec3::new(x, self.surface(v, kind, x, z), z);
        if placement_type(kind) == SpawnPlacementType::OnGround && walkable(v.block(p - IVec3::Y)) {
            p.y -= 1;
        }
        if !self.position_ok(v, kind, p) {
            return Some(false);
        }
        let width = kind.spec().size[0];
        let inside = |a: i32, o: i32| (a as f64).clamp(o as f64 + width, o as f64 + 16.0 - width);
        let at = DVec3::new(inside(x, c.0 * 16), p.y as f64, inside(z, c.1 * 16));
        let q = at.floor().as_ivec3();
        if !self.fits(v, kind, at) || !self.rules_ok(v, kind, q, players) {
            return None;
        }
        let _ = r.next_float(); // 朝向
        // 生成区块时不管现在几点（`WorldGenRegion.getSkyDarken` 是 0）
        Some(self.wants(v, kind, q, 0) && self.unobstructed(v, kind, at) && self.born(v, s, kind, at, group, players))
    }

    /// 类型登记的高度图上最高的一格的上面（`getHeight(SpawnPlacements.getHeightmapType(type), x, z)`）。
    fn surface(&self, v: &impl View, kind: Kind, x: i32, z: i32) -> i32 {
        let map = types::get(kind).and_then(|t| t.placed).map_or(Heightmap::MotionBlockingNoLeaves, |p| p.1);
        let (mut y, low) = (v.roof(x, z), v.height().min_y());
        match map {
            Heightmap::MotionBlocking => {}
            Heightmap::WorldSurface => {
                while v.block(IVec3::new(x, y, z)) != world::AIR {
                    y += 1;
                }
            }
            Heightmap::MotionBlockingNoLeaves | Heightmap::OceanFloor => {
                let counts = |id: BlockId| {
                    let s = reg().state(id);
                    let fluid = s.fluid != 0 && map == Heightmap::MotionBlockingNoLeaves;
                    (s.flag(block_flag::BLOCKS_MOTION) || fluid) && !(map == Heightmap::MotionBlockingNoLeaves && reg().block(id).is("LeavesBlock"))
                };
                while y > low && !counts(v.block(IVec3::new(x, y - 1, z))) {
                    y -= 1;
                }
            }
        }
        y
    }

    /// `SpawnPlacements.isSpawnPositionOk`。
    pub(super) fn position_ok(&self, v: &impl View, kind: Kind, p: IVec3) -> bool {
        let at = |d: i32| v.block(p + IVec3::Y * d);
        match placement_type(kind) {
            SpawnPlacementType::NoRestrictions => true,
            _ if !self.border.has_block(p) => false,
            SpawnPlacementType::OnGround => valid_floor(kind, at(-1)) && empty(kind, at(0)) && empty(kind, at(1)),
            SpawnPlacementType::InWater => reg().state(at(0)).fluid & fluid::WATER != 0 && !conductor(at(1)),
            SpawnPlacementType::InLava => reg().state(at(0)).lava(),
        }
    }

    /// `Monster.checkMonsterSpawnRules(kind, level, reason, p, random)`：模组自己放怪物的时候问。
    pub fn check_spawn_rules(&self, v: &impl View, kind: Kind, p: IVec3) -> bool {
        // `Mob.checkMobSpawnRules`：站得住；自然生成那边由位置的种类看过了
        valid_floor(kind, v.block(p - IVec3::Y)) && self.rules_ok(v, kind, p, &[])
    }

    /// `SpawnPlacements.checkSpawnRules`。
    pub(super) fn rules_ok(&self, v: &impl View, kind: Kind, p: IVec3, players: &[Env]) -> bool {
        if monster(kind) && !self.world.spawns_monsters() {
            return false;
        }
        let below = v.block(p - IVec3::Y);
        let [sky, block] = v.light(p);
        let tag = |t: &str| reg().tag(below, t);
        match types::get(kind) {
            Some(t) => t.placement.is_none_or(|rule| {
                let mut c = types::SpawnCtx::new(kind, p, v).seeded(self.rng);
                c.sky_darken = self.nature.dark;
                (c.seed, c.clock) = (self.seed as i64, self.hs.world.clock);
                (c.night, c.thundering) = players.first().map_or((false, self.hs.world.thunder), |e| (e.night(), e.thunder));
                rule(&c)
            }),
            None => {
                tag(match kind {
                    Kind::Wolf => "wolves_spawnable_on",
                    Kind::Fox => "foxes_spawnable_on",
                    _ => "animals_spawnable_on",
                }) && sky.max(block) > 8
            }
        }
    }

    /// `PathfinderMob.checkSpawnRules`：`getWalkTargetValue` 不小于 0。动物在草方块上总是行，别处看现在多亮；怪物反过来；
    /// 别的分类是 0。`dark` 是天黑了多少。
    fn wants(&self, v: &impl View, kind: Kind, p: IVec3, dark: u8) -> bool {
        // `Mob.checkSpawnRules`：不是 `PathfinderMob` 的不挑
        if super::types::get(kind).is_some_and(|t| t.builder.class.no_pathfinder) {
            return true;
        }
        let below = v.block(p - IVec3::Y);
        let [sky, block] = v.light(p);
        let now = sky.saturating_sub(dark).max(block) as f32 / 15.0;
        let bright = now / (4.0 - 3.0 * now) - 0.5;
        match category(kind) {
            MobCategory::Creature => reg().block(below).name == "grass_block" || bright >= 0.0,
            MobCategory::Monster => -bright >= 0.0,
            _ => true,
        }
    }

    /// `level.noCollision(type.getSpawnAABB(…))`。
    pub(super) fn fits(&self, v: &impl View, kind: Kind, at: DVec3) -> bool {
        let [w, h] = kind.spec().size.map(|s| s * super::types::get(kind).map_or(1.0, |t| t.builder.spawn_dimensions_scale));
        collide::no_collision(&Land(v), &Aabb::at_feet(at, w, h), Ctx::default())
    }

    /// `Mob.checkSpawnObstruction`：身子里没有水和岩浆，也没有挨着别的活物。
    pub(super) fn unobstructed(&self, v: &impl View, kind: Kind, at: DVec3) -> bool {
        let [w, h] = kind.spec().size;
        let b = Aabb::at_feet(at, w, h);
        if placement_type(kind) == SpawnPlacementType::InWater {
            return super::ai::swim::free(&self.list, &self.players, &b);
        }
        let (lo, hi) = (b.min.floor().as_ivec3(), b.max.ceil().as_ivec3());
        let wet = (lo.x..hi.x).any(|x| (lo.y..hi.y).any(|y| (lo.z..hi.z).any(|z| reg().state(v.block(IVec3::new(x, y, z))).fluid != 0)));
        !wet && super::ai::swim::free(&self.list, &self.players, &b)
    }

    /// 真的放一只（`finalizeSpawn`、`addFreshEntityWithPassengers`），先问生物生成事件。
    fn born(&mut self, v: &impl View, s: &BiomeSpawns, kind: Kind, at: DVec3, group: &mut Group, players: &[Env]) -> bool {
        if group.size == 0 {
            let biome = v.biome_at(at.floor().as_ivec3());
            group.snowy = biome.is_some_and(|b| s.biomes.is(b, "#spawns_snow_foxes"));
        }
        let baby = if kind.is_builtin() {
            // 除了一群里的第一只，每只 5%；狐狸从第三只起都是小的
            group.size > 0 && self.f() <= 0.05 || kind == Kind::Fox && group.size >= 2
        } else {
            // 模组类型照引擎原来的（`spawn_group`）；自己写了 `finalizeSpawn` 的由它定
            !super::finalizes(kind) && group.size > 0 && self.f() < if kind.spec().rears { 0.6 } else { 0.1 }
        };
        let near = super::nearest(players, at, |_| true).map(who_of);
        let mut ev = crate::hooks::MobSpawn { kind, pos: at, baby, why: crate::hooks::Why::Natural, health: kind.spec().hp, keep: false, near, cancel: false };
        self.fire::<crate::hooks::MobSpawn>(v, &mut ev, true);
        if ev.cancel {
            return false;
        }
        let hooked = self.hs.hooks.has::<crate::hooks::MobSpawn>();
        let id = self.spawn(kind, at, baby, group.snowy);
        self.finalize_spawn(id, crate::hooks::Why::Natural, &mut group.data);
        if let Some(k) = self.find(id) {
            let m = &mut self.list[k];
            if hooked && ev.health != kind.spec().hp {
                m.health = ev.health;
            }
            if hooked && ev.keep {
                m.set(flag::KEEP, true);
            }
            if kind.spec().alike {
                m.variant = *group.first.get_or_insert(m.variant);
            }
        }
        group.size += 1;
        true
    }

    /// 可生成的区块数（`DistanceManager.getNaturalSpawnChunkCount`）：离某个玩家 8 个区块以内的，按玩家所在的区块记着。
    fn spawnable_chunks(&mut self, players: &[Env]) -> usize {
        if self.nature.around.iter().copied().ne(players.iter().map(|p| chunk(p.pos))) {
            self.nature.around = players.iter().map(|p| chunk(p.pos)).collect();
            self.nature.chunks = square(&self.nature.around).len();
        }
        self.nature.chunks
    }

    /// 每刻的自然生成（`ServerChunkCache.tickChunks` 里和生物有关的部分）。
    pub(super) fn spawn_natural(&mut self, v: &impl View, players: &[Env], s: &BiomeSpawns) {
        let persistent = self.tick % 400 == 0;
        let mut cats: Vec<MobCategory> = MobCategory::ALL
            .into_iter()
            .filter(|&c| c != MobCategory::Misc && (s.used(c) || self.nature.boxed[c as usize]))
            .filter(|&c| (c != MobCategory::Monster || self.world.spawns_monsters()) && (persistent || c != MobCategory::Creature))
            .collect();
        if cats.is_empty() {
            return;
        }
        // createState：每个分类多少只，每个玩家周围多少只
        let chunks = self.spawnable_chunks(players);
        let mut total = [0usize; MobCategory::ALL.len()];
        let mut local = vec![[0usize; MobCategory::ALL.len()]; players.len()];
        let mut charges: Vec<(IVec3, f64)> = Vec::new();
        // 拴着的不算（`requiresCustomPersistence`）。喂过、驯服的在原版里照样算：`KEEP` 比 `isPersistenceRequired` 宽，不能拿它筛
        for m in self.list.iter().filter(|m| m.alive() && m.leash.is_none()) {
            let (c, at) = (category(m.kind) as usize, chunk(m.pos));
            if !v.loaded(at.0, at.1) {
                continue;
            }
            total[c] += 1;
            for (n, _) in local.iter_mut().zip(players).filter(|(_, p)| close(p, at)) {
                n[c] += 1;
            }
            if s.has_costs {
                let p = m.pos.floor().as_ivec3();
                charges.extend(v.biome_at(p).and_then(|b| s.get(b)?.cost(m.kind)).map(|c| (p, c.0)));
            }
        }
        cats.retain(|&c| total[c as usize] < c.max() * chunks / MAGIC);
        if cats.is_empty() {
            return;
        }
        let at: Vec<(i32, i32)> = players.iter().map(|p| chunk(p.pos)).collect();
        // 次序先排好再洗：集合的次序不固定
        let mut list: Vec<(i32, i32)> =
            square(&at).into_iter().filter(|&c| players.iter().any(|p| close(p, c)) && v.loaded(c.0, c.1) && self.border.has_column(c.0, c.1)).collect();
        list.sort_unstable();
        for i in (1..list.len()).rev() {
            let j = self.n(i as u32 + 1) as usize;
            list.swap(i, j);
        }
        for c in list {
            for &cat in &cats {
                let room = |(n, p): (&[usize; MobCategory::ALL.len()], &Env)| n[cat as usize] < cat.max() && close(p, c);
                if !local.iter().zip(players).any(room) {
                    continue;
                }
                let from = self.list.len();
                self.spawn_in_chunk(v, players, s, cat, c, &mut charges);
                for m in &self.list[from..] {
                    let at = chunk(m.pos);
                    for (n, _) in local.iter_mut().zip(players).filter(|(_, p)| close(p, at)) {
                        n[category(m.kind) as usize] += 1;
                    }
                }
            }
        }
    }

    /// `spawnCategoryForChunk` 加 `spawnCategoryForPosition`。
    fn spawn_in_chunk(&mut self, v: &impl View, players: &[Env], s: &BiomeSpawns, cat: MobCategory, c: (i32, i32), charges: &mut Vec<(IVec3, f64)>) {
        let (sx, sz) = (c.0 * 16 + self.n(16) as i32, c.1 * 16 + self.n(16) as i32);
        // WORLD_SURFACE：最高的挡东西的方块上面还可能有草、花
        let mut top = v.roof(sx, sz);
        while v.block(IVec3::new(sx, top, sz)) != world::AIR {
            top += 1;
        }
        let low = v.height().min_y();
        let y = low + self.n((top - low + 1).max(1) as u32) as i32;
        if y < low + 1 || conductor(v.block(IVec3::new(sx, y, sz))) {
            return;
        }
        let mut cluster = 0;
        for _ in 0..3 {
            let (mut x, mut z) = (sx, sz);
            let mut kind: Option<Kind> = None;
            let mut group = Group::default();
            let mut max = (self.f() * 4.0).ceil() as u32;
            let mut k = 0;
            while k < max {
                k += 1;
                x += self.n(6) as i32 - self.n(6) as i32;
                z += self.n(6) as i32 - self.n(6) as i32;
                let (p, at) = (IVec3::new(x, y, z), DVec3::new(x as f64 + 0.5, y as f64, z as f64 + 0.5));
                let far2 = players.iter().map(|e| e.pos.distance_squared(at)).fold(f64::INFINITY, f64::min);
                // isRightDistanceToPlayerAndSpawnPoint
                let home = self.nature.spawn_point.is_some_and(|s| (s.as_dvec3() + 0.5).distance_squared(at) < 576.0);
                if far2 <= 576.0 || home || ((x >> 4, z >> 4) != c && !(v.loaded(x >> 4, z >> 4) && self.border.has_column(x >> 4, z >> 4))) {
                    continue;
                }
                let Some(biome) = v.biome_at(p) else { return };
                let Some(lists) = s.get(biome) else { break };
                let list = mobs_at(v, lists, cat, p);
                let mob = match kind {
                    Some(k) => k,
                    None => {
                        if cat == MobCategory::WaterAmbient && s.biomes.is(biome, "#reduce_water_ambient_spawns") && self.f() < 0.98 {
                            break;
                        }
                        let Some(e) = pick(&list, |n| self.n(n)) else { break };
                        max = self.between(e.count[0], e.count[1]);
                        // 引擎没有的：这一群不放
                        let Some(k) = e.kind else { break };
                        kind = Some(k);
                        k
                    }
                };
                // isValidSpawnPostitionForType
                let despawn = cat.despawn_distance();
                let far_ok = types::get(mob).is_some_and(|t| t.builder.can_spawn_far_from_player);
                if !far_ok && far2 > despawn * despawn || !list.iter().any(|e| e.kind == Some(mob)) {
                    continue;
                }
                if !self.position_ok(v, mob, p) || !self.rules_ok(v, mob, p, players) || !self.fits(v, mob, at) {
                    continue;
                }
                // SpawnState.canSpawn
                let cost = lists.cost(mob);
                if let Some((charge, budget)) = cost {
                    let potential: f64 = charges.iter().map(|(q, c)| c / q.as_dvec3().distance(p.as_dvec3())).sum();
                    if charge != 0.0 && potential * charge > budget {
                        continue;
                    }
                }
                if !self.wants(v, mob, p, self.nature.dark) || !self.unobstructed(v, mob, at) || !self.born(v, s, mob, at, &mut group, players) {
                    continue;
                }
                charges.extend(cost.filter(|c| c.0 != 0.0).map(|c| (p, c.0)));
                cluster += 1;
                // getMaxSpawnClusterSize
                if cluster >= if mob == Kind::Wolf { 8 } else { types::get(mob).map_or(4, |t| t.builder.class.max_spawn_cluster) } {
                    return;
                }
            }
        }
    }
}

/// 离这些区块 8 个以内（方的）的全部区块。
fn square(at: &[(i32, i32)]) -> HashSet<(i32, i32)> {
    let mut out = HashSet::new();
    for &(x, z) in at {
        out.extend((x - SPAWN_CHUNKS..=x + SPAWN_CHUNKS).flat_map(|a| (z - SPAWN_CHUNKS..=z + SPAWN_CHUNKS).map(move |b| (a, b))));
    }
    out
}
