//! 工程师工作台（ModWorkbenchBlockEntity + DeskBlock）和工程师蓝图（EngineersBlueprintItem、BlueprintCraftingRecipe）。
//!
//! 格子：0 蓝图（只放 1 个）、1..7 原料；7.. 是蓝图能做的东西（BlueprintInventory，原版在界面里现算，
//! 这里主方块每刻算好放在后面，界面直接显示；打掉不掉这些）。
//! 桌子两格：放着 multiblockslave = false 的是主格（存东西），另一半在主格的顺时针方向。

use super::recipe::{self, Ing};
use super::{ItemData, Tk, item_data, tk};
use crate::item::Stack;
use crate::item::Slot;
use crate::place::{Edits, Use, ccw, cw, facing_of, from_yaw, on, vec, with, withb};
use crate::rules::rules;
use glam::IVec3;
use std::sync::LazyLock;
use world::blocks::{DIR_NAMES, flag, reg};
use world::{AIR, BlockId};

/// 蓝图、原料。
pub const INPUTS: usize = 7;
/// 能做的东西从这格起。
pub const OUT0: usize = 7;

/// BlueprintCraftingRecipe：时间 180、电 23040（自动工作台用）。
pub struct Bp {
    pub cat: String,
    pub inputs: Vec<Ing>,
    pub out: Stack,
}

/// 全部蓝图配方，按编号排（导出时按文件名排好了 = RecipeHolder::id）。原料、产物有不认识的就不要（子弹之类）。
pub static BLUEPRINT: LazyLock<Vec<Bp>> = LazyLock::new(|| {
    recipe::raw("immersiveengineering:blueprint")
        .iter()
        .filter_map(|v| {
            let inputs = v["inputs"].as_array()?.iter().map(recipe::ing).collect::<Option<Vec<_>>>()?;
            Some(Bp { cat: v["category"].as_str()?.to_string(), inputs, out: recipe::out(&v["result"])? })
        })
        .collect()
});

/// 有配方的类别（getCategoriesWithRecipes），按配方顺序第一次出现排。
pub fn categories() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = Vec::new();
    for b in BLUEPRINT.iter() {
        if !v.contains(&b.cat.as_str()) {
            v.push(&b.cat);
        }
    }
    v
}

/// 这一类的配方（findRecipes）。
pub fn recipes(cat: &str) -> Vec<usize> {
    (0..BLUEPRINT.len()).filter(|&i| BLUEPRINT[i].cat == cat).collect()
}

/// 工作台最多显示几个产物格。
pub static OUTS: LazyLock<usize> = LazyLock::new(|| categories().iter().map(|c| recipes(c).len()).max().unwrap_or(0));

/// 工作台一共几格。
pub fn slots() -> usize {
    OUT0 + *OUTS
}

/// 蓝图的类别（IEApiDataComponents.getBlueprintType）。
pub fn category(s: &Stack) -> Option<&'static str> {
    if s.name() != "blueprint" {
        return None;
    }
    match item_data(s.tag)? {
        ItemData::Blueprint(c) => Some(c),
        _ => None,
    }
}

/// 某一类的蓝图。
pub fn blueprint(cat: &str) -> Option<Stack> {
    let s = Stack::named("blueprint", 1)?;
    Some(Stack { tag: super::data_tag(&ItemData::Blueprint(cat.to_string())), ..s })
}

/// getMaxCrafted：一样的东西先合在一起数，每样原料从里面扣，取最少的那样能做几份。
pub fn max_crafted(r: &Bp, query: &[Slot]) -> u32 {
    let mut amount: Vec<(Stack, u32)> = Vec::new();
    for q in query.iter().flatten() {
        match amount.iter_mut().find(|(k, _)| k.same(q)) {
            Some(e) => e.1 += q.count as u32,
            None => amount.push((*q, q.count as u32)),
        }
    }
    let mut max: Option<u32> = None;
    for ing in &r.inputs {
        let req = ing.count.max(1) as u32;
        let mut with = 0;
        amount.retain_mut(|(k, n)| {
            if ing.test(k) {
                let taken = *n / req;
                if taken > 0 {
                    *n -= taken * req;
                    with += taken;
                    return *n > 0;
                }
            }
            true
        });
        if with == 0 {
            return 0;
        }
        max = Some(max.map_or(with, |m| m.min(with)));
    }
    max.unwrap_or(0)
}

/// consumeInputs：扣掉 crafted 份的原料；一格用光、有剩下的容器（桶）就换成容器。返回每次拿走的。
pub fn consume(r: &Bp, query: &mut [Slot], crafted: u32) -> Vec<Stack> {
    let mut used = Vec::new();
    for ing in &r.inputs {
        let mut size = ing.count.max(1) as u32 * crafted;
        for q in query.iter_mut() {
            let Some(s) = *q else { continue };
            if !ing.test(&s) {
                continue;
            }
            let taken = (s.count as u32).min(size);
            used.push(Stack { count: taken as u8, ..s });
            let rem = rules().remainder(s.id);
            *q = if taken >= s.count as u32 && rem.is_some() { rem } else { s.with(s.count - taken as u8) };
            size -= taken;
            if size == 0 {
                break;
            }
        }
    }
    used
}

/// 自动工作台用的机器配方（BlueprintCraftingRecipe：180 刻、23040 电）。
pub static BP_REC: LazyLock<Vec<super::process::MRec>> = LazyLock::new(|| {
    BLUEPRINT.iter().map(|b| super::process::MRec { inputs: b.inputs.clone(), out: vec![b.out], time: 180, energy: 23040, ..Default::default() }).collect()
});

