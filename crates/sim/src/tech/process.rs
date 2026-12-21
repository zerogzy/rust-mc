//! 沉浸工程带电多方块的加工队列（MultiblockProcessor / MultiblockProcess / InWorld / InMachine）、
//! 平均电量（AveragingEnergyStorage）、红石控制口（RedstoneControl.RSState）、往外吐东西（DroppingMultiblockOutput）。
//!
//! 队列存在主方块的 tech.procs；配方按机器各自的列表（recipe.rs）的序号存，打包/拆包这种现算的配方把产物直接存进去。

use super::fluid::Fs;
use super::machine::Mb;
use super::recipe::{FIng, Ing};
use crate::item::Stack;
use crate::place::Edits;
use glam::IVec3;
use serde::{Deserialize, Serialize};
use world::BlockId;
use world::blocks::reg;

/// 一条加工（MultiblockProcess）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proc {
    /// 配方序号；-1 = 金属压床打包/拆包（out、items 里是现算的）。
    pub r: i32,
    #[serde(default)]
    pub tick: i32,
    /// extraProcessTicks（-1 = 还没定）。
    #[serde(default = "neg")]
    pub extra: i32,
    /// 在机器外面走的（InWorld）：放进去的东西。
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "stacks")]
    pub items: Vec<Stack>,
    /// 打包/拆包的产物。
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "stacks")]
    pub out: Vec<Stack>,
    /// 在机器里的（InMachine）：原料格、各格扣多少、原料罐。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amounts: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tanks: Vec<u8>,
    /// 电弧炉：副产物掷骰子的种子（ArcFurnaceProcess.seed）。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub seed: u64,
    #[serde(skip)]
    pub clear: bool,
}

