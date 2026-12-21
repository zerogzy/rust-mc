//! 物品分拣器、流体分拣器（SorterBlockEntity / FluidSorterBlockEntity）。
//!
//! 六面各 8 个过滤格，顺序照原版 Direction（下上北南西东，`ORIG`）：格子号 = 面 × 8 + i。
//! 物品分拣器：items[0..48] = 过滤物品（幽灵格），names[0..48] = 选的标签（"modid:<模组>" = 按模组），
//! v[面] = 过滤设置（1 按标签、2 比较组件、4 不管耐久）。
//! 东西从哪面进来，就往别的面送：有过滤格认得它的面优先（随机挑），没有就送没设过滤的面。
//! 漏斗从分拣器抽：从别的面的箱子里抽能同时过两面过滤（concatFilters）的。
//! 流体分拣器：tanks[0..48] = 过滤流体（量 1），v[面] = 1 表示这面“不比组件”（原版默认比）。

use super::fluid::{Fs, Tank};
use super::{Tk, tk};
use crate::item::{Slot, Stack};
use crate::place::{DOWN, E, Edits, N, S, UP, W, vec};
use glam::IVec3;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use world::BlockId;
use world::blocks::{opposite, reg};

pub const FILTERS: usize = 48;
/// 原版 Direction.values() 的顺序 → 咱们的方向。
pub const ORIG: [usize; 6] = [DOWN, UP, N, S, W, E];
pub const TAGS: i32 = 1;
pub const COMPONENTS: i32 = 2;
pub const IGNORE_DAMAGE: i32 = 4;

thread_local! {
    /// 正在转手的分拣器（routed / usedRouters），免得两个分拣器互相送个没完。
    static ROUTED: RefCell<Option<HashSet<IVec3>>> = const { RefCell::new(None) };
}

/// 进 routed：返回是不是最外面那一层；已经在里面了返回 None。
fn start(p: IVec3) -> Option<bool> {
    ROUTED.with(|r| {
        let mut r = r.borrow_mut();
        if r.as_ref().is_some_and(|s| s.contains(&p)) {
            return None;
        }
        let first = r.is_none();
        r.get_or_insert_with(HashSet::new).insert(p);
        Some(first)
    })
}

fn end(first: bool) {
    if first {
        ROUTED.with(|r| *r.borrow_mut() = None);
    }
}

/// 物品是哪个模组的（Utils.getModIdForItemStack）：科技物品按创造页签，别的按来源。
pub fn mod_of(id: BlockId) -> &'static str {
    static TECH: LazyLock<HashMap<BlockId, &'static str>> = LazyLock::new(|| {
        let r = reg();
        let base = world::food::FIRST_TAB + world::food::own_tab_count();
        let mut m = HashMap::new();
        for (k, t) in world::tech::tabs().iter().enumerate() {
            let ns = t.0.split(':').next().unwrap_or("");
            for &i in r.tabs.get(base + k).map_or(&[][..], |v| &v[..]) {
                m.entry(r.items[i as usize].id).or_insert(ns);
            }
        }
        m
    });
    TECH.get(&id).copied().unwrap_or_else(|| crate::backpack::origin(id))
}

/// FilterTag.getAvailableForItem：物品的标签（c: 的在前，再按名字）+ 它的模组。
pub fn tags_for(id: BlockId) -> Vec<String> {
    let mut t: Vec<String> = crate::backpack::item_tags(id).into_iter().map(|s| if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }).collect();
    t.sort_by(|a, b| (!a.starts_with("c:"), a).cmp(&(!b.starts_with("c:"), b)));
    t.push(format!("modid:{}", mod_of(id)));
    t
}

/// FilterTag.test
fn tag_test(tag: &str, s: &Stack) -> bool {
    if let Some(m) = tag.strip_prefix("modid:") {
        return mod_of(s.id) == m;
    }
    let key = tag.strip_prefix("minecraft:").unwrap_or(tag);
    crate::rules::rules().tag(key).contains(&s.id)
}

/// FilterConfig.compareStackToFilterstack
fn compare(cfg: i32, s: &Stack, f: &Stack, tag: Option<&str>) -> bool {
    if cfg & TAGS != 0 && let Some(t) = tag {
        if !tag_test(t, s) {
            return false;
        }
    } else if s.id != f.id {
        return false;
    }
    let damageable = |x: &Stack| x.durability() > 0;
    if cfg & IGNORE_DAMAGE == 0 && (damageable(s) || damageable(f)) && s.damage != f.damage {
        return false;
    }
    if cfg & COMPONENTS != 0 && (s.tag != f.tag || s.title != f.title) {
        return false;
    }
    true
}

