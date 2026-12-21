//! 装配机（AssemblerLogic + CrafterPatternInventory + DefaultAssemblerAdapter）。
//! 格子：0..18 缓冲、18..21 三个配方的产物、21..48 三个配方各 9 格（幽灵格，只记样子）。
//! 配方的产物（pattern.inv[9]）不存，用到时按 9 格现合。罐 3 × 8000，电 32000。
//! tech.v[0] = 在干活（shouldPlaySound），v[1] = recursiveIngredients，v[7] = 红石反相。

use super::fluid::{self, Fs, Tank};
use super::machine::Mb;
use crate::item::Stack;
use crate::place::Edits;
use crate::rules::{Ids, rules};
use glam::IVec3;
use world::BlockId;

pub const SLOTS: usize = 48;
pub const PATTERNS: usize = 3;
pub const PATTERN0: usize = 21;
pub const TANK: i32 = 8000;
pub const ENERGY: i64 = 32000;
/// IEServerConfig.MACHINES.assembler_consumption。
pub const CONSUME: i32 = 80;
/// 物品口 (1,1,2) BACK、液体口 (1,0,2) BACK、电口 (1,2,1)。
pub const ITEM_INPUT: (IVec3, IVec3) = (IVec3::new(1, 1, 2), IVec3::Z);
pub const FLUID_INPUT: (IVec3, IVec3) = (IVec3::new(1, 0, 2), IVec3::Z);
/// 往 (1,1,-1) 那一格的 FRONT 面送。
pub const OUTPUT: (IVec3, IVec3) = (IVec3::new(1, 1, -1), IVec3::NEG_Z);

/// RecipeQuery：物品（IngredientRecipeQuery / ItemStackRecipeQuery，都是 1 个）或 1000mB 液体（FluidStackRecipeQuery）。
enum Query {
    Items(Ids),
    Fluid(u16),
}

impl Query {
    fn matches(&self, s: &Stack) -> bool {
        match self {
            Query::Items(i) => i.contains(&s.id),
            Query::Fluid(f) => fluid::bucket_fluid(s.id) == Some(*f),
        }
    }
}

/// 配方第 p 个的 9 格。
fn grid(items: &[Option<Stack>], p: usize) -> Vec<Option<Stack>> {
    (0..9).map(|j| items.get(PATTERN0 + p * 9 + j).copied().flatten()).collect()
}

/// getQueries：每格一条；格子要的是“装着液体、合完剩空桶”的桶，就改成要液体。
/// 返回产物和每条（要什么、合完这格剩下什么）。
fn queries(g: &[Option<Stack>]) -> Option<(Stack, Vec<(Query, Option<Stack>)>)> {
    let (out, q) = rules().craft_match(g, 3)?;
    let mut qs = Vec::new();
    for (i, k) in q.into_iter().enumerate() {
        let Some(k) = k else { continue };
        let rem = g[i].and_then(|s| rules().remainder(s.id));
        let bucket = rem.filter(|r| r.name() == "bucket").and_then(|_| k.iter().find_map(|&id| fluid::bucket_fluid(id)));
        qs.push((bucket.map_or(Query::Items(k), Query::Fluid), rem));
    }
    Some((out, qs))
}