impl Edits<'_> {
    /// 桌子放的时候（DeskBlock.canIEBlockBePlaced + placeDummies 定哪一半是主格）。None = 不是桌子；Some(None) = 放不下。
    pub(crate) fn desk_placement(&self, id: BlockId, u: &Use, p: IVec3) -> Option<Option<BlockId>> {
        if !matches!(tk(id), Tk::Desk | Tk::CircuitTable) {
            return None;
        }
        // PlacementLimitation.HORIZONTAL：Direction.fromYRot(玩家)
        let f = from_yaw(u.yaw);
        // getDeskDummyOffset：原版拿 getClickLocation（世界坐标）跟 0.5 比，照抄
        let mut d = if f / 2 == 0 { if u.point.z < 0.5 { crate::place::N } else { crate::place::S } } else if u.point.x < 0.5 { crate::place::W } else { crate::place::E };
        if !self.desk_free(p + vec(d)) {
            d = world::blocks::opposite(d);
        }
        if !self.desk_free(p + vec(d)) {
            return Some(None);
        }
        let mirror = d != cw(f);
        Some(Some(with(with(withb(id, "multiblockslave", mirror), "facing", DIR_NAMES[f]), "part", if mirror { "1" } else { "0" })))
    }

    fn desk_free(&self, q: IVec3) -> bool {
        q.y >= 0 && q.y < world::WORLD_HEIGHT && {
            let s = self.get(q);
            s == AIR || reg().state(s).flag(flag::REPLACEABLE)
        }
    }

    /// 另一半在哪（DUMMY = true 的那半在主格顺时针方向）。
    pub(crate) fn desk_other(id: BlockId, p: IVec3) -> IVec3 {
        let f = facing_of(id);
        if on(id, "multiblockslave") { p + vec(ccw(f)) } else { p + vec(cw(f)) }
    }

    /// 主格（ModWorkbenchBlockEntity.master）。
    pub(crate) fn desk_master(id: BlockId, p: IVec3) -> IVec3 {
        if on(id, "multiblockslave") { Self::desk_other(id, p) } else { p }
    }

    /// placeDummies：放另一半。
    pub(crate) fn desk_placed(&mut self, p: IVec3, state: BlockId) {
        let q = Self::desk_other(state, p);
        let wet = reg().state(self.get(q)).water();
        let slave = !on(state, "multiblockslave");
        self.set(q, with(withb(withb(state, "multiblockslave", slave), "waterlogged", wet), "part", if slave { "1" } else { "0" }));
    }

    /// breakDummies：一半没了另一半也没（不掉东西）。
    pub(crate) fn desk_broken(&mut self, p: IVec3, was: BlockId) {
        let q = Self::desk_other(was, p);
        if reg().same_block(self.get(q), was) {
            let left = self.leftover(self.get(q));
            self.set(q, left);
        }
    }

    /// 右键：打开主格的界面。
    pub(crate) fn desk_use(&mut self, p: IVec3, id: BlockId) -> IVec3 {
        let m = Self::desk_master(id, p);
        self.desk_prepare(m);
        m
    }

    fn desk_prepare(&mut self, m: IVec3) {
        let be = self.entity(m);
        if be.items.len() != slots() {
            be.items.resize(slots(), None);
        }
    }

    /// 主格每刻：桌上的蓝图显示（WorkbenchCallbacks）、蓝图能做的东西（BlueprintInventory.updateOutputs）。
    pub(crate) fn desk_tick(&mut self, m: IVec3, id: BlockId) -> bool {
        if on(id, "multiblockslave") {
            return false;
        }
        self.desk_prepare(m);
        let items = &self.lv.entities[&m].items;
        let cat = items[0].as_ref().and_then(category);
        let outs: Vec<Slot> = cat.map_or_else(Vec::new, |c| {
            recipes(c).into_iter().map(|r| (max_crafted(&BLUEPRINT[r], &items[1..INPUTS]) > 0).then_some(BLUEPRINT[r].out)).collect()
        });
        let shown = items[0].is_some_and(|s| s.name() == "blueprint");
        let mut changed = false;
        let be = self.entity(m);
        for i in 0..*OUTS {
            let want = outs.get(i).copied().flatten();
            if be.items[OUT0 + i] != want {
                be.items[OUT0 + i] = want;
                changed = true;
            }
        }
        if changed {
            self.lv.mark(m);
        }
        if on(id, "blueprint") != shown {
            self.set(m, withb(id, "blueprint", shown));
            let q = Self::desk_other(id, m);
            let o = self.get(q);
            if reg().same_block(o, id) {
                self.set(q, withb(o, "blueprint", shown));
            }
        }
        true
    }

    /// 从蓝图产物格拿一份（IESlot.BlueprintOutput.onTake → BlueprintInventory.reduceIputs）。返回拿到的。
    pub fn desk_take(&mut self, m: IVec3, k: usize) -> Option<Stack> {
        let be = self.lv.entities.get(&m)?;
        let cat = be.items.first()?.as_ref().and_then(category)?;
        let r = *recipes(cat).get(k)?;
        let bp = &BLUEPRINT[r];
        let mut q: Vec<Slot> = be.items[1..INPUTS].to_vec();
        if max_crafted(bp, &q) == 0 {
            return None;
        }
        consume(bp, &mut q, 1);
        let be = self.entity(m);
        be.items[1..INPUTS].copy_from_slice(&q);
        self.lv.mark(m);
        let id = self.get(m);
        self.desk_tick(m, id);
        Some(bp.out)
    }
}
