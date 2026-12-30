//! 园艺玻璃罩（ClocheBlockEntity + ClocheRecipe + ClocheFertilizer）。三格高，最下面一格（part 0）是主方块。
//!
//! 格子：0 土、1 种子、2 肥料、3..7 产物。罐 4000（水或岩浆，看配方），电 16000（每刻进 256）。
//! tech.v[0] = growth（f32 的位），v[1] = fertilizerAmount，v[2] = fertilizerMod（f32 的位，0 当 1.0），v[3] = renderActive。
//! 每刻：有配方、有肥、电够 8 → 长（growth += 1.0 × 肥力），长够了出产物（放得下才出）；肥用完了喝 250 水，
//! 再吃一个肥料（乘上它的增益），肥力回到 6000 刻。每 8 刻把产物往后面上一格（中间那格背后）推，一次最多 16 个。

use glam::IVec3;
use serde_json::Value;
use std::sync::LazyLock;
use world::BlockId;
use world::blocks::{opposite, reg};

use super::fluid::{Fs, Tank, water};
use super::recipe::{Ing, ing, out, raw};
use super::{Tk, tk};
use crate::item::Stack;
use crate::place::{Edits, facing_of, horizontal, vec};

pub const SLOTS: usize = 7;
pub const TANK: i32 = 4000;
pub const ENERGY: i64 = 16000;
pub const ENERGY_IN: i64 = 256;
/// IEServerConfig.MACHINES：consumption、fertilizer、fluid、growth_modifier。
pub const CONSUMPTION: i64 = 8;
pub const FERTILIZER: i32 = 6000;
pub const FLUID: i32 = 250;
pub const GROWTH_MOD: f32 = 1.0;

/// ClocheRenderFunction。
#[derive(Clone, Debug, PartialEq)]
pub enum Render {
    Crop(BlockId),
    Stacking(BlockId),
    Stem { crop: BlockId, stem: BlockId, attached: BlockId },
    Generic(BlockId),
    DoubleFlower(BlockId),
    DoubleCrop(BlockId, i32),
    Chorus,
}

pub struct Rec {
    pub seed: Ing,
    pub soil: Ing,
    pub time: i32,
    /// 要的液体（默认水）；None = 标签，这里没有。
    pub fluid: u16,
    pub outs: Vec<(Stack, f32)>,
    pub render: Render,
}

/// 配方里的方块名（minecraft:wheat、immersiveengineering:hemp）→ 咱们的方块。
fn block(n: &str) -> Option<BlockId> {
    let (ns, p) = n.split_once(':').unwrap_or(("minecraft", n));
    reg().default_of(p).filter(|_| ns == "minecraft").or_else(|| reg().default_of(&format!("ie_{p}"))).or_else(|| reg().default_of(p))
}

fn render(v: &Value) -> Option<Render> {
    let b = |k: &str| v[k].as_str().and_then(block);
    Some(match v["type"].as_str()?.trim_start_matches("immersiveengineering:") {
        "crop" => Render::Crop(b("block")?),
        "stacking" => Render::Stacking(b("block")?),
        "stem" => Render::Stem { crop: b("crop")?, stem: b("stem")?, attached: b("attachedStem")? },
        "generic" => Render::Generic(b("block")?),
        "doubleflower" => Render::DoubleFlower(b("block")?),
        "doublecrop" => Render::DoubleCrop(b("block")?, v["doublingAge"].as_i64().unwrap_or(0) as i32),
        "chorus" => Render::Chorus,
        _ => return None,
    })
}

pub static RECIPES: LazyLock<Vec<Rec>> = LazyLock::new(|| {
    raw("immersiveengineering:cloche")
        .iter()
        .filter_map(|v| {
            let outs = v["results"]
                .as_array()?
                .iter()
                .filter_map(|r| if r.get("output").is_some() { Some((out(&r["output"])?, r["chance"].as_f64().unwrap_or(1.0) as f32)) } else { Some((out(r)?, 1.0)) })
                .collect();
            let fluid = v["fluid"]["fluid"].as_str().or(v["fluid"]["id"].as_str()).map_or(water(), super::fluid::fluid);
            Some(Rec { seed: ing(&v["input"])?, soil: ing(&v["soil"])?, time: v["time"].as_i64()? as i32, fluid, outs, render: render(&v["render"])? })
        })
        .collect()
});

