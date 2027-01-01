//! 兴趣点（openspec 变更 vanilla-extra-villagers，design.md D1～D5）：哪里有工作方块、床、钟，各被几只生物占着。
//!
//! 照 26.3 `net/minecraft/world/entity/ai/village/poi/{PoiType,PoiTypes,PoiManager,PoiSection,PoiRecord}.java`。
//! 改动：
//! - 放在 [`super::Mobs`] 里，生物一只一只地算，占位当场生效；
//! - 离村庄的距离直接算（斜着也算一步，就是最大的那个坐标差），不用增量的 `SectionTracker`；
//! - 同一个区段里的记录按位置排，原版是哈希表的顺序，不固定。

use crate::hooks::Hooks;
use crate::level::View;
use glam::IVec3;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use world::blocks::Registry;
use world::{BlockId, Identifier};

/// 原版 jar 里 `tags/point_of_interest_type` 的三个标签，成员展开了（`minecraft:` 省掉）。测试拿它和官方 jar 核对。
pub const VANILLA_TAGS: [(&str, &[&str]); 3] = [
    (
        "minecraft:acquirable_job_site",
        &["armorer", "butcher", "cartographer", "cleric", "farmer", "fisherman", "fletcher", "leatherworker", "librarian", "mason", "shepherd", "toolsmith", "weaponsmith"],
    ),
    ("minecraft:bee_home", &["beehive", "bee_nest"]),
    (
        VILLAGE,
        &[
            "armorer", "butcher", "cartographer", "cleric", "farmer", "fisherman", "fletcher", "leatherworker", "librarian", "mason", "shepherd", "toolsmith", "weaponsmith", "home",
            "meeting",
        ],
    ),
];

/// `PoiTypeTags.VILLAGE`：有人占着的算村庄中心。
pub const VILLAGE: &str = "minecraft:village";

/// `PoiManager.MAX_VILLAGE_DISTANCE`：离村庄最多数到几个区段。
pub const MAX_VILLAGE_DISTANCE: i32 = 6;

// ---------------- 类型 ----------------

/// 一种兴趣点（`PoiType`）。
#[derive(Clone, Debug)]
pub struct PoiType {
    /// 方块名和要对上的属性；没写属性的是全部状态。
    blocks: Vec<(String, Vec<(String, String)>)>,
    tags: Vec<String>,
    pub max_tickets: u32,
    /// 走到多近算到了。
    pub valid_range: u32,
}

impl PoiType {
    pub fn new(max_tickets: u32, valid_range: u32) -> Self {
        Self { blocks: Vec::new(), tags: Vec::new(), max_tickets, valid_range }
    }

    /// 这个方块的全部状态（`PoiTypes.getBlockStates`）。`name` 可以是别的模组后注册的方块。
    pub fn block(self, name: &str) -> Self {
        self.block_state(name, &[])
    }

    /// 这个方块里属性对得上的状态（床只算 `part=head` 的）。
    pub fn block_state(mut self, name: &str, props: &[(&str, &str)]) -> Self {
        self.blocks.push((name.into(), props.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()));
        self
    }

    /// 放进类型标签 `tag`（完整 id，不带 `#`）。
    pub fn tag(mut self, tag: &str) -> Self {
        self.tags.push(tag.into());
        self
    }
}

/// 登记过的一种兴趣点（`Holder<PoiType>`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PoiKey(u16);

impl PoiKey {
    /// 注册失败时返回的键，查什么都查不到。
    pub const NONE: PoiKey = PoiKey(u16::MAX);
}

/// 登记过的全部兴趣点类型，存在事件总线的扩展槽里（[`Hooks::ext`]）。
#[derive(Default)]
pub struct PoiTypes {
    list: Vec<(Identifier, PoiType)>,
    /// 模组 jar 里的标签：名字 → 成员（可以是 `#` 开头的别的标签）。
    tags: BTreeMap<String, Vec<String>>,
    /// 方块状态 → 类型，注册表装好以后头一次用时建。
    states: OnceLock<Arc<States>>,
}

