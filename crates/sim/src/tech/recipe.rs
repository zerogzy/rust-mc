//! 科技模组的机器配方（tech_recipes.json，导出脚本照原版数据包写的，物品名已换成我们的）。
//!
//! 原料：{"item"} / {"tag"} / {"basePredicate": …, "count": n}（IngredientWithSize）/ 数组（任选一样）。
//! 产物：{"id", "count"} / {"tag"}（TagOutput：取标签里第一样）/ {"basePredicate": {"tag"}, "count"}。
//! 带 neoforge:conditions（标签不能是空的）的，条件不满足就不要这条。

use super::fluid::{self, Fs};
use crate::item::Stack;
use crate::rules::rules;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;
use world::BlockId;
use world::blocks::reg;

static RAW: LazyLock<HashMap<String, Vec<Value>>> = LazyLock::new(|| {
    let j: HashMap<String, Vec<Value>> = serde_json::from_str(include_str!("../../data/tech_recipes.json")).expect("tech_recipes.json 坏了");
    j.into_iter().map(|(k, v)| (k, v.into_iter().filter(conditions_ok).collect())).collect()
});

/// 这一种的全部配方（原样）。
pub fn raw(kind: &str) -> &'static [Value] {
    RAW.get(kind).map_or(&[], |v| v)
}

fn tag_items(t: &str) -> &'static [BlockId] {
    rules().tag(t.strip_prefix("minecraft:").unwrap_or(t))
}

/// neoforge:conditions：只认“标签不能是空的”（not tag_empty）。
fn conditions_ok(v: &Value) -> bool {
    let Some(list) = v["neoforge:conditions"].as_array() else { return true };
    list.iter().all(|c| match (c["type"].as_str(), c["value"]["type"].as_str()) {
        (Some("neoforge:not"), Some("neoforge:tag_empty")) => c["value"]["tag"].as_str().is_some_and(|t| !tag_items(t).is_empty()),
        (Some("neoforge:tag_empty"), _) => c["tag"].as_str().is_none_or(|t| tag_items(t).is_empty()),
        _ => true,
    })
}

/// 原料（Ingredient / IngredientWithSize）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ing {
    pub items: Vec<BlockId>,
    pub count: u8,
}

impl Ing {
    /// 认不认这件东西（不管数量）。
    pub fn test(&self, s: &Stack) -> bool {
        self.items.contains(&s.id)
    }

    /// 东西对、数量够（IngredientWithSize.test）。
    pub fn test_size(&self, s: &Stack) -> bool {
        self.test(s) && s.count >= self.count
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

pub fn ing(v: &Value) -> Option<Ing> {
    if let Some(a) = v.as_array() {
        let mut items = Vec::new();
        for x in a {
            items.extend(ing(x)?.items);
        }
        return Some(Ing { items, count: 1 });
    }
    if v.get("basePredicate").is_some() {
        let mut i = ing(&v["basePredicate"])?;
        i.count = v["count"].as_u64().unwrap_or(1) as u8;
        return Some(i);
    }
    let items: Vec<BlockId> = if let Some(n) = v["item"].as_str() {
        reg().item(n).into_iter().collect()
    } else if let Some(t) = v["tag"].as_str() {
        tag_items(t).to_vec()
    } else {
        return None;
    };
    (!items.is_empty()).then(|| Ing { items, count: v["count"].as_u64().unwrap_or(1) as u8 })
}

/// 产物（TagOutput / ItemStack）。
pub fn out(v: &Value) -> Option<Stack> {
    if v.get("basePredicate").is_some() {
        let s = out(&v["basePredicate"])?;
        return Some(Stack::new(s.id, v["count"].as_u64().unwrap_or(1) as u8));
    }
    let id = if let Some(n) = v["id"].as_str().or(v["item"].as_str()) {
        reg().item(n)?
    } else if let Some(t) = v["tag"].as_str() {
        *tag_items(t).first()?
    } else {
        return None;
    };
    Some(Stack::new(id, v["count"].as_u64().unwrap_or(1) as u8))
}

/// 流体原料（FluidTagInput / SizedFluidIngredient）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FIng {
    pub tag: Option<String>,
    pub fluid: u16,
    pub amount: i32,
}

impl FIng {
    pub fn test(&self, f: Fs) -> bool {
        !f.is_empty() && f.amount >= self.amount && self.kind_ok(f.fluid)
    }