impl Edits<'_> {
    fn sorter_filters(&self, p: IVec3, o: usize) -> Vec<(Stack, Option<String>)> {
        let Some(be) = self.lv.entities.get(&p) else { return Vec::new() };
        let names = be.tech.as_ref().map_or(&[][..], |t| &t.names[..]);
        (0..8)
            .filter_map(|i| {
                let k = o * 8 + i;
                let s = be.items.get(k).copied().flatten()?;
                Some((s, names.get(k).filter(|n| !n.is_empty()).cloned()))
            })
            .collect()
    }

    fn sorter_cfg(&self, p: IVec3, o: usize) -> i32 {
        self.tech_ref(p).map_or(0, |t| t.v[o])
    }

    /// checkStackAgainstFilter：0 不行、1 过滤认得、2 这面没设过滤。
    fn sorter_check(&self, p: IVec3, s: &Stack, o: usize) -> u8 {
        let f = self.sorter_filters(p, o);
        if f.is_empty() {
            return 2;
        }
        let cfg = self.sorter_cfg(p, o);
        if f.iter().any(|(x, t)| compare(cfg, s, x, t.as_deref())) { 1 } else { 0 }
    }

    /// routeItem：从 `input` 面进来的东西送出去，返回剩下的。
    pub(crate) fn sorter_route(&mut self, p: IVec3, input: usize, s: Stack) -> Slot {
        let Some(first) = start(p) else { return Some(s) };
        let (mut filtered, mut unfiltered) = (Vec::new(), Vec::new());
        for (o, &d) in ORIG.iter().enumerate() {
            if d == input {
                continue;
            }
            match self.sorter_check(p, &s, o) {
                1 => filtered.push(d),
                2 => unfiltered.push(d),
                _ => {}
            }
        }
        let sides = if filtered.is_empty() { unfiltered } else { filtered };
        let left = self.sorter_insert(p, Some(s), sides);
        end(first);
        left
    }

    /// doInsert：随机挑一面塞，塞不完再挑别的。
    fn sorter_insert(&mut self, p: IVec3, mut s: Slot, mut sides: Vec<usize>) -> Slot {
        while !sides.is_empty() {
            let Some(cur) = s else { break };
            let k = self.lv.random() as usize % sides.len();
            let d = sides.swap_remove(k);
            let q = p + vec(d);
            if self.is_container(q) {
                s = self.put_into(q, opposite(d), cur);
            }
        }
        s
    }

    /// concatFilters：两面的过滤都得过。
    fn sorter_both(&self, p: IVec3, from: usize, to: usize, s: &Stack) -> bool {
        let (ff, ft) = (self.sorter_filters(p, from), self.sorter_filters(p, to));
        let (cf, ct) = (self.sorter_cfg(p, from), self.sorter_cfg(p, to));
        match (ff.is_empty(), ft.is_empty()) {
            (true, true) => true,
            (false, true) => ff.iter().any(|(x, t)| compare(cf, s, x, t.as_deref())),
            (true, false) => ft.iter().any(|(x, t)| compare(ct, s, x, t.as_deref())),
            (false, false) => ff.iter().any(|(a, ta)| {
                ft.iter().any(|(b, tb)| compare(cf, b, a, ta.as_deref()) && compare(cf, s, a, ta.as_deref()) && compare(ct, s, b, tb.as_deref()))
            }),
        }
    }

    /// pullItem：漏斗从 `out` 面抽一个。`take` = false 只看看。
    pub(crate) fn sorter_pull(&mut self, p: IVec3, out: usize, take: bool) -> Option<Stack> {
        let first = start(p)?;
        let oi = ORIG.iter().position(|&d| d == out).unwrap_or(0);
        let mut got = None;
        'sides: for (o, &d) in ORIG.iter().enumerate() {
            if d == out {
                continue;
            }
            let q = p + vec(d);
            if !self.is_container(q) || tk(self.get(q)) == Tk::Sorter {
                continue;
            }
            for (c, i) in self.ports(q, opposite(d)) {
                let Some(s) = self.lv.entities.get(&c).and_then(|b| b.items.get(i).copied().flatten()) else { continue };
                if self.sorter_both(p, o, oi, &s) {
                    if take {
                        self.entity(c).items[i] = s.with(s.count - 1);
                        self.inventory_changed(c);
                    }
                    got = Some(Stack { count: 1, ..s });
                    break 'sides;
                }
            }
        }
        end(first);
        got
    }

    /// 界面：改一面的过滤设置。
    pub fn sorter_set_cfg(&mut self, p: IVec3, o: usize, bits: i32) {
        if o < 6 && matches!(tk(self.get(p)), Tk::Sorter | Tk::FluidSorter) {
            self.tech(p).v[o] = bits;
            self.lv.mark(p);
        }
    }

    /// 界面：滚轮选过滤格的标签。
    pub fn sorter_set_tag(&mut self, p: IVec3, slot: usize, tag: &str) {
        if slot < FILTERS && tk(self.get(p)) == Tk::Sorter {
            let t = self.tech(p);
            t.names.resize(FILTERS, String::new());
            t.names[slot] = tag.to_string();
            self.lv.mark(p);
        }
    }

    // ---------------- 流体分拣器 ----------------

    fn fsorter_filter(&self, p: IVec3, k: usize) -> u16 {
        self.tech_ref(p).and_then(|t| t.tanks.get(k)).map_or(0, |t| t.fluid)
    }

    /// SorterFluidHandler.fill → routeFluid
    pub(crate) fn fsorter_fill(&mut self, p: IVec3, input: usize, f: Fs, exec: bool) -> i32 {
        if f.is_empty() {
            return 0;
        }
        let Some(first) = start(p) else { return 0 };
        let (mut filtered, mut unfiltered) = (Vec::new(), Vec::new());
        for (o, &d) in ORIG.iter().enumerate() {
            if d == input {
                continue;
            }
            let fl: Vec<u16> = (0..8).map(|i| self.fsorter_filter(p, o * 8 + i)).filter(|&x| x != 0).collect();
            if fl.contains(&f.fluid) {
                filtered.push(d);
            } else if fl.is_empty() {
                unfiltered.push(d);
            }
        }
        let empty = filtered.is_empty();
        let mut ret = self.fsorter_insert(p, f, filtered, exec);
        if empty {
            ret += self.fsorter_insert(p, f, unfiltered, exec);
        }
        end(first);
        ret
    }

    fn fsorter_insert(&mut self, p: IVec3, f: Fs, mut sides: Vec<usize>, exec: bool) -> i32 {
        let mut avail = f;
        let mut ret = 0;
        while !sides.is_empty() && avail.amount > 0 {
            let k = self.lv.random() as usize % sides.len();
            let d = sides.swap_remove(k);
            let q = p + vec(d);
            if self.fluid_cap(q, opposite(d)) {
                let n = self.fluid_fill(q, opposite(d), avail, exec);
                avail.amount -= n;
                ret += n;
            }
        }
        ret
    }

    /// 界面：设一个过滤格（拿着装流体的桶点 = 那种流体，别的 = 清掉）。
    pub fn fsorter_set(&mut self, p: IVec3, o: usize, i: usize, fluid: u16) {
        if o >= 6 || i >= 8 || tk(self.get(p)) != Tk::FluidSorter {
            return;
        }
        let t = self.tech(p);
        t.tanks.resize(FILTERS, Tank::default());
        t.tanks[o * 8 + i] = Tank { fluid, amount: (fluid != 0) as i32 };
        self.lv.mark(p);
    }

    /// getBlockEntityDrop：过滤设置跟着走。
    pub(crate) fn sorter_drop(&mut self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        let s = Stack::named(reg().block(id).name, 1)?;
        let be = self.lv.entities.get(&p);
        let t = be.and_then(|b| b.tech.as_deref());
        let data = super::ItemData::Sorter {
            cfg: std::array::from_fn(|o| t.map_or(0, |t| t.v[o])),
            items: (0..FILTERS).map(|k| be.and_then(|b| b.items.get(k).copied().flatten()).map(|x| crate::item::name(x.id).to_string()).unwrap_or_default()).collect(),
            names: t.map_or_else(Vec::new, |t| t.names.clone()),
            fluids: t.map_or_else(Vec::new, |t| t.tanks.iter().map(|x| super::fluid::fluid_name(x.fluid).to_string()).collect()),
        };
        let empty = data == super::ItemData::Sorter { cfg: [0; 6], items: vec![String::new(); FILTERS], names: Vec::new(), fluids: Vec::new() };
        Some(vec![if empty { s } else { Stack { tag: super::data_tag(&data), ..s } }])
    }

    /// onBEPlaced
    pub(crate) fn sorter_placed(&mut self, p: IVec3, item: Stack) {
        let Some(super::ItemData::Sorter { cfg, items, names, fluids }) = super::item_data(item.tag) else { return };
        let (cfg, items, names, fluids) = (*cfg, items.clone(), names.clone(), fluids.clone());
        let be = self.entity(p);
        be.items.resize(be.items.len().max(FILTERS), None);
        for (k, n) in items.iter().enumerate().take(FILTERS) {
            be.items[k] = if n.is_empty() { None } else { Stack::named(n, 1) };
        }
        let t = self.tech(p);
        t.v[..6].copy_from_slice(&cfg);
        t.names = names;
        t.tanks = fluids.iter().map(|n| Tank { fluid: super::fluid::fluid(n), amount: (!n.is_empty()) as i32 }).collect();
    }
}