/// 方块状态 → 类型。
pub(crate) struct States(Vec<PoiKey>);

impl States {
    #[inline]
    pub(crate) fn of(&self, id: BlockId) -> Option<PoiKey> {
        self.0.get(id as usize).copied().filter(|k| *k != PoiKey::NONE)
    }
}

impl PoiTypes {
    pub(crate) fn add(&mut self, id: Identifier, ty: PoiType) -> Result<PoiKey, String> {
        if self.list.iter().any(|t| t.0 == id) {
            return Err(format!("兴趣点类型 {id}：已经登记过了"));
        }
        if self.list.len() >= PoiKey::NONE.0 as usize {
            return Err(format!("兴趣点类型 {id}：太多了"));
        }
        if ty.max_tickets > i32::MAX as u32 {
            return Err(format!("兴趣点类型 {id}：最多 {} 个位，写的是 {}", i32::MAX, ty.max_tickets));
        }
        self.list.push((id, ty));
        Ok(PoiKey(self.list.len() as u16 - 1))
    }

    pub(crate) fn add_tags(&mut self, tags: HashMap<String, Vec<String>>) {
        for (tag, values) in tags {
            self.tags.entry(tag).or_default().extend(values);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn get(&self, key: PoiKey) -> Option<&PoiType> {
        self.list.get(key.0 as usize).map(|t| &t.1)
    }

    pub fn id(&self, key: PoiKey) -> Option<Identifier> {
        self.list.get(key.0 as usize).map(|t| t.0)
    }

    /// 按完整 id 查。
    pub fn named(&self, id: &str) -> Option<PoiKey> {
        self.list.iter().position(|t| t.0.as_str() == id).map(|i| PoiKey(i as u16))
    }

    /// 标签 `tag`（完整 id，不带 `#`）里登记过的类型。每刻要问的先取出来存着。
    pub fn tagged(&self, tag: &str) -> Vec<PoiKey> {
        let mut out = Vec::new();
        self.collect(tag, &mut Vec::new(), &mut out);
        out.sort_unstable();
        out.dedup();
        out
    }

    fn collect(&self, tag: &str, seen: &mut Vec<String>, out: &mut Vec<PoiKey>) {
        // 标签互相套着的只走一遍
        if seen.iter().any(|s| s == tag) {
            return;
        }
        seen.push(tag.into());
        let vanilla = VANILLA_TAGS.iter().filter(|t| t.0 == tag).flat_map(|t| t.1);
        out.extend(vanilla.filter_map(|n| self.named(&format!("minecraft:{n}"))));
        out.extend(self.list.iter().enumerate().filter(|(_, t)| t.1.tags.iter().any(|t| t == tag)).map(|(i, _)| PoiKey(i as u16)));
        for v in self.tags.get(tag).into_iter().flatten() {
            match v.strip_prefix('#') {
                Some(t) => self.collect(t, seen, out),
                None => out.extend(self.named(v)),
            }
        }
    }

    /// 建"方块状态 → 类型"的表。没有的方块、一个状态属于两种类型（`PoiTypes.registerBlockStates`）时报错。
    pub(crate) fn resolve(&self, reg: &Registry) -> Result<States, String> {
        let mut states = vec![PoiKey::NONE; reg.states.len()];
        for (i, (id, ty)) in self.list.iter().enumerate() {
            for (name, props) in &ty.blocks {
                let Some(b) = reg.find(name) else { return Err(format!("兴趣点类型 {id}：没有方块 {name}")) };
                for s in b.base..b.base + b.count {
                    if !props.iter().all(|(k, v)| reg.is(s, k, v)) {
                        continue;
                    }
                    let slot = &mut states[s as usize];
                    if let Some(other) = self.id(*slot).filter(|o| o != id) {
                        return Err(format!("兴趣点类型 {id}：方块 {name} 的一个状态已经属于兴趣点类型 {other}，一个状态最多属于一种"));
                    }
                    *slot = PoiKey(i as u16);
                }
            }
        }
        Ok(States(states))
    }

    /// 装好的注册表对应的那张表；一种类型也没有时是 None。
    pub(crate) fn states(&self) -> Option<&Arc<States>> {
        (!self.is_empty()).then(|| {
            self.states.get_or_init(|| {
                Arc::new(self.resolve(world::blocks::reg()).unwrap_or_else(|e| {
                    // `hooks::build` 查过一遍；走到这里是装的注册表少了模组
                    world::log::warn(e);
                    States(Vec::new())
                }))
            })
        })
    }
}

impl Hooks {
    /// 登记过的兴趣点类型；没有模组登记时是 None。
    pub fn poi_types(&self) -> Option<&PoiTypes> {
        self.ext::<PoiTypes>().filter(|t| !t.is_empty())
    }
}

// ---------------- 记录 ----------------

/// 查的时候要哪些（`PoiManager.Occupancy`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occupancy {
    /// 还有空位。
    HasSpace,
    /// 有人占着。
    IsOccupied,
    Any,
}

/// 一个兴趣点（`PoiRecord`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoiRecord {
    pub pos: IVec3,
    pub ty: PoiKey,
    pub free_tickets: u32,
    max_tickets: u32,
}