    /// 流体对就行（不管量）。
    pub fn kind_ok(&self, id: u16) -> bool {
        match &self.tag {
            Some(t) => fluid::in_tag(t, id),
            None => id == self.fluid,
        }
    }
}

pub fn fing(v: &Value) -> Option<FIng> {
    let amount = v["amount"].as_i64().unwrap_or(1000) as i32;
    if let Some(t) = v["tag"].as_str() {
        return Some(FIng { tag: Some(t.to_string()), fluid: 0, amount });
    }
    let n = v["id"].as_str().or(v["fluid"].as_str())?;
    Some(FIng { tag: None, fluid: fluid_id(n), amount })
}

/// 流体产物。
pub fn fout(v: &Value) -> Option<Fs> {
    let n = v["id"].as_str().or(v["fluid"].as_str())?;
    Some(Fs::new(fluid_id(n), v["amount"].as_i64().unwrap_or(1000) as i32))
}

/// 配方里的流体名：导出时沉浸工程的名字丢了命名空间（"concrete"），原版的只有水和岩浆。
fn fluid_id(n: &str) -> u16 {
    let n = n.trim_start_matches('?');
    if n.contains(':') || matches!(n, "water" | "lava") { fluid::fluid(n) } else { fluid::fluid(&format!("immersiveengineering:{n}")) }
}

// ---------------- 各台机器 ----------------

/// CokeOvenRecipe。
pub struct Coke {
    pub input: Ing,
    pub out: Stack,
    pub creosote: i32,
    pub time: i32,
}

pub static COKE: LazyLock<Vec<Coke>> = LazyLock::new(|| {
    raw("immersiveengineering:coke_oven")
        .iter()
        .filter_map(|v| Some(Coke { input: ing(&v["input"])?, out: out(&v["result"])?, creosote: v["creosote"].as_i64().unwrap_or(0) as i32, time: v["time"].as_i64().unwrap_or(0) as i32 }))
        .collect()
});

/// CokeOvenRecipe.findRecipe：原料对（不管数量）就算。
pub fn coke(s: &Stack) -> Option<usize> {
    COKE.iter().position(|r| r.input.test(s))
}

/// BlastFurnaceRecipe：原料、钢、炉渣、时间。
pub struct Blast {
    pub input: Ing,
    pub out: Stack,
    pub slag: Option<Stack>,
    pub time: i32,
}

pub static BLAST: LazyLock<Vec<Blast>> = LazyLock::new(|| {
    raw("immersiveengineering:blast_furnace")
        .iter()
        .filter_map(|v| Some(Blast { input: ing(&v["input"])?, out: out(&v["result"])?, slag: out(&v["slag"]), time: v["time"].as_i64().unwrap_or(200) as i32 }))
        .collect()
});

/// BlastFurnaceRecipe.findRecipe：IngredientWithSize.test（数量也要够）。
pub fn blast(s: &Stack) -> Option<usize> {
    BLAST.iter().position(|r| r.input.test_size(s))
}

/// BlastFurnaceFuel：燃料和烧多久。
pub static BLAST_FUEL: LazyLock<Vec<(Ing, i32)>> = LazyLock::new(|| {
    raw("immersiveengineering:blast_furnace_fuel").iter().filter_map(|v| Some((ing(&v["input"])?, v["time"].as_i64().unwrap_or(0) as i32))).collect()
});

/// BlastFurnaceFuel.getBlastFuelTime。
pub fn blast_fuel(s: &Stack) -> i32 {
    BLAST_FUEL.iter().find(|(i, _)| i.test_size(s)).map_or(0, |r| r.1)
}

/// AlloyRecipe：两样原料（顺序随便）、产物、时间。
pub struct Alloy {
    pub input0: Ing,
    pub input1: Ing,
    pub out: Stack,
    pub time: i32,
}

pub static ALLOY: LazyLock<Vec<Alloy>> = LazyLock::new(|| {
    raw("immersiveengineering:alloy")
        .iter()
        .filter_map(|v| Some(Alloy { input0: ing(&v["input0"])?, input1: ing(&v["input1"])?, out: out(&v["result"])?, time: v["time"].as_i64().unwrap_or(200) as i32 }))
        .collect()
});

/// AlloyRecipe.findRecipe：两格都要有东西，正着反着都行。
pub fn alloy(a: &Stack, b: &Stack) -> Option<usize> {
    ALLOY.iter().position(|r| r.input0.test_size(a) && r.input1.test_size(b) || r.input0.test_size(b) && r.input1.test_size(a))
}

/// IngredientUtils.stacksMatchIngredientWithSizeList：每样原料都能从这些东西里凑够（不看单格数量）。
pub fn match_list(list: &[Ing], stacks: &[Option<Stack>]) -> bool {
    let mut q: Vec<Stack> = stacks.iter().flatten().copied().collect();
    for g in list {
        let mut amount = g.count as i32;
        let mut i = 0;
        while i < q.len() {
            if g.test(&q[i]) {
                if q[i].count as i32 > amount {
                    q[i].count -= amount as u8;
                    amount = 0;
                } else {
                    amount -= q[i].count as i32;
                    q[i].count = 0;
                }
            }
            if q[i].count == 0 {
                q.remove(i);
            } else {
                i += 1;
            }
            if amount <= 0 {
                break;
            }
        }
        if amount > 0 {
            return false;
        }
    }
    true
}

use super::process::MRec;

/// 有几率出的产物（StackWithChance）：{"chance", "output"}。
fn chances(v: &Value) -> Vec<(Stack, f32)> {
    v.as_array().map_or_else(Vec::new, |a| a.iter().filter_map(|x| Some((out(&x["output"])?, x["chance"].as_f64().unwrap_or(1.0) as f32))).collect())
}

/// CrusherRecipe：时间固定 50，能叠 4 刻。
pub static CRUSHER: LazyLock<Vec<MRec>> = LazyLock::new(|| {
    raw("immersiveengineering:crusher")
        .iter()
        .filter_map(|v| {
            let mut i = ing(&v["input"])?;
            i.count = 1;
            Some(MRec { inputs: vec![i], out: vec![out(&v["result"])?], chance: chances(&v["secondaries"]), time: 50, energy: v["energy"].as_i64().unwrap_or(0) as i32, multi: 4, ..Default::default() })
        })
        .collect()
});

/// CrusherRecipe.findRecipe：Ingredient.test（不看数量）。
pub fn crusher(s: &Stack) -> Option<usize> {
    CRUSHER.iter().position(|r| r.inputs[0].test(s))
}

/// MetalPressRecipe：时间 60，模具。
pub static PRESS: LazyLock<Vec<(MRec, BlockId)>> = LazyLock::new(|| {
    raw("immersiveengineering:metal_press")
        .iter()
        .filter_map(|v| {
            let n = v["mold"].as_str()?;
            let mold = reg().item(n).or_else(|| reg().item(n.rsplit(':').next()?))?;
            Some((MRec { inputs: vec![ing(&v["input"])?], out: vec![out(&v["result"])?], time: 60, energy: v["energy"].as_i64().unwrap_or(0) as i32, ..Default::default() }, mold))
        })
        .collect()
});

/// MetalPressRecipe.isValidMold。
pub fn is_mold(id: BlockId) -> bool {
    let n = crate::item::name(id);
    PRESS.iter().any(|(_, m)| *m == id) || matches!(n, "mold_packing_4" | "mold_packing_9" | "mold_unpacking")
}

/// MetalPressRecipe.findRecipe：普通配方的序号，或者打包/拆包现算的（原料、要几个、产物）。
pub enum Press {
    Std(usize),
    Pack(Stack, u8, Stack),
}

pub fn press(mold: BlockId, s: &Stack) -> Option<Press> {
    if let Some(i) = PRESS.iter().position(|(r, m)| *m == mold && r.inputs[0].test_size(s)) {
        return Some(Press::Std(i));
    }
    let grid = |n: usize, x: &Stack| rules().craft(&vec![Some(Stack { count: 1, ..*x }); n * n], n);
    match crate::item::name(mold) {
        // MetalPressPackingRecipe：要够 n×n 个，合成格摆满能做出东西
        m @ ("mold_packing_4" | "mold_packing_9") => {
            let n = if m == "mold_packing_4" { 2 } else { 3 };
            if (s.count as usize) < n * n {
                return None;
            }
            let o = grid(n, s)?;
            Some(Press::Pack(Stack { count: (n * n) as u8, ..*s }, (n * n) as u8, o))
        }
        // getUnpackingCached：一个拆成 4 或 9 个，并且能装回去
        "mold_unpacking" => {
            let o = grid(1, s)?;
            if o.count != 4 && o.count != 9 {
                return None;
            }
            let back = grid(if o.count == 4 { 2 } else { 3 }, &o)?;
            (back.id == s.id && back.count == 1).then(|| Press::Pack(Stack { count: 1, ..*s }, 1, o))
        }
        _ => None,
    }
}

/// SawmillRecipe：时间 80；剥皮（stripped + 剥皮副产物）、锯开（产物 + 副产物，要有锯片）。
pub struct SawRec {
    pub input: Ing,
    pub out: Stack,
    pub stripped: Option<Stack>,
    pub strip_sec: Vec<Stack>,
    pub sec: Vec<Stack>,
    pub energy: i32,
}

fn outs(v: &Value) -> Vec<Stack> {
    v.as_array().map_or(Vec::new(), |a| a.iter().filter_map(out).collect())
}

pub static SAWMILL: LazyLock<Vec<SawRec>> = LazyLock::new(|| {
    raw("immersiveengineering:sawmill")
        .iter()
        .filter_map(|v| {
            Some(SawRec {
                input: ing(&v["input"])?,
                out: out(&v["result"])?,
                stripped: out(&v["stripped"]),
                strip_sec: outs(&v["strippingSecondaries"]),
                sec: outs(&v["secondaryOutputs"]),
                energy: v["energy"].as_i64().unwrap_or(0) as i32,
            })
        })
        .collect()
});

pub const SAWMILL_TIME: i32 = 80;

pub fn sawmill(s: &Stack) -> Option<usize> {
    SAWMILL.iter().position(|r| r.input.test(s))
}

/// SqueezerRecipe / FermenterRecipe：时间 80，原料（带数量）→ 物品（可没有）+ 液体（可没有）。
fn squeeze_like(kind: &str) -> Vec<MRec> {
    raw(kind)
        .iter()
        .filter_map(|v| {
            Some(MRec {
                inputs: vec![ing(&v["input"])?],
                out: out(&v["result"]).into_iter().collect(),
                fluid_out: fout(&v["fluid"]).into_iter().filter(|f| f.fluid != 0).collect(),
                time: 80,
                energy: v["energy"].as_i64().unwrap_or(0) as i32,
                multi: 0,
                ..Default::default()
            })
        })
        .collect()
}

pub static SQUEEZER: LazyLock<Vec<MRec>> = LazyLock::new(|| squeeze_like("immersiveengineering:squeezer"));
pub static FERMENTER: LazyLock<Vec<MRec>> = LazyLock::new(|| squeeze_like("immersiveengineering:fermenter"));

/// findRecipe：IngredientWithSize.test（数量要够）。
pub fn squeezer(s: &Stack) -> Option<usize> {
    SQUEEZER.iter().position(|r| r.inputs[0].test_size(s))
}

pub fn fermenter(s: &Stack) -> Option<usize> {
    FERMENTER.iter().position(|r| r.inputs[0].test_size(s))
}

/// RefineryRecipe：时间 1，能量是一次的；一两种液体（+ 催化剂，不消耗）→ 一种液体。
pub struct Refine {
    pub rec: MRec,
    /// None = 要求催化剂格是空的（Ingredient.EMPTY）。
    pub catalyst: Option<Ing>,
}

pub static REFINERY: LazyLock<Vec<Refine>> = LazyLock::new(|| {
    raw("immersiveengineering:refinery")
        .iter()
        .filter_map(|v| {
            let mut fluid_in = vec![fing(&v["input0"])?];
            if !v["input1"].is_null() {
                fluid_in.push(fing(&v["input1"])?);
            }
            let catalyst = if v["catalyst"].is_null() { None } else { Some(ing(&v["catalyst"])?) };
            let f = fout(&v["result"]).filter(|f| f.fluid != 0)?;
            Some(Refine { rec: MRec { fluid_in, fluid_out: vec![f], time: 1, energy: v["energy"].as_i64().unwrap_or(0) as i32, multi: 0, ..Default::default() }, catalyst })
        })
        .collect()
});

/// RefineryRecipe.findRecipe：催化剂对；两罐的液体按两种顺序都试。
pub fn refinery(a: Fs, b: Fs, catalyst: Option<Stack>) -> Option<usize> {
    REFINERY.iter().position(|r| {
        let cat_ok = match (&r.catalyst, catalyst) {
            (None, c) => c.is_none(),
            (Some(i), Some(c)) => i.test(&c),
            (Some(_), None) => false,
        };
        if !cat_ok {
            return false;
        }
        let i0 = &r.rec.fluid_in[0];
        let i1 = r.rec.fluid_in.get(1);
        if !a.is_empty() {
            let fwd = i0.test(a) && match i1 { None => b.is_empty(), Some(i1) => i1.test(b) };
            let rev = i1.is_some_and(|i1| i1.test(a)) && i0.test(b);
            fwd || rev
        } else if !b.is_empty() {
            i0.test(b) && i1.is_none()
        } else {
            false
        }
    })
}

/// MixerRecipe：时间 = 产物的量；一边走一边把罐里的原料液体一点点换成产物；物品原料带数量，不先查有没有（shouldCheckItemAvailability = false）。
pub struct Mix {
    pub rec: MRec,
    pub fin: FIng,
    pub fout: Fs,
}

pub static MIXER: LazyLock<Vec<Mix>> = LazyLock::new(|| {
    raw("immersiveengineering:mixer")
        .iter()
        .filter_map(|v| {
            let fout = fout(&v["result"]).filter(|f| f.fluid != 0)?;
            let inputs = v["inputs"].as_array()?.iter().map(ing).collect::<Option<Vec<_>>>()?;
            Some(Mix { rec: MRec { inputs, time: fout.amount, energy: v["energy"].as_i64().unwrap_or(0) as i32, multi: 7, ..Default::default() }, fin: fing(&v["fluid"])?, fout })
        })
        .collect()
});

/// MixerRecipe.matches：液体够、物品按 compareToInputs 够。
pub fn mixer(f: Fs, comps: &[Option<Stack>]) -> Option<usize> {
    if f.is_empty() {
        return None;
    }
    MIXER.iter().position(|r| {
        if !r.fin.test(f) {
            return false;
        }
        let mut q: Vec<Stack> = comps.iter().flatten().copied().collect();
        for add in &r.rec.inputs {
            let mut need = add.count as i32;
            let mut i = 0;
            while i < q.len() {
                if add.test(&q[i]) {
                    if q[i].count as i32 > need {
                        q[i].count -= need as u8;
                        need = 0;
                    } else {
                        need -= q[i].count as i32;
                        q[i].count = 0;
                    }
                }
                if q[i].count == 0 {
                    q.remove(i);
                } else {
                    i += 1;
                }
                if need <= 0 {
                    break;
                }
            }
            if need > 0 {
                return false;
            }
        }
        true
    })
}

/// getUsedSlots：每样原料占第一个对得上、还没被占的格子。
pub fn mixer_slots(r: usize, comps: &[Option<Stack>]) -> Vec<u8> {
    let mut used: Vec<u8> = Vec::new();
    for g in &MIXER[r].rec.inputs {
        if let Some(j) = (0..comps.len()).find(|&j| !used.contains(&(j as u8)) && comps[j].is_some_and(|s| g.test(&s))) {
            used.push(j as u8);
        }
    }
    used.sort();
    used
}

/// BottlingMachineRecipe：时间 60、能量 480；物品（可多样，带数量）+ 液体 → 产物（可多样）。转到 45% 时扣液体。
pub struct Bottle {
    pub rec: MRec,
    pub fin: FIng,
}

pub static BOTTLING: LazyLock<Vec<Bottle>> = LazyLock::new(|| {
    raw("immersiveengineering:bottling_machine")
        .iter()
        .filter_map(|v| {
            let inputs = if let Some(a) = v["inputs"].as_array() { a.iter().map(ing).collect::<Option<Vec<_>>>()? } else { vec![ing(&v["input"])?] };
            let out = v["results"].as_array()?.iter().map(out).collect::<Option<Vec<_>>>()?;
            Some(Bottle { rec: MRec { inputs, out, time: 60, energy: 480, multi: 0, ..Default::default() }, fin: fing(&v["fluid"])? })
        })
        .collect()
});

/// BottlingMachineRecipe.findRecipe / matches：液体够；每样原料在这些东西里凑够数。
pub fn bottling(f: Fs, input: &[Stack]) -> Option<usize> {
    if f.is_empty() {
        return None;
    }
    BOTTLING.iter().position(|r| {
        if !r.fin.test(f) {
            return false;
        }
        let mut avail: Vec<i32> = input.iter().map(|s| s.count as i32).collect();
        r.rec.inputs.iter().all(|g| {
            let mut need = g.count as i32;
            for (i, s) in input.iter().enumerate() {
                if g.test(s) {
                    let take = need.min(avail[i]);
                    need -= take;
                    avail[i] -= take;
                }
            }
            need <= 0
        })
    })
}

/// getDisplayStacks：每样原料取第一件对得上的、按要的数量。
pub fn bottling_display(r: usize, input: &[Stack]) -> Vec<Stack> {
    BOTTLING[r].rec.inputs.iter().filter_map(|g| input.iter().find(|s| g.test(s)).map(|s| Stack { count: g.count, ..*s })).collect()
}

/// ArcFurnaceRecipe：原料（带数量）+ 0~4 样添加剂 → 产物、有几率的副产物（并进同样的产物里）、炉渣。
/// rec.inputs = [原料, 添加剂…]（doProcessTick 看东西还在不在）；不叠刻（getMultipleProcessTicks = 0）。
pub struct Arc {
    pub rec: MRec,
    pub add: Vec<Ing>,
    pub slag: Option<Stack>,
    /// 回收配方（ArcRecyclingRecipe）：锭、几个（可带小数）、对应的粒。
    pub recycle: Vec<(Stack, f64, Option<Stack>)>,
}

pub static ARC: LazyLock<Vec<Arc>> = LazyLock::new(|| {
    raw("immersiveengineering:arc_furnace")
        .iter()
        .filter_map(|v| {
            let input = ing(&v["input"])?;
            let add = v["additives"].as_array().map_or(Some(Vec::new()), |a| a.iter().map(ing).collect::<Option<Vec<_>>>())?;
            let res = v["results"].as_array()?.iter().map(out).collect::<Option<Vec<_>>>()?;
            let slag = if v.get("slag").is_some() { Some(out(&v["slag"])?) } else { None };
            let mut inputs = vec![input];
            inputs.extend(add.iter().cloned());
            let rec = MRec { inputs, out: res, chance: chances(&v["secondaries"]), time: v["time"].as_i64().unwrap_or(100) as i32, energy: v["energy"].as_i64().unwrap_or(0) as i32, multi: 0, ..Default::default() };
            Some(Arc { rec, add, slag, recycle: Vec::new() })
        })
        .chain(raw("immersiveengineering:arc_recycling").iter().filter_map(|v| {
            // 导出时照 ArcRecyclingCalculator 算好的：时间 100、能量 51200，没有添加剂、炉渣
            let id = reg().item(v["input"].as_str()?)?;
            let recycle: Vec<_> = v["outputs"]
                .as_array()?
                .iter()
                .filter_map(|o| Some((Stack::new(reg().item(o[0].as_str()?)?, 1), o[1].as_f64()?, o[2].as_str().and_then(|n| reg().item(n)).map(|n| Stack::new(n, 1)))))
                .collect();
            // buildOutputList：显示用的
            let mut out = Vec::new();
            for &(ingot, a, nug) in &recycle {
                if a >= 1.0 {
                    out.push(Stack { count: a as u8, ..ingot });
                }
                if let Some(n) = nug.filter(|_| a % 1.0 > 0.11) {
                    out.push(Stack { count: (9.0 * (a % 1.0)) as u8, ..n });
                }
            }
            let rec = MRec { inputs: vec![Ing { items: vec![id], count: 1 }], out, time: 100, energy: 51200, ..Default::default() };
            Some(Arc { rec, add: Vec::new(), slag: None, recycle })
        }))
        .collect()
});

/// getConsumedAdditives：每样添加剂按格子顺序凑够数（test 带数量）；凑不够 = None（东西放回去）。
/// consume = false 时 `adds` 原样不动。
pub fn arc_consumed(r: &Arc, adds: &mut [Option<Stack>; 4], consume: bool) -> Option<[u8; 4]> {
    let mut used = [0u8; 4];
    let mut q = *adds;
    for g in &r.add {
        let mut need = g.count;
        for (i, x) in q.iter_mut().enumerate() {
            let Some(s) = *x else { continue };
            if g.test_size(&s) {
                let take = s.count.min(need);
                *x = s.with(s.count - take);
                used[i] = take;
                need -= take;
            }
            if need == 0 {
                break;
            }
        }
        if need > 0 {
            return None;
        }
    }
    if consume {
        *adds = q;
    }
    Some(used)
}

/// ArcFurnaceRecipe.findRecipe：原料对（带数量）、添加剂凑得够。
pub fn arc(input: &Stack, adds: &[Option<Stack>; 4]) -> Option<usize> {
    ARC.iter().position(|r| r.rec.inputs[0].test_size(input) && arc_consumed(r, &mut adds.clone(), false).is_some())
}

/// isValidRecipeInput / isValidRecipeAdditive（界面、漏斗用）。
pub fn arc_input_ok(s: &Stack) -> bool {
    ARC.iter().any(|r| r.rec.inputs[0].test_size(s))
}

pub fn arc_additive_ok(s: &Stack) -> bool {
    ARC.iter().any(|r| r.add.iter().any(|g| g.test_size(s)))
}

/// generateActualOutput：产物照抄，副产物按种子掷（chance < 随机数就不出），同样的并进去。
/// 回收配方（ArcRecyclingRecipe.generateActualOutput）按原料剩下的耐久折算，零头出粒。
pub fn arc_output(r: usize, seed: u64, input: Option<&Stack>) -> Vec<Stack> {
    let a = &ARC[r];
    if !a.recycle.is_empty() {
        let m = input.map_or(1.0, |s| {
            let max = s.durability();
            if max == 0 { 1.0 } else { (max - s.damage.min(max)) as f32 / max as f32 }
        }) as f64;
        let mut outs = Vec::new();
        for &(ingot, n, nug) in &a.recycle {
            let x = m * n;
            if x >= 1.0 {
                outs.push(Stack { count: x as u8, ..ingot });
            }
            let k = ((x - x.trunc()) * 9.0) as u8;
            if k > 0
                && let Some(g) = nug
            {
                outs.push(Stack { count: k, ..g });
            }
        }
        return outs;
    }
    let r = &a.rec;
    let mut rng = seed;
    let mut next = || {
        // splitmix64
        rng = rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    };
    let mut out = r.out.clone();
    for &(s, c) in &r.chance {
        if c < next() {
            continue;
        }
        if let Some(e) = out.iter_mut().find(|e| e.same(&s)) {
            e.count = e.count.saturating_add(s.count);
        } else {
            out.push(s);
        }
    }
    out
}

// ---------------- 沉浸原油 ----------------

/// DistillationTowerRecipe：一种液体 → 几种液体（+ 有几率的副产物）。
pub struct Distill {
    pub input: FIng,
    pub out: Vec<Fs>,
    pub by: Vec<(Stack, f32)>,
    pub time: i32,
    pub energy: i32,
}

pub static DISTILL: LazyLock<Vec<Distill>> = LazyLock::new(|| {
    raw("immersivepetroleum:distillation")
        .iter()
        .filter_map(|v| {
            let outs: Vec<Fs> = v["results"].as_array()?.iter().filter_map(fout).filter(|f| f.fluid != 0).collect();
            let by = v["byproducts"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(|b| Some((out(&b["output"])?, b["chance"].as_f64().unwrap_or(1.0) as f32))).collect());
            Some(Distill { input: fing(&v["input"])?, out: outs, by, time: v["time"].as_i64().unwrap_or(1) as i32, energy: v["energy"].as_i64().unwrap_or(0) as i32 })
        })
        .collect()
});

/// DistillationTowerRecipe.findRecipe：液体对就行（不看量）。
pub fn distill(f: Fs) -> Option<usize> {
    if f.is_empty() {
        return None;
    }
    DISTILL.iter().position(|r| r.input.kind_ok(f.fluid))
}

/// CokerUnitRecipe：物品 + 液体 → 物品 + 液体。
pub struct Coking {
    pub input: Ing,
    pub fluid_in: FIng,
    pub out: Stack,
    pub fluid_out: Fs,
    pub time: i32,
    pub energy: i32,
}

pub static COKING: LazyLock<Vec<Coking>> = LazyLock::new(|| {
    raw("immersivepetroleum:coker")
        .iter()
        .filter_map(|v| {
            Some(Coking {
                input: ing(&v["input"])?,
                fluid_in: fing(&v["inputfluid"])?,
                out: out(&v["result"])?,
                fluid_out: fout(&v["resultfluid"])?,
                time: v["time"].as_i64().unwrap_or(1) as i32,
                energy: v["energy"].as_i64().unwrap_or(0) as i32,
            })
        })
        .collect()
});

/// CokerUnitRecipe.findRecipe：物品够数、液体够量。
pub fn coking(s: &Stack, f: Fs) -> Option<usize> {
    COKING.iter().position(|r| r.input.test_size(s) && r.fluid_in.test(f))
}

/// hasRecipeWithInput(stack, ignoreAmount = true)。
pub fn coking_item(s: &Stack) -> bool {
    COKING.iter().any(|r| r.input.test(s))
}

/// HighPressureRefineryRecipe（加氢处理器）：主液体（+ 副液体）→ 液体（+ 有几率的物品）。
pub struct Hydro {
    pub input: FIng,
    pub second: Option<FIng>,
    pub out: Fs,
    pub item: Option<(Stack, f32)>,
    pub time: i32,
    pub energy: i32,
}

pub static HYDRO: LazyLock<Vec<Hydro>> = LazyLock::new(|| {
    raw("immersivepetroleum:hydrotreater")
        .iter()
        .filter_map(|v| {
            let second = if v["secondary_input"].is_null() { None } else { Some(fing(&v["secondary_input"])?) };
            let item = if v["secondary_result"].is_null() { None } else { Some((out(&v["secondary_result"]["output"])?, v["secondary_result"]["chance"].as_f64().unwrap_or(1.0) as f32)) };
            Some(Hydro { input: fing(&v["input"])?, second, out: fout(&v["result"])?, item, time: v["time"].as_i64().unwrap_or(1) as i32, energy: v["energy"].as_i64().unwrap_or(0) as i32 })
        })
        .collect()
});

/// HighPressureRefineryRecipe.findRecipe：副罐空的只认没有副液体的配方。
pub fn hydro(a: Fs, b: Fs) -> Option<usize> {
    HYDRO.iter().position(|r| if b.is_empty() { r.second.is_none() && r.input.test(a) } else { r.input.test(a) && r.second.as_ref().is_some_and(|s| s.test(b)) })
}

/// 主罐 / 副罐收不收这种液体（hasRecipeWith(Secondary)Input，不看量）。
pub fn hydro_accepts(f: u16, secondary: bool) -> bool {
    HYDRO.iter().any(|r| if secondary { r.second.as_ref().is_some_and(|s| s.kind_ok(f)) } else { r.input.kind_ok(f) })
}
