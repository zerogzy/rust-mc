//! 配方书摆料、铁砧修东西的算法。

use sim::item::{Slot, Stack};
use sim::rules::{Ids, Recipe, rules};
use std::collections::HashMap;
use std::sync::LazyLock;
use world::BlockId;

/// 能当原料的：没用过、没起名、没装东西的（StackedContents.accountSimpleStack）。
pub fn plain(s: &Stack) -> bool {
    s.damage == 0 && s.tag == 0 && s.title.is_empty()
}

/// 每种原料都拿 n 个，够不够；够的话返回每格用哪种（空格子是 None）。
pub fn assign(key: &[Ids], have: &HashMap<BlockId, u32>, n: u32) -> Option<Vec<Option<BlockId>>> {
    fn find(i: usize, key: &[Ids], cap: &HashMap<BlockId, u32>, used: &mut HashMap<BlockId, Vec<usize>>, seen: &mut Vec<BlockId>) -> bool {
        for &id in key[i].iter() {
            let c = cap.get(&id).copied().unwrap_or(0) as usize;
            if c == 0 || seen.contains(&id) {
                continue;
            }
            seen.push(id);
            if used.entry(id).or_default().len() < c {
                used.get_mut(&id).unwrap().push(i);
                return true;
            }
            for k in 0..c {
                let other = used[&id][k];
                if find(other, key, cap, used, seen) {
                    used.get_mut(&id).unwrap()[k] = i;
                    return true;
                }
            }
        }
        false
    }
    let cap: HashMap<BlockId, u32> = have.iter().map(|(&k, &v)| (k, v / n.max(1))).collect();
    let mut used = HashMap::new();
    for i in (0..key.len()).filter(|&i| !key[i].is_empty()) {
        if !find(i, key, &cap, &mut used, &mut Vec::new()) {
            return None;
        }
    }
    let mut out = vec![None; key.len()];
    for (id, l) in used {
        l.into_iter().for_each(|i| out[i] = Some(id));
    }
    Some(out)
}

/// 最多能摆几份（到 64）。
pub fn biggest(key: &[Ids], have: &HashMap<BlockId, u32>) -> u32 {
    let (mut lo, mut hi) = (0, 64);
    while lo < hi {
        let m = (lo + hi + 1) / 2;
        if assign(key, have, m).is_some() { lo = m } else { hi = m - 1 }
    }
    lo
}

/// 配方在 gw × gh 的格子里怎么摆：(格子, 第几个原料)。照 PlaceRecipeHelper。
pub fn spots(r: &Recipe, gw: usize, gh: usize) -> Vec<(usize, usize)> {
    let (rw, rh) = if r.w > 0 { (r.w, r.h) } else { (gw, gh) };
    let start = |g: usize, r: usize| if (r as f32) < g as f32 / 2.0 { ((g - r) as f32 / 2.0).floor() as usize } else { 0 };
    let (x0, y0) = (start(gw, rw), start(gh, rh));
    (0..r.key.len()).filter(|&i| !r.key[i].is_empty()).map(|i| ((y0 + i / rw) * gw + x0 + i % rw, i)).collect()
}

/// 一共有多少能用的原料。
pub fn stock<'a>(slots: impl Iterator<Item = &'a Slot>) -> HashMap<BlockId, u32> {
    let mut have = HashMap::new();
    for s in slots.flatten().filter(|s| plain(s)) {
        *have.entry(s.id).or_insert(0) += s.count as u32;
    }
    have
}

pub use sim::anvil::{forge, materials};

/// 结果跟着原料变的那些（rules.rs 的 special）：烟花、烟火之星、复制和放大地图。结果直接拿合成规则算。
pub static SPECIAL: LazyLock<Vec<(Recipe, Vec<Stack>)>> = LazyLock::new(|| {
    let r = rules();
    let dyes = r.tag("dyes").to_vec();
    let one = |n: &str| Stack::named(n, 1).map(|s| vec![s]).unwrap_or_default();
    let dye: Vec<Stack> = dyes.iter().map(|&i| Stack::new(i, 1)).collect();
    let craft = |l: &[Vec<Stack>], w: usize| -> Vec<Stack> {
        let n = l.iter().map(Vec::len).max().unwrap_or(0);
        let at = |k: usize| -> Vec<Slot> { l.iter().map(|s| s.get(k % s.len().max(1)).cloned()).chain(std::iter::repeat(None)).take(w * w).collect() };
        (0..n).filter_map(|k| r.craft(&at(k), w)).collect()
    };
    let (powder, paper) = (one("gunpowder"), one("paper"));
    let mut all: Vec<(Vec<Vec<Stack>>, usize)> = (1..=3).map(|n| ([vec![paper.clone()], vec![powder.clone(); n]].concat(), 3)).collect();
    let star = craft(&[powder.clone(), dye.clone()], 3);
    all.push((vec![powder.clone(), dye.clone()], 3));
    // 游戏里没有的料不列
    for n in ["fire_charge", "gold_nugget", "creeper_head", "feather", "diamond", "glowstone_dust"].map(one).into_iter().filter(|s| !s.is_empty()) {
        all.push((vec![powder.clone(), dye.clone(), n], 3));
    }
    all.push((vec![star.clone(), dye], 3));
    all.push((vec![paper.clone(), powder, star], 3));
    let map: Vec<Stack> = one("filled_map").into_iter().map(|s| Stack { tag: 1, ..s }).collect();
    all.push((vec![map.clone(), one("map")], 3));
    let mut ring = vec![paper; 9];
    ring[4] = map;
    all.push((ring, 3));
    all.into_iter()
        .filter_map(|(l, w)| {
            let mut out = craft(&l, w);
            if out.first()?.name() == "filled_map" {
                out.iter_mut().for_each(|s| s.tag = 0);
            }
            let ids = |s: &Vec<Stack>| {
                let mut v: Vec<BlockId> = s.iter().map(|s| s.id).collect();
                v.dedup();
                v.into()
            };
            let key: Vec<Ids> = l.iter().map(ids).collect();
            let (w, h) = if key.len() == 9 { (3, 3) } else { (0, 0) };
            Some((Recipe { w, h, key, out: out[0].clone(), cook: 0, page: String::new(), group: String::new(), station: None }, out))
        })
        .collect()
});

/// 配方的编号：配方书里第几个，后面接着 [`SPECIAL`]。
pub fn by_id(id: u32) -> Option<&'static Recipe> {
    lookup(&rules().book, id)
}

pub fn lookup(book: &[Recipe], id: u32) -> Option<&Recipe> {
    let k = id as usize;
    book.get(k).or_else(|| SPECIAL.get(k - book.len()).map(|s| &s.0))
}

pub fn id_of(r: &'static Recipe) -> Option<u32> {
    let book = &rules().book;
    let at = book.iter().position(|b| std::ptr::eq(b, r)).or_else(|| SPECIAL.iter().position(|s| std::ptr::eq(&s.0, r)).map(|k| book.len() + k))?;
    u32::try_from(at).ok()
}