impl PoiRecord {
    pub fn has_space(&self) -> bool {
        self.free_tickets > 0
    }

    pub fn is_occupied(&self) -> bool {
        self.free_tickets != self.max_tickets
    }

    fn fits(&self, o: Occupancy) -> bool {
        match o {
            Occupancy::HasSpace => self.has_space(),
            Occupancy::IsOccupied => self.is_occupied(),
            Occupancy::Any => true,
        }
    }
}

/// 存档里的一条（`PoiRecord.Packed`）：位置、类型全名、剩余占位数。
#[derive(Clone, Debug, PartialEq)]
pub struct PackedPoi {
    pub pos: IVec3,
    pub ty: String,
    pub free_tickets: i32,
}

/// 一列里的记录：键是 (y, z, x)，区段从下往上，同一区段里按位置排。
type Column = BTreeMap<(i32, i32, i32), PoiRecord>;

/// 世界里的全部兴趣点（`PoiManager`）。
#[derive(Default)]
pub struct PoiManager {
    hooks: Option<Arc<Hooks>>,
    /// 属于 `#minecraft:village` 的类型。
    village: Vec<PoiKey>,
    columns: HashMap<(i32, i32), Column>,
    /// 村庄中心的区段。
    centers: HashSet<IVec3>,
    /// 区段离最近的中心隔几个，见 [`Self::sections_to_village`]；是 7 的不记。
    levels: HashMap<IVec3, u8>,
}

fn chunk(p: IVec3) -> (i32, i32) {
    (p.x >> 4, p.z >> 4)
}

fn section(p: IVec3) -> IVec3 {
    p >> 4
}

/// 可能有方块的位置：世界边界最远三千万格，维度的高度在 -2032..2032 里（`DimensionType`）。存档里读来的先过它。
pub(super) fn sane(p: IVec3) -> bool {
    p.x.unsigned_abs() <= 30_000_000 && p.z.unsigned_abs() <= 30_000_000 && p.y.unsigned_abs() <= 2048
}

/// 距离实际传到几个区段：`DistanceTracker` 一共 7 级（0..=6），算出来是 6 的和没有的（7 夹成 6）一样，不写。
const REACH: i32 = MAX_VILLAGE_DISTANCE - 1;

/// 离 `c` 不超过 [`REACH`] 个区段的那一圈。
fn around(c: IVec3) -> impl Iterator<Item = IVec3> {
    let r = REACH;
    (-r..=r).flat_map(move |x| (-r..=r).flat_map(move |y| (-r..=r).map(move |z| c + IVec3::new(x, y, z))))
}

impl PoiManager {
    pub(crate) fn set_hooks(&mut self, hooks: &Arc<Hooks>) {
        self.village = hooks.poi_types().map_or_else(Vec::new, |t| t.tagged(VILLAGE));
        self.hooks = Some(hooks.clone());
    }