impl Edits<'_> {
    pub(crate) fn assembler_tick(&mut self, m: IVec3, id: BlockId) {
        let k = Mb::Assembler;
        let on = self.mb_rs_enabled(m, id, k.rs_ports());
        let was = self.tech(m).v[0] != 0;
        if !on && was {
            self.tech(m).v[0] = 0;
            self.lv.mark(m);
        }
        if self.lv.time % 16 != 0 || !on {
            return;
        }
        let outs = self.assembler_craft(m);
        for (p, results) in &outs {
            for (i, &r) in results.iter().enumerate() {
                self.assembler_output(m, id, r, *p, i == 0);
            }
        }
        for i in 0..PATTERNS {
            let Some(s) = self.lv.entities[&m].items[18 + i] else { continue };
            if !self.assembler_ingredient(m, &s, i) {
                let left = self.assembler_push(m, id, s);
                self.entity(m).items[18 + i] = left;
            }
        }
        let play = !outs.is_empty();
        if was != play {
            self.tech(m).v[0] = play as i32;
            self.lv.mark(m);
        }
    }

    /// craftRecipes：三个配方挨个合；前面合出来还没放的也能给后面用。
    fn assembler_craft(&mut self, m: IVec3) -> Vec<(usize, Vec<Stack>)> {
        let mut buffer: Vec<(usize, Vec<Stack>)> = Vec::new();
        for p in 0..PATTERNS {
            let g = grid(&self.lv.entities[&m].items, p);
            let Some((out, qs)) = queries(&g) else { continue };
            if !self.assembler_fits(m, 18 + p, &out) {
                continue;
            }
            // 先试（拷一份），够了再扣电、真扣
            let mut items = self.lv.entities[&m].items.clone();
            let mut buf = buffer.clone();
            let mut tanks = self.tech(m).tanks.clone();
            if consume(&qs, &mut buf, &mut items[..21], &mut tanks).is_none() {
                continue;
            }
            if self.mb_extract(m, CONSUME, false) != CONSUME {
                continue;
            }
            let mut items = self.lv.entities[&m].items.clone();
            let mut tanks = self.tech(m).tanks.clone();
            let tank_fed = consume(&qs, &mut buffer, &mut items[..21], &mut tanks).unwrap_or_default();
            self.entity(m).items = items;
            self.tech(m).tanks = tanks;
            // getRemainingItems：罐里出的液体不留空桶
            let mut list = vec![out];
            list.extend(qs.iter().zip(&tank_fed).filter(|(_, fed)| !**fed).filter_map(|((_, r), _)| *r));
            buffer.push((p, list));
            self.lv.mark(m);
        }
        buffer.iter_mut().for_each(|(_, l)| l.retain(|s| s.count > 0));
        buffer
    }

    /// canInsertOnto。
    fn assembler_fits(&self, m: IVec3, slot: usize, s: &Stack) -> bool {
        match self.lv.entities[&m].items[slot] {
            None => true,
            Some(e) => e.same(s) && e.count as u32 + s.count as u32 <= e.max() as u32,
        }
    }

    /// isRecipeIngredient：这个配方（开了递归就是所有配方）往后的配方格里有没有它。
    fn assembler_ingredient(&self, m: IVec3, s: &Stack, slot: usize) -> bool {
        let items = &self.lv.entities[&m].items;
        let from = if self.tech_ref(m).is_some_and(|t| t.v[1] != 0) { 0 } else { slot };
        (from..PATTERNS).any(|p| grid(items, p).iter().flatten().any(|g| g.id == s.id))
    }

    /// Utils.insertStackIntoInventory(output)：往出口那一格的容器里放，返回放不下的。
    fn assembler_push(&mut self, m: IVec3, id: BlockId, s: Stack) -> Option<Stack> {
        let (Some(q), Some(side)) = (self.mb_abs(m, id, OUTPUT.0), self.mb_dir(m, id, OUTPUT.1)) else { return Some(s) };
        if !self.is_container(q) {
            return Some(s);
        }
        self.put_into(q, side, s)
    }

    /// outputStack：不是后面配方的原料就先往外送；送不完的主产物放回产物格，别的找格子放。
    fn assembler_output(&mut self, m: IVec3, id: BlockId, s: Stack, p: usize, main: bool) {
        let mut s = s;
        if !self.assembler_ingredient(m, &s, p) {
            match self.assembler_push(m, id, s) {
                None => return,
                Some(l) => s = l,
            }
        }
        let put = |e: &mut Edits, i: usize, s: Stack| -> bool {
            if !e.assembler_fits(m, i, &s) {
                return false;
            }
            let x = &mut e.entity(m).items[i];
            *x = Some(x.map_or(s, |c| Stack { count: c.count + s.count, ..c }));
            true
        };
        if main {
            put(self, 18 + p, s);
            return;
        }
        if (0..21).any(|i| put(self, i, s)) {
            return;
        }
        // 原版这里把同一份放进每个空格（复制物品），这里只放第一个空格
        if let Some(i) = (0..21).find(|&i| self.lv.entities[&m].items[i].is_none()) {
            self.entity(m).items[i] = Some(s);
        }
    }

    /// 液体口（ArrayFluidHandler：只灌不抽；先找同样液体的罐，没有就第一个灌得进的）。
    pub(crate) fn assembler_fill(&mut self, m: IVec3, f: Fs, exec: bool) -> i32 {
        let t = self.tech(m);
        let got = match t.tanks.iter().position(|k| !k.is_empty() && k.fluid == f.fluid) {
            Some(i) => t.tanks[i].fill(f, TANK, exec),
            None => {
                let mut got = 0;
                for k in t.tanks.iter_mut() {
                    got = k.fill(f, TANK, exec);
                    if got > 0 {
                        break;
                    }
                }
                got
            }
        };
        if exec && got > 0 {
            self.lv.mark(m);
        }
        got
    }

    /// 界面上的按钮：清掉第 i 个配方（0..3）/ 切换递归（3）。
    pub fn assembler_button(&mut self, m: IVec3, b: usize) {
        if !self.lv.entities.contains_key(&m) {
            return;
        }
        self.mb_prepare(m, Mb::Assembler);
        if b < PATTERNS {
            for j in 0..9 {
                self.entity(m).items[PATTERN0 + b * 9 + j] = None;
            }
        } else {
            self.tech(m).v[1] ^= 1;
        }
        self.lv.mark(m);
    }
}

/// 配方的产物（界面画灰色的那个用）。
pub fn pattern_output(items: &[Option<Stack>], p: usize) -> Option<Stack> {
    rules().craft(&grid(items, p), 3)
}

/// consumeIngredients：液体先从罐里扣，不够就当成要 1 个装着它的桶；物品从前面合出来的、缓冲格、产物格里拿。
/// 够了返回每条是不是罐里出的（RecipeInputSources.providedByNonItem）。
fn consume(qs: &[(Query, Option<Stack>)], buffer: &mut [(usize, Vec<Stack>)], items: &mut [Option<Stack>], tanks: &mut [Tank]) -> Option<Vec<bool>> {
    let mut fed = vec![false; qs.len()];
    for (n, (q, _)) in qs.iter().enumerate() {
        if let Query::Fluid(f) = q
            && let Some(t) = tanks.iter_mut().find(|t| !t.is_empty() && t.fluid == *f && t.amount >= 1000)
        {
            t.drain(1000, true);
            fed[n] = true;
            continue;
        }
        let mut need = 1u8;
        for s in buffer.iter_mut().flat_map(|(_, l)| l.iter_mut()) {
            if need > 0 && s.count > 0 && q.matches(s) {
                let take = need.min(s.count);
                s.count -= take;
                need -= take;
            }
        }
        for x in items.iter_mut() {
            if need > 0
                && let Some(s) = *x
                && q.matches(&s)
            {
                let take = need.min(s.count);
                *x = s.with(s.count - take);
                need -= take;
            }
        }
        if need > 0 {
            return None;
        }
    }
    Some(fed)
}