fn neg() -> i32 {
    -1
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

impl Proc {
    pub fn in_world(r: i32, items: Vec<Stack>) -> Self {
        Proc { r, tick: 0, extra: -1, items, out: Vec::new(), slots: Vec::new(), amounts: Vec::new(), tanks: Vec::new(), seed: 0, clear: false }
    }

    pub fn in_machine(r: i32, slots: Vec<u8>) -> Self {
        Proc { r, tick: 0, extra: -1, items: Vec::new(), out: Vec::new(), slots, amounts: Vec::new(), tanks: Vec::new(), seed: 0, clear: false }
    }
}

/// 物品按名字存（编号换版本会变）。
mod stacks {
    use crate::item::Stack;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(v: &[Stack], s: S) -> Result<S::Ok, S::Error> {
        v.iter().map(|x| (world::name_of(x.id), x.count, x.damage)).collect::<Vec<_>>().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Stack>, D::Error> {
        let v: Vec<(String, u8, u16)> = Vec::deserialize(d)?;
        Ok(v.into_iter().filter_map(|(n, c, dmg)| Some(Stack { damage: dmg, ..Stack::named(&n, c)? })).collect())
    }
}

/// 机器配方（MultiblockRecipe）统一的样子。
#[derive(Clone, Debug, Default)]
pub struct MRec {
    /// getItemInputs。
    pub inputs: Vec<Ing>,
    pub fluid_in: Vec<FIng>,
    /// 一定出的（getItemOutputs）。
    pub out: Vec<Stack>,
    /// 有几率出的（StackWithChance）。
    pub chance: Vec<(Stack, f32)>,
    pub fluid_out: Vec<Fs>,
    /// getTotalProcessTime / getTotalProcessEnergy。
    pub time: i32,
    pub energy: i32,
    /// getMultipleProcessTicks。
    pub multi: i32,
}

impl MRec {
    /// LevelDependentData：(maxTicks, energyPerTick)。
    pub fn ticks(&self) -> (i32, i32) {
        let t = self.time.max(1);
        (t, self.energy / t)
    }
}

/// 机器各自要的（ProcessContext）。
pub(crate) struct Ctx {
    /// 往外吐（DroppingMultiblockOutput）的位置和面（模板坐标）。
    pub drop: Option<(IVec3, IVec3)>,
    /// InMachine：产物格、产物罐。
    pub out_slots: &'static [usize],
    pub out_tanks: &'static [usize],
    pub tank_caps: &'static [i32],
    /// 队列最长、两条之间至少隔多少（按前一条走到几成）、每刻最多走几条。
    pub max_queue: usize,
    pub min_delay: fn(i32) -> f32,
    pub per_tick: usize,
}

impl Edits<'_> {
    /// AveragingEnergyStorage.receiveEnergy（主方块）。
    pub(crate) fn mb_receive(&mut self, m: IVec3, cap: i64, amount: i32, simulate: bool) -> i32 {
        let t = self.tech(m);
        let got = (cap - t.energy).min(amount as i64).max(0);
        if !simulate {
            t.energy += got;
            t.avg[2] += amount;
        }
        got as i32
    }

    /// AveragingEnergyStorage.extractEnergy。
    pub(crate) fn mb_extract(&mut self, m: IVec3, amount: i32, simulate: bool) -> i32 {
        let t = self.tech(m);
        let got = t.energy.min(amount as i64).max(0);
        if !simulate {
            t.energy -= got;
            t.avg[3] += amount;
        }
        got as i32
    }

    /// RedstoneControl.RSState.isEnabled：口上有信号 == rsEnablesMachine（v7）。
    pub(crate) fn mb_rs_enabled(&self, m: IVec3, id: BlockId, ports: &[IVec3]) -> bool {
        let inverted = self.tech_ref(m).is_some_and(|t| t.v[7] != 0);
        let has = ports.iter().any(|&p| self.mb_abs(m, id, p).is_some_and(|q| reg().same_block(self.get(q), id) && self.signal(q) > 0));
        inverted == has
    }

    /// MultiblockProcessor.tickServer。返回这一刻有没有在干活。
    pub(crate) fn proc_tick(&mut self, m: IVec3, id: BlockId, k: Mb, can_work: bool) -> bool {
        // updateAverage
        {
            let a = &mut self.tech(m).avg;
            a[0] = (a[0] as f64 * 0.5 + a[2] as f64 * 0.5).round() as i32;
            a[1] = (a[1] as f64 * 0.5 + a[3] as f64 * 0.5).round() as i32;
            (a[2], a[3]) = (0, 0);
        }
        if !can_work {
            return false;
        }
        let ctx = k.ctx();
        let mut ticked = false;
        let mut i = 0;
        let mut n = 0;
        while i < self.tech(m).procs.len() && n < ctx.per_tick {
            n += 1;
            let mut p = std::mem::replace(&mut self.tech(m).procs[i], Proc::in_world(0, Vec::new()));
            if self.proc_can(m, k, &ctx, &p) {
                let pre = p.tick;
                self.proc_do(m, id, k, &ctx, &mut p);
                if k == Mb::Mixer {
                    self.mixer_convert(m, &p, pre);
                }
                if k == Mb::Bottling {
                    self.bottling_transform(m, &mut p);
                }
                ticked = true;
            }
            let clear = p.clear;
            self.tech(m).procs[i] = p;
            if clear {
                self.tech(m).procs.remove(i);
            } else {
                i += 1;
            }
        }
        ticked
    }

    /// MultiblockProcess.canProcess。
    fn proc_can(&mut self, m: IVec3, k: Mb, ctx: &Ctx, p: &Proc) -> bool {
        if k == Mb::Mixer {
            return self.mixer_can(m, p);
        }
        let Some(r) = k.recipe(p) else { return true };
        let (_, per) = r.ticks();
        if self.mb_extract(m, per, true) != per {
            return false;
        }
        if p.items.is_empty() || !p.slots.is_empty() {
            // InMachine：产物格放得下、产物罐装得下
            let be = self.lv.entities.get(&m);
            let outs = if k == Mb::ArcFurnace {
                let input = p.slots.first().and_then(|&s| be.and_then(|b| b.items.get(s as usize).copied().flatten()));
                super::recipe::arc_output(p.r as usize, p.seed, input.as_ref())
            } else {
                r.out.to_vec()
            };
            for o in &outs {
                let ok = ctx.out_slots.iter().any(|&s| match be.and_then(|b| b.items.get(s).copied().flatten()) {
                    None => true,
                    Some(c) => c.same(o) && c.count as u32 + o.count as u32 <= 64,
                });
                if !ok {
                    return false;
                }
            }
            let tanks = self.tech_ref(m).map(|t| t.tanks.clone()).unwrap_or_default();
            for f in &r.fluid_out {
                let ok = ctx.out_tanks.iter().any(|&t| tanks.get(t).is_some_and(|tk| tk.clone().fill(*f, ctx.tank_caps[t], false) == f.amount));
                if !ok {
                    return false;
                }
            }
        } else if !r.fluid_out.is_empty() {
            // InWorld.canOutputFluid = false
            return false;
        }
        self.mb_can_extra(m, k, p)
    }

    /// MultiblockProcess.doProcessTick（+ InMachine 先看原料还在不在）。
    fn proc_do(&mut self, m: IVec3, id: BlockId, k: Mb, ctx: &Ctx, p: &mut Proc) {
        let Some(r) = k.recipe(p) else {
            p.clear = true;
            return;
        };
        if !p.slots.is_empty() && k.check_items() {
            let items = self.lv.entities.get(&m).map(|b| b.items.clone()).unwrap_or_default();
            let query: Vec<Option<Stack>> = p.slots.iter().map(|&s| items.get(s as usize).copied().flatten()).collect();
            if !super::recipe::match_list(&r.inputs, &query) {
                p.clear = true;
                return;
            }
        }
        let (max, per) = r.ticks();
        self.mb_extract(m, per, false);
        p.tick += 1;
        if p.extra < 0 {
            p.extra = r.multi;
        }
        if p.extra >= 0 {
            let t = self.tech(m);
            let (ins, ext) = (t.avg[0], t.avg[1]);
            if ins < ext {
                p.extra = (p.extra - 1).max(0);
            } else if ins > ext {
                p.extra = r.multi.min(p.extra + 1);
            }
            let stored = t.energy as i32;
            let possible = p.extra.min(max - p.tick).min((ins / per.max(1)).min(stored / per.max(1)));
            if possible > 0 && per > 0 {
                self.mb_extract(m, per * possible, false);
                p.tick += possible;
            }
        }
        if p.tick >= max {
            self.proc_finish(m, id, k, ctx, p, &r);
        }
    }

    /// processFinish：产物出去、原料扣掉；InWorld 剩下的接着做。
    fn proc_finish(&mut self, m: IVec3, id: BlockId, k: Mb, ctx: &Ctx, p: &mut Proc, r: &MRec) {
        let mut outs = r.out.clone();
        if k == Mb::ArcFurnace {
            // ArcFurnaceProcess.getRecipeItemOutputs：按种子算好的（canProcess 看的也是这一份）
            let input = p.slots.first().and_then(|&s| self.lv.entities.get(&m)?.items.get(s as usize).copied().flatten());
            outs = super::recipe::arc_output(p.r as usize, p.seed, input.as_ref());
        } else {
            for &(s, c) in &r.chance {
                if self.lv.float() < c {
                    outs.push(s);
                }
            }
        }
        let in_world = p.slots.is_empty() && !p.items.is_empty();
        for o in outs {
            if in_world {
                self.mb_drop(m, id, ctx, o);
            } else {
                let be = self.entity(m);
                for &s in ctx.out_slots {
                    match be.items[s] {
                        None => {
                            be.items[s] = Some(o);
                            break;
                        }
                        Some(c) if c.same(&o) && c.count as u32 + o.count as u32 <= 64 => {
                            be.items[s] = c.with(c.count + o.count);
                            break;
                        }
                        _ => {}
                    }
                }
            }
        }
        if !in_world {
            let caps = ctx.tank_caps;
            let t = self.tech(m);
            for f in &r.fluid_out {
                for &i in ctx.out_tanks {
                    if t.tanks[i].clone().fill(*f, caps[i], false) == f.amount {
                        t.tanks[i].fill(*f, caps[i], true);
                        break;
                    }
                }
            }
        }
        self.mb_on_finish(m, k, p);
        p.clear = true;
        if in_world {
            // MultiblockProcessInWorld.processFinish：一叠里剩下的再来一遍
            for s in p.items.iter_mut() {
                let size = r.inputs.iter().find(|g| g.test_size(s)).map_or(-1, |g| g.count as i32);
                if size > 0 && s.count as i32 > size {
                    s.count -= size as u8;
                    p.tick = 0;
                    p.clear = false;
                }
            }
        } else {
            // InMachine：扣原料
            let be = self.entity(m);
            if !p.amounts.is_empty() && p.amounts.len() == p.slots.len() {
                for (&s, &a) in p.slots.iter().zip(&p.amounts) {
                    if a > 0 {
                        let x = &mut be.items[s as usize];
                        *x = x.and_then(|c| c.with(c.count.saturating_sub(a)));
                    }
                }
            } else {
                for g in &r.inputs {
                    let mut need = g.count;
                    for &s in &p.slots {
                        let x = &mut be.items[s as usize];
                        if let Some(c) = *x
                            && g.test_size(&c)
                        {
                            let taken = c.count.min(need);
                            *x = c.with(c.count - taken);
                            need -= taken;
                            if need == 0 {
                                break;
                            }
                        }
                    }
                }
            }
            let t = self.tech(m);
            for g in &r.fluid_in {
                let mut need = g.amount;
                for &i in &p.tanks {
                    let tk = &mut t.tanks[i as usize];
                    if !tk.is_empty() && g.kind_ok(tk.fluid) {
                        let taken = tk.amount.min(need);
                        tk.drain(taken, true);
                        need -= taken;
                        if need <= 0 {
                            break;
                        }
                    }
                }
            }
        }
    }

    /// DroppingMultiblockOutput.insertOrDrop：先往那一格的容器里放，放不下掉在那里。
    pub(crate) fn mb_drop(&mut self, m: IVec3, id: BlockId, ctx: &Ctx, s: Stack) {
        if let Some(d) = ctx.drop {
            self.mb_drop_at(m, id, d, s);
        }
    }

    /// 往模板里 `at` 那一格（从 `face` 那面）放，放不下掉在那里。
    pub(crate) fn mb_drop_at(&mut self, m: IVec3, id: BlockId, (at, face): (IVec3, IVec3), s: Stack) {
        let (Some(q), Some(side)) = (self.mb_abs(m, id, at), self.mb_dir(m, id, face)) else { return };
        let left = if self.is_container(q) { self.put_into(q, side, s) } else { Some(s) };
        if let Some(s) = left {
            self.lv.events.push(crate::level::Event::Pop { pos: q, stack: s });
        }
    }

    /// MultiblockProcessor.addProcessToQueue（不叠加的）。
    pub(crate) fn proc_add(&mut self, m: IVec3, k: Mb, p: Proc, simulate: bool, stack: bool) -> bool {
        let ctx = k.ctx();
        let queue = &mut self.tech(m).procs;
        if stack && !p.items.is_empty() {
            for cur in queue.iter_mut() {
                if cur.r == p.r && !cur.items.is_empty() && cur.out == p.out {
                    let ok = cur.items.iter().all(|o| p.items.iter().all(|i| !(o.same(i) && o.count as u32 + i.count as u32 > crate::item::max_stack(o.id) as u32)));
                    if ok {
                        if !simulate {
                            for o in cur.items.iter_mut() {
                                if let Some(i) = p.items.iter().find(|i| o.same(i)) {
                                    o.count += i.count;
                                }
                            }
                        }
                        return true;
                    }
                }
            }
        }
        if queue.len() >= ctx.max_queue {
            return false;
        }
        if let Some(prev) = queue.last() {
            let max = k.recipe(prev).map_or(20, |r| r.ticks().0);
            if (prev.tick as f32 / max as f32) < (ctx.min_delay)(max) {
                return false;
            }
        }
        if !simulate {
            queue.push(p);
        }
        true
    }
}