    /// 登记过的类型；没有时是 None。
    pub fn types(&self) -> Option<&PoiTypes> {
        self.hooks.as_ref()?.poi_types()
    }

    fn record(&self, p: IVec3) -> Option<&PoiRecord> {
        self.columns.get(&chunk(p))?.get(&(p.y, p.z, p.x))
    }

    fn record_mut(&mut self, p: IVec3) -> Option<&mut PoiRecord> {
        self.columns.get_mut(&chunk(p))?.get_mut(&(p.y, p.z, p.x))
    }

    /// 放一条没人占的。这一格已经是同一种类型时什么也不做（`PoiSection.add`）。
    pub fn add(&mut self, p: IVec3, ty: PoiKey) {
        let Some(max) = self.types().and_then(|t| t.get(ty)).map(|t| t.max_tickets) else { return };
        if self.record(p).is_some_and(|r| r.ty == ty) {
            return;
        }
        self.put(PoiRecord { pos: p, ty, free_tickets: max, max_tickets: max });
    }

    fn put(&mut self, r: PoiRecord) {
        self.columns.entry(chunk(r.pos)).or_default().insert((r.pos.y, r.pos.z, r.pos.x), r);
        self.changed(r.pos);
    }

    /// 去掉一条；没有时什么也不做。
    pub fn remove(&mut self, p: IVec3) {
        let c = chunk(p);
        let Some(col) = self.columns.get_mut(&c) else { return };
        if col.remove(&(p.y, p.z, p.x)).is_some() {
            if col.is_empty() {
                self.columns.remove(&c);
            }
            self.changed(p);
        }
    }

    /// 一格的方块变了（`ServerLevel.updatePOIOnBlockStateChange`）。
    pub(crate) fn block_changed(&mut self, p: IVec3, was: Option<PoiKey>, now: Option<PoiKey>) {
        if was.is_some() {
            self.remove(p);
        }
        if let Some(ty) = now {
            self.add(p, ty);
        }
    }

    /// 这一列的记录和方块对一遍（`checkConsistencyWithBlocks`）：还在的留着占位，没了的去掉，多出来的加上。
    pub(crate) fn check_consistency(&mut self, v: &impl View, c: (i32, i32)) {
        let Some(states) = self.types().and_then(PoiTypes::states).cloned() else { return };
        let found: BTreeMap<_, _> =
            v.blocks_in(c.0, c.1, &|id| states.of(id).is_some()).into_iter().filter_map(|(p, id)| Some(((p.y, p.z, p.x), (p, states.of(id)?)))).collect();
        let gone: Vec<IVec3> =
            self.columns.get(&c).into_iter().flatten().filter(|(k, r)| found.get(k).is_none_or(|f| f.1 != r.ty)).map(|(_, r)| r.pos).collect();
        for p in gone {
            self.remove(p);
        }
        for (p, ty) in found.into_values() {
            self.add(p, ty);
        }
    }

    // ---------------- 查 ----------------