/// ClocheFertilizer：增益（不是肥料 = 0）。
pub static FERTILIZERS: LazyLock<Vec<(Ing, f32)>> = LazyLock::new(|| {
    raw("immersiveengineering:fertilizer").iter().filter_map(|v| Some((ing(&v["input"])?, v["growthModifier"].as_f64()? as f32))).collect()
});

pub fn fertilizer(s: &Stack) -> f32 {
    FERTILIZERS.iter().find(|f| f.0.test(s)).map_or(0.0, |f| f.1)
}

/// ClocheRecipe.findRecipe（种子、土都要有；液体只看种类）。
pub fn find(seed: Option<Stack>, soil: Option<Stack>, f: Fs) -> Option<&'static Rec> {
    let (seed, soil) = (seed?, soil?);
    RECIPES.iter().find(|r| r.seed.test(&seed) && r.soil.test(&soil) && !f.is_empty() && f.fluid == r.fluid)
}

/// isValidCombinationInMenu：空的那样不管。
pub fn valid_combination(seed: Option<Stack>, soil: Option<Stack>) -> bool {
    RECIPES.iter().any(|r| seed.clone().is_none_or(|s| r.seed.test(&s)) && soil.clone().is_none_or(|s| r.soil.test(&s)))
}

/// 罐收不收这种液体（getValidFluids）。
pub fn fluid_ok(f: u16) -> bool {
    RECIPES.iter().any(|r| r.fluid == f)
}

pub fn growth(v: &[i32; 8]) -> f32 {
    f32::from_bits(v[0] as u32)
}

pub fn fert_mod(v: &[i32; 8]) -> f32 {
    if v[2] == 0 { 1.0 } else { f32::from_bits(v[2] as u32) }
}

pub fn part(id: BlockId) -> i32 {
    super::fe::part(id) as i32
}