    /// 离 `center` 不超过 `radius` 格的（`getInRange`），区块先 z 后 x，区段从下往上。
    pub fn in_range<'a>(&'a self, want: impl Fn(PoiKey) -> bool + 'a, center: IVec3, radius: i32, occupancy: Occupancy) -> impl Iterator<Item = &'a PoiRecord> + 'a {
        let n = radius.div_euclid(16) + 1;
        let (cx, cz) = chunk(center);
        let r2 = (radius as i64).pow(2);
        (cz - n..=cz + n)
            .flat_map(move |z| (cx - n..=cx + n).map(move |x| (x, z)))
            .filter_map(|c| self.columns.get(&c))
            .flat_map(|col| col.values())
            .filter(move |r| want(r.ty) && r.fits(occupancy) && far2(r.pos, center) <= r2)
    }

    /// `getCountInRange`。
    pub fn count_in_range(&self, want: impl Fn(PoiKey) -> bool, center: IVec3, radius: i32, occupancy: Occupancy) -> usize {
        self.in_range(want, center, radius, occupancy).count()
    }

    /// 先找到的那个（`find`）。
    pub fn find(&self, want: impl Fn(PoiKey) -> bool, filter: impl Fn(IVec3) -> bool, center: IVec3, radius: i32, occupancy: Occupancy) -> Option<IVec3> {
        self.in_range(want, center, radius, occupancy).map(|r| r.pos).find(|p| filter(*p))
    }

    /// 最近的（`findClosest`），一样近的取先找到的。
    pub fn find_closest(&self, want: impl Fn(PoiKey) -> bool, filter: impl Fn(IVec3) -> bool, center: IVec3, radius: i32, occupancy: Occupancy) -> Option<IVec3> {
        self.in_range(want, center, radius, occupancy).map(|r| r.pos).filter(|p| filter(*p)).min_by_key(|p| far2(*p, center))
    }

    /// 由近到远的全部（`findAllClosestFirstWithType`）。`filter` 按找到的先后问，每个问一次。
    pub fn find_all_closest_first(
        &self,
        want: impl Fn(PoiKey) -> bool,
        mut filter: impl FnMut(IVec3) -> bool,
        center: IVec3,
        radius: i32,
        occupancy: Occupancy,
    ) -> Vec<(PoiKey, IVec3)> {
        let mut l: Vec<_> = self.in_range(want, center, radius, occupancy).map(|r| (r.ty, r.pos)).filter(|r| filter(r.1)).collect();
        l.sort_by_key(|r| far2(r.1, center));
        l
    }

    /// 随便一个 `filter` 点头的（`getRandom`）：先把范围里的打乱，再取头一个。`rand(n)` 是 `random.nextInt(n)`。
    pub fn random(
        &self,
        want: impl Fn(PoiKey) -> bool,
        filter: impl Fn(IVec3) -> bool,
        occupancy: Occupancy,
        center: IVec3,
        radius: i32,
        mut rand: impl FnMut(i32) -> i32,
    ) -> Option<IVec3> {
        let mut l: Vec<IVec3> = self.in_range(want, center, radius, occupancy).map(|r| r.pos).collect();
        for i in (2..=l.len()).rev() {
            l.swap(i - 1, rand(i as i32) as usize);
        }
        l.into_iter().find(|p| filter(*p))
    }

    /// 占一个先找到的、有空位的（`take`），返回它的位置。
    pub fn take(&mut self, want: impl Fn(PoiKey) -> bool, filter: impl Fn(PoiKey, IVec3) -> bool, center: IVec3, radius: i32) -> Option<IVec3> {
        let p = self.in_range(want, center, radius, Occupancy::HasSpace).find(|r| filter(r.ty, r.pos))?.pos;
        self.record_mut(p)?.free_tickets -= 1;
        self.changed(p);
        Some(p)
    }

    /// 放开一个位（`release`）。那里没有兴趣点、或者本来就没人占时返回 false；原版没有兴趣点时抛异常，
    /// 调用的地方都先问过 [`Self::exists`]。
    pub fn release(&mut self, p: IVec3) -> bool {
        let Some(r) = self.record_mut(p).filter(|r| r.free_tickets < r.max_tickets) else { return false };
        r.free_tickets += 1;
        self.changed(p);
        true
    }

    /// 这一格有没有这样的兴趣点（`exists`）。
    pub fn exists(&self, p: IVec3, want: impl Fn(PoiKey) -> bool) -> bool {
        self.type_at(p).is_some_and(want)
    }

    /// 这一格是哪种（`getType`）。
    pub fn type_at(&self, p: IVec3) -> Option<PoiKey> {
        self.record(p).map(|r| r.ty)
    }

    /// 这一格还有几个空位（`getFreeTickets`），没有兴趣点时是 0。
    pub fn free_tickets(&self, p: IVec3) -> u32 {
        self.record(p).map_or(0, |r| r.free_tickets)
    }

    // ---------------- 村庄 ----------------

    /// `p` 所在的区段离最近的村庄中心几个区段（`sectionsToVillage`）：0 到 5；再远是 7，这次进世界以后曾经在 5 以内的是 6。
    pub fn sections_to_village(&self, p: IVec3) -> i32 {
        self.section_level(section(p))
    }

    /// 同上，给的是区段坐标。
    pub fn section_level(&self, s: IVec3) -> i32 {
        self.levels.get(&s).map_or(MAX_VILLAGE_DISTANCE + 1, |l| *l as i32)
    }

    /// 属于 `#minecraft:village` 的类型，不用每次按名字找。
    pub fn village_types(&self) -> &[PoiKey] {
        &self.village
    }

    /// 在不在村庄里（`ServerLevel.isVillage`）。
    pub fn is_village(&self, p: IVec3) -> bool {
        self.is_close_to_village(p, 1)
    }

    /// `ServerLevel.isCloseToVillage`。
    pub fn is_close_to_village(&self, p: IVec3, sections: i32) -> bool {
        sections <= MAX_VILLAGE_DISTANCE && self.sections_to_village(p) <= sections
    }

    /// `p` 那一格的记录变了：它的区段是不是中心也变了的话，重算周围的距离。
    fn changed(&mut self, p: IVec3) {
        let s = section(p);
        let center = self.columns.get(&chunk(p)).is_some_and(|c| {
            let y = s.y * 16;
            c.range((y, i32::MIN, i32::MIN)..(y + 16, i32::MIN, i32::MIN)).any(|(_, r)| r.is_occupied() && self.village.contains(&r.ty))
        });
        if center {
            if self.centers.insert(s) {
                for n in around(s) {
                    let d = (n - s).abs().max_element() as u8;
                    self.levels.entry(n).and_modify(|l| *l = d.min(*l)).or_insert(d);
                }
            }
        } else if self.centers.remove(&s) {
            let near: Vec<IVec3> = self.centers.iter().copied().filter(|c| (*c - s).abs().max_element() <= 2 * REACH).collect();
            for n in around(s) {
                let d = near.iter().map(|c| (n - *c).abs().max_element()).min().filter(|d| *d <= REACH);
                // 曾经在圈里的，原版留下 6，不是忘掉（`DynamicGraphMinFixedPoint.runUpdates` 的 `setLevel(node, levelCount - 1)`）
                self.levels.insert(n, d.unwrap_or(MAX_VILLAGE_DISTANCE) as u8);
            }
        }
    }

    // ---------------- 存档 ----------------

    /// 存档用，按位置排好。
    pub fn pack(&self) -> Vec<PackedPoi> {
        let Some(types) = self.types() else { return Vec::new() };
        let mut l: Vec<_> = self
            .columns
            .values()
            .flat_map(|c| c.values())
            .filter_map(|r| Some(PackedPoi { pos: r.pos, ty: types.id(r.ty)?.as_str().into(), free_tickets: r.free_tickets as i32 }))
            .collect();
        l.sort_unstable_by_key(|r| r.pos.to_array());
        l
    }

    /// 读档。认不得的类型每种写一条警告后跳过；位置不可能有方块的跳过；剩余占位数超出范围的收回到范围里。
    pub fn unpack(&mut self, list: impl IntoIterator<Item = PackedPoi>) {
        let mut gone: BTreeMap<String, u32> = BTreeMap::new();
        for r in list.into_iter().filter(|r| sane(r.pos)) {
            let known = self.types().and_then(|t| t.named(&r.ty).and_then(|k| Some((k, t.get(k)?.max_tickets))));
            match known {
                Some((ty, max)) => self.put(PoiRecord { pos: r.pos, ty, free_tickets: r.free_tickets.clamp(0, max as i32) as u32, max_tickets: max }),
                None => *gone.entry(r.ty).or_default() += 1,
            }
        }
        for (ty, n) in gone {
            world::log::warn(format!("存档里有 {n} 个类型是 {ty} 的兴趣点，这种类型没有登记（模组卸掉了？），丢掉"));
        }
    }
}

/// 两格中心的距离平方（`Vec3i.distSqr`）。
fn far2(a: IVec3, b: IVec3) -> i64 {
    (a - b).as_i64vec3().length_squared()
}