impl Edits<'_> {
    pub(crate) fn cloche_master(&self, p: IVec3, id: BlockId) -> IVec3 {
        p - IVec3::Y * part(id)
    }

    fn cloche_prepare(&mut self, m: IVec3) {
        let be = self.entity(m);
        if be.items.len() < SLOTS {
            be.items.resize(SLOTS, None);
        }
        let t = self.tech(m);
        if t.tanks.is_empty() {
            t.tanks.push(Tank::default());
        }
    }

    /// tickServer（主方块）。有红石信号就整个不走（canTickAny）。
    pub(crate) fn cloche_tick(&mut self, m: IVec3, id: BlockId) {
        if self.powered(m) {
            return;
        }
        self.cloche_prepare(m);
        let be = &self.lv.entities[&m];
        let (soil, seed) = (be.items[0].clone(), be.items[1].clone());
        let t = be.tech.as_ref().unwrap();
        let mut v = t.v;
        if seed.is_some() {
            let rec = find(seed, soil, t.tanks[0].stack());
            let mut consume = false;
            if let Some(r) = rec.filter(|_| v[1] > 0 && t.energy >= CONSUMPTION) {
                if growth(&v) >= r.time as f32 {
                    // getOutputs：按几率出；四个产物格能放下才出
                    let outs: Vec<Stack> = r.outs.iter().filter(|o| self.lv.float() < o.1).map(|o| o.0.clone()).collect();
                    let items = &self.lv.entities[&m].items;
                    let mut used = [false; 4];
                    let mut fit = 0;
                    for o in &outs {
                        for j in 3..7 {
                            let e = items[j].clone();
                            if e.is_none() && !used[j - 3] || e.clone().is_some_and(|e| e.same(o) && e.count as u32 + o.count as u32 <= e.max() as u32) {
                                fit += 1;
                                if e.is_none() {
                                    used[j - 3] = true;
                                }
                                break;
                            }
                        }
                    }
                    if fit >= outs.len() {
                        let items = &mut self.entity(m).items;
                        for o in outs {
                            for j in 3..7 {
                                match items[j].clone() {
                                    None => {
                                        items[j] = Some(o);
                                        break;
                                    }
                                    Some(e) if e.same(&o) && e.count as u32 + o.count as u32 <= e.max() as u32 => {
                                        items[j] = e.with(e.count + o.count);
                                        break;
                                    }
                                    _ => {}
                                }
                            }
                        }
                        v[0] = 0f32.to_bits() as i32;
                        consume = true;
                        self.lv.mark(m);
                    }
                } else {
                    v[0] = (growth(&v) + GROWTH_MOD * fert_mod(&v)).to_bits() as i32;
                    consume = true;
                    if self.lv.time % 32 == ((m.x ^ m.z) & 31) as u64 {
                        self.lv.mark(m);
                    }
                }
                if consume {
                    self.tech(m).energy -= CONSUMPTION;
                    v[1] -= 1;
                    if v[3] == 0 {
                        v[3] = 1;
                        self.lv.mark(m);
                    }
                }
            } else {
                v[0] = 0;
                if v[3] != 0 {
                    v[3] = 0;
                    self.lv.mark(m);
                }
            }
            // 肥用完了：喝一口水，再吃一个肥料
            if v[1] <= 0 && self.tech(m).tanks[0].amount >= FLUID {
                let mut fm = 1.0f32;
                self.tech(m).tanks[0].drain(FLUID, true);
                if let Some(f) = self.lv.entities[&m].items[2].clone() {
                    let k = fertilizer(&f);
                    if k > 0.0 {
                        fm *= k;
                        self.entity(m).items[2] = f.with(f.count - 1);
                    }
                }
                v[2] = fm.to_bits() as i32;
                v[1] = FERTILIZER;
                self.lv.mark(m);
            }
        } else {
            v[0] = 0;
        }
        self.tech(m).v = v;
        // 每 8 刻往中间那格背后的物品栏推（从它朝着罩子的那一面进）
        if self.lv.time % 8 == 0 {
            let f = facing_of(id);
            let target = m + IVec3::Y + vec(opposite(f));
            if !self.is_container(target) && !matches!(tk(self.get(target)), Tk::Conveyor(_)) {
                return;
            }
            for j in 3..7 {
                let Some(s) = self.lv.entities[&m].items[j].clone() else { continue };
                let n = s.count.min(16);
                let left = self.put_into(target, f, Stack { count: n, ..s.clone() }).map_or(0, |x| x.count);
                let gone = n - left;
                if gone > 0 {
                    self.entity(m).items[j] = s.with(s.count - gone);
                    self.lv.mark(m);
                }
            }
        }
    }

    /// 物品口：主方块不在侧轴上的面进肥料（inputHandler）；中间那格背面出产物（outputHandler）。
    pub(crate) fn cloche_ports(&self, p: IVec3, id: BlockId, side: usize) -> Vec<(IVec3, usize)> {
        let f = facing_of(id);
        let side_axis = horizontal(side) && side / 2 != f / 2;
        match part(id) {
            0 if !side_axis => vec![(p, 2)],
            1 if side == opposite(f) => (3..7).map(|i| (p - IVec3::Y, i)).collect(),
            _ => Vec::new(),
        }
    }

    /// 液体口：主方块不在侧轴上的面。
    pub(crate) fn cloche_fluid_port(&self, id: BlockId, side: usize) -> bool {
        let f = facing_of(id);
        part(id) == 0 && !(horizontal(side) && side / 2 != f / 2)
    }

    pub(crate) fn cloche_fill(&mut self, p: IVec3, side: usize, fs: Fs, exec: bool) -> i32 {
        let id = self.get(p);
        if !self.cloche_fluid_port(id, side) || !fluid_ok(fs.fluid) {
            return 0;
        }
        self.cloche_prepare(p);
        let n = self.tech(p).tanks[0].fill(fs, TANK, exec);
        if n > 0 && exec {
            self.lv.mark(p);
        }
        n
    }

    pub(crate) fn cloche_drain(&mut self, p: IVec3, side: usize, max: i32, exec: bool) -> Fs {
        let id = self.get(p);
        if !self.cloche_fluid_port(id, side) {
            return Fs::default();
        }
        self.cloche_prepare(p);
        let f = self.tech(p).tanks[0].drain(max, exec);
        if !f.is_empty() && exec {
            self.lv.mark(p);
        }
        f
    }

    /// 电口：最下面和最上面那格，哪一面都行（isEnergyPort），存在主方块。
    pub(crate) fn cloche_receive(&mut self, p: IVec3, id: BlockId, amount: i32, simulate: bool) -> i32 {
        if part(id) == 1 {
            return 0;
        }
        let m = self.cloche_master(p, id);
        let t = self.tech(m);
        let got = (ENERGY - t.energy).min((amount as i64).min(ENERGY_IN)).max(0);
        if !simulate {
            t.energy += got;
        }
        got as i32
    }
}
