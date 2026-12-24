//! 森罗物语：厨房 / 烧烤 / 酒馆。照 Kaleidoscope Cookery / Grilling / Tavern 的方块类写。

use super::btag;
use crate::item::Stack;
use crate::level::{Kind, kind};
use crate::place::*;
use crate::rules::rules;
use crate::uses::{Arg, Did, Hand};
use glam::{DVec3, IVec3};
use world::blocks::{opposite, reg};
use world::{AIR, BlockId};

/// NinePart：(x, z, 名字)。
pub(crate) const NINE: [(i32, i32, &str); 9] = [
    (-1, -1, "left_up"), (0, -1, "up"), (1, -1, "right_up"),
    (-1, 0, "left_center"), (0, 0, "center"), (1, 0, "right_center"),
    (-1, 1, "left_down"), (0, 1, "down"), (1, 1, "right_down"),
];

fn nine(id: BlockId) -> (i32, i32) {
    NINE.iter().find(|n| reg().is(id, "part", n.2)).map_or((0, 0), |n| (n.0, n.1))
}

/// 属性的最大值（bites 的上限各个菜不一样）。
fn max_num(id: BlockId, p: &str) -> u32 {
    reg().block(id).props.iter().find(|x| x.name == p).map_or(0, |x| x.values.iter().filter_map(|v| v.parse().ok()).max().unwrap_or(0))
}

fn set_num(id: BlockId, p: &str, v: u32) -> BlockId {
    with(id, p, &v.to_string())
}

/// 森罗作物成熟后右键收的东西（BaseCropBlock.result）。
fn crop_result(id: BlockId) -> Option<&'static str> {
    Some(match reg().block(id).name {
        "tomato_crop" => "cookery_tomato",
        "chili_crop" => "red_chili",
        "lettuce_crop" => "lettuce",
        "rice_crop" => "cookery_rice_panicle",
        _ => return None,
    })
}

impl Edits<'_> {
    pub(crate) fn kc_survives(&self, c: &str, id: BlockId, p: IVec3) -> Option<bool> {
        let under = self.get(p + vec(DOWN));
        let lit = self.raw_light(p) >= 8 || self.world.light(p)[0] >= 15;
        Some(match c {
            // RiceCropBlock.canSurvive：最下一格种在耕地 / 稻田土上且泡着水，上两格叠在下面那格上
            "KcRiceCropBlock" => {
                lit && match num(id, "location") {
                    0 => (kind(under) == Kind::Farmland || btag(under, "kaleidoscope_cookery:rice_plantable")) && on(id, "waterlogged"),
                    l => kind(under) == Kind::KcRice && num(under, "location") == l - 1,
                }
            }
            "KcTeaTreeBlock" => tag(under, "substrate_overworld"),
            _ => return self.kc_deco_survives(c, id, p),
        })
    }

    pub(crate) fn kc_placement(&self, id: BlockId, c: &Ctx) -> Option<Option<BlockId>> {
        let p = c.pos;
        Some(match kind(id) {
            // PotBlock.getStateForPlacement：朝着人；下面不是实心面就带个锅架
            Kind::KcPot => {
                let s = withb(face(id, opposite(c.facing())), "waterlogged", reg().state(self.get(p)).water());
                Some(withb(s, "has_base", !self.sturdy(p + vec(DOWN), UP, world::blocks::Support::Full)))
            }
            // 从下面点上去且上面能挂：挂链子；不然下面不实心就带锅架
            Kind::KcStockpot => {
                let s = withb(face(id, opposite(c.facing())), "waterlogged", reg().state(self.get(p)).water());
                if c.u.face == DOWN && self.center(p + vec(UP), DOWN) {
                    Some(withb(s, "has_chains", true))
                } else {
                    Some(withb(s, "has_base", !self.sturdy(p + vec(DOWN), UP, world::blocks::Support::Full)))
                }
            }
            // SteamerBlock.getStateForPlacement：叠在半个上面就成整个
            Kind::KcSteamer => {
                let here = self.get(p);
                let s = if kind(here) == Kind::KcSteamer {
                    withb(here, "half", false)
                } else {
                    withb(face(id, opposite(c.facing())), "waterlogged", reg().state(here).water())
                };
                Some(withb(s, "has_base", !self.falls_through(p + vec(DOWN)) && self.steamer_base(p)))
            }
            Kind::KcStove | Kind::KcBite => Some(face(id, opposite(c.facing()))),
            // 左半那格也得放得下
            Kind::KcBite2 => {
                let f = opposite(c.facing());
                self.replaceable(self.get(p + vec(cw(f))), c).then(|| with(face(id, f), "position", "1"))
            }
            Kind::KcBite9 | Kind::KcMill => {
                let ok = NINE.iter().all(|n| self.replaceable(self.get(p + IVec3::new(n.0, 0, n.1)), c));
                ok.then(|| with(face(id, opposite(c.facing())), "part", "center"))
            }
            Kind::KcOilPot => Some(withb(face(id, opposite(c.facing())), "waterlogged", reg().state(self.get(p)).water())),
            Kind::KcBasin => Some(withb(id, "waterlogged", reg().state(self.get(p)).water())),
            Kind::KcRice => {
                let water = reg().state(self.get(p)).water();
                let room = p.y + 2 < world::WORLD_HEIGHT && self.get(p + vec(UP)) == AIR && self.get(p + vec(UP) * 2) == AIR;
                (water && room).then(|| withb(id, "waterlogged", true))
            }
            _ => return self.kc_deco_placement(id, c),
        })
    }

    pub(crate) fn kc_shape(&self, id: BlockId, p: IVec3, d: usize, n: BlockId) -> Option<BlockId> {
        Some(match kind(id) {
            // 上面进水就灭（原版还放个灭火声，这里只改状态）
            Kind::KcStove if d == UP && on(id, "lit") && reg().state(n).water() => withb(id, "lit", false),
            // 1×2 的菜：另一半没了就跟着没，被吃了几口跟着抄
            Kind::KcBite2 => {
                let f = facing_of(id);
                let pos = num(id, "position");
                let side = if pos == 0 { opposite(cw(f)) } else { cw(f) };
                if d != side {
                    return None;
                }
                if reg().state(n).block != reg().state(id).block || facing_of(n) != f || num(n, "position") == pos {
                    AIR
                } else if num(n, "bites") != num(id, "bites") {
                    set_num(id, "bites", num(n, "bites"))
                } else {
                    return None;
                }
            }
            // 3×3 的冷切火腿：九格里哪格没了整盘都没（原版在 playerWillDestroy 里一起拆，掉落只在中间那格）
            Kind::KcBite9 | Kind::KcMill => {
                let (x, z) = nine(id);
                let q = IVec3::new(x, 0, z) + vec(d);
                let inside = q.x.abs() <= 1 && q.z.abs() <= 1 && q.y == 0;
                if inside && reg().state(n).block != reg().state(id).block { AIR } else { return None }
            }
            // StockpotBlock.updateShape：下面变了 / 上面变了重新看挂链子还是带锅架
            Kind::KcStockpot if d == DOWN && !on(id, "has_chains") || d == UP && !on(id, "has_base") => {
                let chains = self.center(p + vec(UP), DOWN);
                withb(withb(id, "has_chains", chains), "has_base", !self.sturdy(p + vec(DOWN), UP, world::blocks::Support::Full))
            }
            // SteamerBlock.updateShape：底下变了重看锅架；上面又摞了一个就没盖子
            Kind::KcSteamer if d == DOWN => withb(id, "has_base", !self.falls_through(p + vec(DOWN)) && self.steamer_base(p)),
            Kind::KcSteamer if d == UP && kind(n) == Kind::KcSteamer && on(id, "has_lid") => withb(id, "has_lid", false),
            Kind::KcPot if d == DOWN => withb(id, "has_base", !self.sturdy(p + vec(DOWN), UP, world::blocks::Support::Full)),
            _ => return self.kc_deco_shape(id, p, d, n),
        })
    }

    /// 水稻三格的龄数一起变（原模组靠 updateShape 从下往上抄）。
    fn rice_age(&mut self, bottom: IVec3, age: u32) {
        for l in 0..3 {
            let q = bottom + vec(UP) * l;
            let s = self.get(q);
            if kind(s) == Kind::KcRice && num(s, "location") == l as u32 {
                self.set(q, set_num(s, "age", age));
            }
        }
    }

    pub(crate) fn kc_random_tick(&mut self, p: IVec3, id: BlockId) -> bool {
        match kind(id) {
            Kind::KcTeapot => self.teapot_drip_check(p),
            Kind::KcStove => {
                if on(id, "lit") && self.raining_at(p + vec(UP)) {
                    self.set(p, withb(id, "lit", false));
                    self.lv.sound(p, "block.fire.extinguish", 1.0, 1.0);
                }
            }
            Kind::KcRice => {
                if num(id, "location") != 0 {
                    return true;
                }
                if self.lv.is_night() {
                    let (v, pitch) = (self.float() * 0.2 + 0.2, self.float() * 0.1 + 0.9);
                    self.food_sound(p + vec(UP), "cookery.block.paddy", v, pitch);
                }
                let age = num(id, "age");
                if self.raw_light(p) >= 9 && age < 7 {
                    // 鱼（rice_growth_booster）帮着长没做：咱们没有鱼
                    let speed = self.growth_speed(p, id) / 2.0;
                    if self.int((25.0 / speed) as i32 + 1) == 0 {
                        self.rice_age(p, age + 1);
                    }
                }
            }
            Kind::KcTea => {
                let age = num(id, "age");
                let same = |e: &Self, d: usize| kind(e.get(p + vec(d))) == Kind::KcTea;
                let row = (same(self, E) || same(self, W)) != (same(self, N) || same(self, S));
                if age < 5 && self.raw_light(p + vec(UP)) >= 9 && self.int(if row { 4 } else { 5 }) == 0 {
                    self.set(p, set_num(id, "age", age + 1));
                }
            }
            _ => return self.kt_random_tick(p, id),
        }
        true
    }

    pub(crate) fn kc_bone_meal(&mut self, p: IVec3, id: BlockId) -> Option<bool> {
        Some(match kind(id) {
            Kind::KcRice => {
                let bottom = p - IVec3::Y * num(id, "location") as i32;
                let age = num(id, "age");
                if age >= 7 {
                    return Some(false);
                }
                let grow = (age + 1 + self.int(2) as u32).min(7);
                self.rice_age(bottom, grow);
                true
            }
            Kind::KcTea => {
                let age = num(id, "age");
                if age >= 5 {
                    return Some(false);
                }
                self.set(p, set_num(id, "age", age + 1));
                true
            }
            _ => return self.kt_bone_meal(p, id),
        })
    }

    /// BaseCropBlock / ChiliCropBlock / TeaTreeBlock.useItemOn：成熟的右键收一份，退回 5 龄（茶树 3 龄）；拿镰刀不收。
    /// 水稻：原模组点哪格就把那格变成 5 龄的最下格（会浮空），这里改成整株退回 5 龄。
    pub(crate) fn use_kc_crop(&mut self, p: IVec3, id: BlockId, h: &Hand) -> Option<Did> {
        if h.held.is_some_and(|s| s.name() == "sickle") {
            return None;
        }
        let (item, back) = match kind(id) {
            Kind::KcTea if num(id, "age") >= 5 => ("fresh_tea_leaves", 3),
            Kind::KcRice if num(id, "age") >= 7 => ("cookery_rice_panicle", 5),
            Kind::Crop if is(id, "KcBaseCropBlock") && num(id, "age") >= 7 => {
                let r = crop_result(id)?;
                (if r == "red_chili" && self.int(5) == 0 { "green_chili" } else { r }, 5)
            }
            _ => return None,
        };
        self.pop(p, Stack::named(item, 1)?);
        self.lv.sound(p, "block.crop.break", 1.0, 1.0);
        if kind(id) == Kind::KcRice {
            self.rice_age(p - IVec3::Y * num(id, "location") as i32, back);
        } else {
            self.set(p, set_num(id, "age", back));
        }
        Some(Did::Done)
    }
}

// ---------------- 炒锅（PotBlock / PotBlockEntity） ----------------
// 存法：items 0..9 下的料、9 炒好的菜；data[0] 状态（0 下料 1 炒 2 好了 3 糊了）、data[1] 倒计时、data[2] 还要翻几下；home.vessel 盛菜用的东西（空 = 用锅铲）。

const POT_PUT: u16 = 1200;
const POT_DONE: u16 = 800;
const POT_BURNT: u16 = 400;

/// 炒锅的配方：先找固定配方（料一样不多一样不少），再找自由配方（同样的料算一份），都没有就是可疑的炒菜。
fn pot_recipe(inputs: &[BlockId]) -> (Stack, String, u16, u16) {
    let mut seen = Vec::new();
    for &i in inputs {
        if !seen.contains(&i) {
            seen.push(i);
        }
    }
    for (t, have) in [("kaleidoscope_cookery:pot", inputs), ("kaleidoscope_cookery:flex_pot", &seen[..])] {
        if let Some(r) = super::recipes(t).iter().find(|r| super::matches(&r.ins, have))
            && let Some(out) = r.out
        {
            let carrier = r.raw["carrier"].get(0).and_then(|v| v.as_str()).unwrap_or("").to_string();
            return (out, carrier, r.int("time", 200) as u16, r.int("stir_fry_count", 3) as u16);
        }
    }
    (Stack::named("suspicious_stir_fry", 1).unwrap(), "bowl".into(), 200, 0)
}

impl Edits<'_> {
    /// IPot.hasHeatSource：下面有 lit 的看点没点着，没有的看 heat_source_blocks_without_lit。
    pub(crate) fn kc_hot(&self, p: IVec3) -> bool {
        let b = self.get(p + vec(DOWN));
        if reg().block(b).has("lit") { on(b, "lit") } else { btag(b, "kaleidoscope_cookery:heat_source_blocks_without_lit") }
    }

    fn kc_puff(&mut self, p: IVec3, kind: &'static str, spread: f64, n: u32) {
        let at = p.as_dvec3() + glam::DVec3::new(0.5, 0.25, 0.5);
        self.lv.puff(kind, at, glam::DVec3::splat(spread), n);
    }

    fn pot_reset(&mut self, p: IVec3) {
        let be = self.entity(p);
        be.items.iter_mut().for_each(|s| *s = None);
        be.data[0] = 0;
        be.data[1] = 0;
        be.data[2] = 0;
        // 森罗烧烤 PotBlockEntityMixin.reset：油的种类、调料一起清掉
        be.data[3] = 0;
        be.total = [0; 4];
        be.home().vessel.clear();
        let id = self.get(p);
        self.set(p, withb(withb(id, "has_oil", false), "show_oil", false));
    }

    fn pot_start(&mut self, p: IVec3) {
        let ins: Vec<BlockId> = self.entity(p).items[..9].iter().flatten().map(|s| s.id).collect();
        let (out, carrier, time, stir) = pot_recipe(&ins);
        let be = self.entity(p);
        be.items[9] = Some(out);
        be.data = [1, time, stir, 0];
        be.home().vessel = carrier;
    }

    pub(crate) fn tick_kc_pot(&mut self, p: IVec3, id: BlockId) {
        if !on(id, "has_oil") || !self.kc_hot(p) {
            return;
        }
        let be = self.entity(p);
        if be.items.len() < 10 {
            be.items.resize(10, None);
        }
        let [status, mut tick, stir, _] = be.data;
        if tick > 0 {
            tick -= 1;
            be.data[1] = tick;
            if tick % 20 == 0 {
                let (v, pitch) = (0.5 + self.float() / 0.5, 0.8 + self.float() / 0.5);
                self.lv.sound(p, "block.fire.ambient", v, pitch);
            }
        }
        let fizz = |e: &mut Self| {
            let pitch = (e.float() - e.float()) * 0.8;
            e.lv.sound(p, "block.fire.extinguish", 1.0, pitch);
        };
        match status {
            0 => {
                if tick % 10 == 0 {
                    self.kc_puff(p, "cooking", 0.2, 1);
                }
                if tick == 0 {
                    if self.entity(p).items[..9].iter().all(|s| s.is_none()) {
                        self.pot_reset(p);
                        fizz(self);
                        self.kc_puff(p, "cooking", 0.33, 8);
                    } else {
                        self.pot_start(p);
                    }
                }
            }
            1 if tick == 0 => {
                fizz(self);
                let be = self.entity(p);
                be.data[0] = 2;
                if stir > 0 {
                    // 没翻够：炒成可疑的菜
                    be.items[9] = Stack::named("suspicious_stir_fry", 1);
                    be.home().vessel = "bowl".into();
                }
                be.data[1] = POT_DONE;
                let id = self.get(p);
                self.set(p, withb(id, "show_oil", false));
            }
            2 => {
                if tick % 10 == 0 {
                    self.kc_puff(p, "cooking", 0.1, 1);
                }
                if tick == 0 {
                    let be = self.entity(p);
                    be.data[0] = 3;
                    be.data[1] = POT_BURNT;
                }
            }
            3 => {
                if tick % 2 == 0 {
                    self.kc_puff(p, "smoke", 0.33, (10 - tick / 5).max(1) as u32);
                }
                if tick == 0 {
                    self.pot_reset(p);
                    fizz(self);
                    self.kc_puff(p, "smoke", 0.33, 8);
                    let n = 1 + self.int(3) as u8;
                    self.pop(p, Stack::named("charcoal", n).unwrap());
                }
            }
            _ => {}
        }
    }

    /// StoveBlock.useItemOn：打火石点着，铲子灭火（厨房铲上的油顺手没了）。
    pub(crate) fn use_kc_stove(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let Some(s) = *h.held else { return Did::Pass };
        let lit = on(id, "lit");
        if !lit && super::itag(s.id, "kaleidoscope_cookery:lit_stove") {
            self.set(p, withb(id, "lit", true));
            let pitch = self.float() * 0.4 + 0.8;
            if s.name() == "fire_charge" {
                self.lv.sound(p, "item.firecharge.use", 1.0, pitch);
                h.spend();
            } else {
                self.lv.sound(p, "item.flintandsteel.use", 1.0, pitch);
                h.wear();
            }
            return Did::Done;
        }
        if lit && super::itag(s.id, "kaleidoscope_cookery:extinguish_stove") {
            if s.name() == "kitchen_shovel" && s.tag & 1 != 0 {
                *h.held = Some(Stack { tag: s.tag & !1, ..s });
            }
            self.set(p, withb(id, "lit", false));
            let pitch = 2.6 + (self.float() - self.float()) * 0.8;
            self.lv.sound(p, "block.fire.extinguish", 0.5, pitch);
            h.wear();
            return Did::Done;
        }
        Did::Pass
    }

    /// OilPotBlockEntity.setOilCount：顺手改 has_oil。
    /// 森罗烧烤 OilPotBlockEntityMixin.setOilType：方块上的 grilling_oil 跟着变，超过容量的砍掉。
    pub(crate) fn set_oil_type(&mut self, p: IVec3, t: u8) {
        let b = self.entity(p);
        b.data[1] = t as u16;
        b.data[0] = b.data[0].min(super::kg::oil_cap(t));
        let id = self.get(p);
        let n = with(id, "grilling_oil", super::kg::OILS[t as usize & 3]);
        if n != id {
            self.set(p, n);
        }
    }

    pub(crate) fn set_oil(&mut self, p: IVec3, n: u16) {
        let n = n.min(super::kg::oil_cap(self.entity(p).data[1] as u8));
        self.entity(p).data[0] = n;
        let id = self.get(p);
        if on(id, "has_oil") != (n > 0) {
            self.set(p, withb(id, "has_oil", n > 0));
        }
        self.analog_changed(p);
    }

    /// OilPotBlock.useItemOn：空手一次倒出最多一组油，拿油往里灌（满 256）。
    pub(crate) fn use_kc_oil_pot(&mut self, p: IVec3, _id: BlockId, h: &mut Hand) -> Did {
        let have = self.entity(p).data[0];
        let ty = self.entity(p).data[1] as u8;
        let name = h.held.map_or("", |s| s.name());
        // 森罗烧烤 OilFillingHandler.onRightClickBlock：油桶往里倒 8 份（同一种油、最多 64）
        if let Some(t) = super::kg::bucket_oil(name) {
            if have <= 56 && (if ty == 0 { have == 0 } else { ty == t }) {
                self.set_oil_type(p, t);
                self.set_oil(p, have + 8);
                let pitch = 0.8 + 0.5 * (have + 8).min(64) as f32 / 64.0;
                self.lv.sound(p, if t == 3 { "item.bucket.empty_lava" } else { "item.bucket.empty" }, 0.9, pitch);
                if !h.creative {
                    *h.held = Stack::named("bucket", 1);
                }
            } else {
                h.say = Some(("message.kaleidoscope_grilling.oil_type_mismatch", vec![]));
            }
            return Did::Done;
        }
        // OilPotBlockMixin：装着烧烤的油时，空手 / 拿动物油都不理（拿油的提示一下）
        if ty != 0 && (name.is_empty() || name == "oil") {
            if !name.is_empty() {
                h.say = Some(("message.kaleidoscope_grilling.oil_type_mismatch", vec![]));
            }
            return Did::Done;
        }
        match *h.held {
            None if have > 0 => {
                let n = have.min(64);
                *h.held = Stack::named("oil", n as u8);
                self.set_oil(p, have - n);
                let pitch = self.float() * 0.2 + 0.8;
                self.lv.sound(p, "block.lantern.hit", 1.0, pitch);
                Did::Done
            }
            Some(s) if s.name() == "oil" && have < 256 => {
                let n = (256 - have).min(s.count as u16);
                self.set_oil(p, have + n);
                if !h.creative {
                    *h.held = s.with(s.count - n as u8);
                }
                let pitch = self.float() * 0.2 + 0.4;
                self.lv.sound(p, "block.lantern.hit", 1.0, pitch);
                Did::Done
            }
            _ => Did::Pass,
        }
    }

    /// EnamelBasinBlock.useItemOn：木棍敲着响；揭盖 / 盖上；灌油（满 32）；厨房铲蘸一下油或者把铲上的油刮回去。
    pub(crate) fn use_kc_basin(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let oil = num(id, "oil_count");
        let held = *h.held;
        let name = held.map_or("", |s| s.name());
        if name == "stick" {
            let pitch = 0.6 + self.float() * 0.2;
            self.lv.sound(p, "block.lantern.break", 2.0, pitch);
            return Did::Done;
        }
        if on(id, "has_lid") {
            self.lv.sound(p, "block.lantern.break", 0.8, 0.8);
            self.set(p, withb(id, "has_lid", false));
            return Did::Done;
        }
        let Some(s) = held else {
            self.lv.sound(p, "block.lantern.break", 0.8, 0.4);
            self.set(p, withb(id, "has_lid", true));
            return Did::Done;
        };
        if name == "oil" {
            if oil >= 32 {
                return Did::Done;
            }
            let n = (32 - oil).min(s.count as u32);
            self.lv.sound(p, "block.honey_block.break", 0.8, 0.8);
            *h.held = s.with(s.count - n as u8);
            self.set(p, set_num(id, "oil_count", oil + n));
            self.analog_changed(p);
            return Did::Done;
        }
        if name != "kitchen_shovel" {
            return Did::Pass;
        }
        let dipped = s.tag & 1 != 0;
        if dipped && oil < 32 || !dipped && oil > 0 {
            self.lv.sound(p, "block.honey_block.break", 0.8, if dipped { 0.8 } else { 1.2 });
            *h.held = Some(Stack { tag: s.tag ^ 1, ..s });
            self.set(p, set_num(id, "oil_count", if dipped { oil + 1 } else { oil - 1 }));
            self.analog_changed(p);
        }
        Did::Done
    }

    /// FoodBiteBlock.useWithoutItem / eat：吃一口；吃光了再点一下收盘子（掉碗等）。
    pub(crate) fn eat_kc_bite(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        // 3×3 的都按中间那格算
        let (x, z) = if kind(id) == Kind::KcBite9 { nine(id) } else { (0, 0) };
        let c = p - IVec3::new(x, 0, z);
        let id = self.get(c);
        if !matches!(kind(id), Kind::KcBite | Kind::KcBite2 | Kind::KcBite9) {
            return Did::Pass;
        }
        let bites = num(id, "bites");
        if bites >= max_num(id, "bites") {
            // 3×3 的旁边八格跟着形状更新没掉（不掉东西）
            self.destroy(c, id, None, true);
            return Did::Done;
        }
        let Some(f) = crate::vitals::bite_food(reg().block(id).name) else { return Did::Pass };
        if !h.hungry && !f.always {
            return Did::Pass;
        }
        h.ate = Some(f);
        let pitch = self.float() * 0.1 + 0.9;
        self.lv.sound(c, "entity.generic.eat", 0.5, pitch);
        self.set(c, set_num(id, "bites", bites + 1));
        Did::Done
    }

    /// PotBlock.useItemOn。
    pub(crate) fn use_kc_pot(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        if self.entity(p).items.len() < 10 {
            self.entity(p).items.resize(10, None);
        }
        let held = *h.held;
        let name = held.map_or("", |s| s.name());
        // 森罗烧烤 SeasoningHandler：拿特制调料点锅，记下调料（盛出来的菜带上）
        if name == "special_seasoning" {
            return self.season_pot(p, h);
        }
        let shovel = held.is_some_and(|s| super::itag(s.id, "kaleidoscope_cookery:kitchen_shovel"));
        let hot = self.kc_hot(p);
        let status = self.entity(p).data[0];
        // 取料：空手或拿着碗、桶、瓶子
        if (held.is_none() || held.is_some_and(|s| super::itag(s.id, "kaleidoscope_cookery:ingredient_container"))) && status == 0 {
            let last = self.entity(p).items[..9].iter().rposition(|s| s.is_some());
            if let Some(i) = last {
                let s = self.entity(p).items[i].unwrap();
                let need = rules().remainder(s.id);
                let ok = match need {
                    None => true,
                    Some(c) if held.is_some_and(|x| x.id == c.id) => {
                        h.spend();
                        true
                    }
                    Some(c) => {
                        h.say = Some(("tip.kaleidoscope_cookery.kitchen.remove_ingredient.need_container", vec![Arg::Item(c.id)]));
                        false
                    }
                };
                if ok {
                    self.entity(p).items[i] = None;
                    h.give.push(s);
                    if hot {
                        h.hurt = (crate::vitals::Cause::InFire, 1.0);
                    }
                    return Did::Done;
                }
            }
        }
        // 盛菜
        if status == 2 || status == 3 {
            let out = if status == 2 { self.entity(p).items[9] } else { Stack::named("dark_cuisine", 1) };
            // 森罗烧烤 PotBlockEntityMixin.takeOutProduct：盛出来是热的（看刷的什么油），带上撒的调料
            let ty = self.entity(p).data[3];
            let out = out.map(|o| if status == 2 { self.serve_hot(p, o, match ty { 3 => 600, 4 => 1200, _ => 60 }) } else { o });
            let carrier = self.entity(p).home().vessel.clone();
            if let Some(out) = out {
                if carrier.is_empty() {
                    if shovel && h.shift {
                        h.give.push(out);
                        self.pot_reset(p);
                        return Did::Done;
                    }
                    if !shovel {
                        if hot {
                            h.hurt = (crate::vitals::Cause::InFire, 1.0);
                        }
                        h.say = Some(("tip.kaleidoscope_cookery.pot.need_kitchen_shovel", vec![]));
                    }
                } else if name == carrier {
                    let have = held.map_or(0, |s| s.count);
                    if have < out.count && !h.creative {
                        h.say = Some(("tip.kaleidoscope_cookery.pot.carrier_count_not_enough", vec![Arg::Num(out.count as i32), Arg::Item(held.unwrap().id)]));
                    } else {
                        for _ in 0..out.count {
                            h.spend();
                        }
                        h.give.push(out);
                        self.pot_reset(p);
                        return Did::Done;
                    }
                } else if !shovel {
                    if hot {
                        h.hurt = (crate::vitals::Cause::InFire, 1.0);
                    }
                    if let Some(c) = reg().item(&carrier) {
                        h.say = Some(("tip.kaleidoscope_cookery.pot.need_carrier", vec![Arg::Item(c)]));
                    }
                }
            }
        }
        if !hot {
            h.say = Some(("tip.kaleidoscope_cookery.pot.need_lit_stove", vec![]));
            return Did::Done;
        }
        if !on(id, "has_oil") {
            let oil = held.is_some_and(|s| super::itag(s.id, "kaleidoscope_cookery:oil"));
            let shovel_oil = shovel && held.is_some_and(|s| s.tag & 1 != 0);
            let pot_oil = name == "oil_pot" && held.is_some_and(|s| super::kg::oil_count(s.tag) > 0);
            if oil || shovel_oil || pot_oil {
                // 森罗烧烤 PotBlockEntityMixin.onPlaceOil：记着刷的什么油（1 动物油、2 菜籽油、3 秘制、4 特级）
                let ty = if pot_oil { held.map_or(0, |s| super::kg::oil_type(s.tag)) } else { 0 };
                if oil {
                    h.spend();
                } else if let Some(s) = held {
                    let t = if shovel_oil { s.tag & !1 } else { super::kg::oil_tag(super::kg::oil_count(s.tag) - 1, ty) };
                    *h.held = Some(Stack { tag: t, ..s });
                }
                let be = self.entity(p);
                be.data[3] = ty as u16 + 1;
                be.data[1] = POT_PUT;
                self.set(p, withb(withb(id, "has_oil", true), "show_oil", true));
                let pitch = (self.float() - self.float()) * 0.8;
                self.lv.sound(p, "block.fire.extinguish", 1.0, pitch);
                self.lv.puff("smoke", p.as_dvec3() + glam::DVec3::new(0.5, 0.4, 0.5), glam::DVec3::splat(0.33), 10);
                return Did::Done;
            }
            h.say = Some(("tip.kaleidoscope_cookery.pot.need_oil", vec![]));
            return Did::Done;
        }
        if shovel {
            if self.float() < 0.25 && h.wear() {
                let pitch = 0.8 + self.float() * 0.4;
                self.lv.sound(p, "entity.item.break", 0.8, pitch);
            }
            self.kc_puff(p, "cooking", 0.33, 1);
            let be = self.entity(p);
            if be.data[0] == 0 && be.items[..9].iter().any(|s| s.is_some()) {
                self.pot_start(p);
            } else if be.data[0] == 1 && be.data[2] > 0 {
                be.data[2] -= 1;
            }
            let pitch = 1.0 + (self.float() - self.float()) * 0.8;
            self.lv.sound(p, "block.fire.extinguish", 0.5, pitch);
            return Did::Done;
        }
        // 下料
        let Some(s) = held else { return Did::Pass };
        if status != 0 || super::itag(s.id, "kaleidoscope_cookery:ingredient_blocklist") {
            return Did::Pass;
        }
        let be = self.entity(p);
        let Some(i) = be.items[..9].iter().position(|x| x.is_none()) else { return Did::Pass };
        be.items[i] = Some(s.with(1).unwrap());
        if let Some(c) = rules().remainder(s.id) {
            h.give.push(c);
        }
        h.spend();
        self.lv.sound(p, "block.lantern.place", 1.0, 0.5);
        Did::Done
    }

    // ---------------- 汤锅（StockpotBlock / StockpotBlockEntity） ----------------
    // 物品：0..9 料，9 成品，10 锅盖；data：状态（0 空 1 有汤底 2 炖着 3 好了）、剩几刻、还能盛几碗、汤底；home.recipe = 配方号 + 1，home.vessel = 盛的容器

    pub(crate) fn tick_kc_stockpot(&mut self, p: IVec3, id: BlockId) {
        let be = self.entity(p);
        if be.items.len() < 11 {
            be.items.resize(11, None);
        }
        let [status, tick, _, base] = be.data;
        if status == 0 || !self.kc_hot(p) {
            return;
        }
        let lid = on(id, "has_lid");
        if self.lv.time % 15 == 0 {
            let (v, pitch) = if lid { (0.075, 0.1 + self.float() * 0.05) } else { (0.2, 1.0 + self.float() * 0.1) };
            self.food_sound(p, "cookery.block.stockpot", v, pitch);
        }
        let c = p.as_dvec3() + glam::DVec3::splat(0.5);
        if !lid {
            if self.float() < 0.25 {
                let kind = match status {
                    2 => "stock_cooking",
                    3 if self.entity(p).home().recipe != 0 && stock_rice(self.entity(p).home().recipe) => "stock_rice",
                    3 => "stock_finished",
                    _ => SOUPS.get(base as usize).map_or("stock_water", |s| s.2),
                };
                let at = p.as_dvec3() + glam::DVec3::new(0.25 + self.float() as f64 * 0.5, 0.375, 0.25 + self.float() as f64 * 0.5);
                self.lv.puff(kind, at, glam::DVec3::ZERO, 2);
            }
            return;
        }
        if self.float() < 0.05 {
            self.lv.puff("cooking", c - glam::DVec3::Y * 0.125, glam::DVec3::new(0.33, 0.33, 0.33), 1);
        }
        let fifth = self.lv.time % 5 == 0;
        let be = self.entity(p);
        if status == 1 && fifth && be.items[..9].iter().any(|s| s.is_some()) {
            self.stock_recipe(p);
            self.entity(p).data[0] = 2;
        } else if status == 2 {
            if tick > 0 {
                be.data[1] = tick - 1;
                return;
            }
            be.data[0] = 3;
            be.items[..9].iter_mut().for_each(|s| *s = None);
        }
    }

    /// StockpotBlockEntity.setRecipe：先找整套的，再找去重后的，都不对就是谜之炖菜。
    fn stock_recipe(&mut self, p: IVec3) {
        let be = self.entity(p);
        let inputs: Vec<BlockId> = be.items[..9].iter().flatten().map(|s| s.id).collect();
        let base = SOUPS.get(be.data[3] as usize).map_or("minecraft:water", |s| s.0);
        let mut seen = Vec::new();
        for &i in &inputs {
            if !seen.contains(&i) {
                seen.push(i);
            }
        }
        let mut n = 0;
        let mut hit = None;
        for (t, have) in [("kaleidoscope_cookery:stockpot", &inputs[..]), ("kaleidoscope_cookery:flex_stockpot", &seen[..])] {
            for r in super::recipes(t) {
                n += 1;
                if hit.is_none() && r.raw["soup_base"].as_str().unwrap_or("minecraft:water") == base && super::matches(&r.ins, have) {
                    hit = Some((n, r));
                }
            }
            if hit.is_some() {
                break;
            }
        }
        let be = self.entity(p);
        match hit.and_then(|(n, r)| Some((n, r, r.out?))) {
            Some((n, r, out)) => {
                be.items[9] = Some(out);
                be.data[1] = r.int("time", 300) as u16;
                be.data[2] = out.count.min(9) as u16;
                be.home().recipe = n as u16;
                be.home().vessel = r.raw["carrier"].get(0).and_then(|v| v.as_str()).unwrap_or("bowl").to_string();
            }
            None => {
                be.items[9] = Stack::named("suspicious_stew", 1);
                be.data[1] = 300;
                be.data[2] = 1;
                be.home().recipe = 0;
                be.home().vessel = "bowl".into();
            }
        }
    }

    fn stock_reset(&mut self, p: IVec3) {
        let be = self.entity(p);
        be.items[..10].iter_mut().for_each(|s| *s = None);
        be.data = [0; 4];
        be.home().recipe = 0;
        be.home().vessel.clear();
    }

    /// StockpotBlock.useItemOn：盖子 → 加汤底 → 舀回汤底 → 下料 → 捞料 → 盛。
    pub(crate) fn use_kc_stockpot(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        if self.entity(p).items.len() < 11 {
            self.entity(p).items.resize(11, None);
        }
        let held = *h.held;
        let name = held.map_or("", |s| s.name());
        if name == "special_seasoning" {
            return self.season_pot(p, h);
        }
        let lid = on(id, "has_lid");
        // onLitClick
        if !lid && name == "stockpot_lid" {
            self.entity(p).items[10] = held.and_then(|s| s.with(1));
            h.spend();
            self.set(p, withb(id, "has_lid", true));
            self.lv.sound(p, "block.lantern.place", 0.5, 0.5);
            return Did::Done;
        }
        if lid {
            let l = self.entity(p).items[10].take().or_else(|| Stack::named("stockpot_lid", 1));
            match held {
                None => *h.held = l,
                Some(_) => {
                    if let Some(l) = l {
                        self.pop(p, l);
                    }
                }
            }
            self.set(p, withb(id, "has_lid", false));
            self.lv.sound(p, "block.lantern.break", 0.5, 0.5);
            return Did::Done;
        }
        let [status, ..] = self.entity(p).data;
        let empty = self.entity(p).items[..9].iter().all(|s| s.is_none());
        // addSoupBase
        if status == 0
            && let Some(i) = SOUPS.iter().position(|s| s.1 == name)
        {
            let be = self.entity(p);
            be.data[0] = 1;
            be.data[3] = i as u16;
            self.lv.sound(p, if i == 1 { "item.bucket.empty_lava" } else { "item.bucket.empty" }, 1.0, 1.0);
            h.spend();
            h.give.extend(Stack::named("bucket", 1));
            return Did::Done;
        }
        // removeSoupBase
        if status == 1 && empty && name == "bucket" {
            let i = self.entity(p).data[3] as usize;
            self.stock_reset(p);
            self.lv.sound(p, if i == 1 { "item.bucket.fill_lava" } else { "item.bucket.fill" }, 1.0, 1.0);
            h.spend();
            h.give.extend(SOUPS.get(i).and_then(|s| Stack::named(s.1, 1)));
            return Did::Done;
        }
        // addIngredient
        if let Some(s) = held
            && status == 1
            && !super::itag(s.id, "kaleidoscope_cookery:ingredient_blocklist")
        {
            let be = self.entity(p);
            if let Some(i) = be.items[..9].iter().position(|x| x.is_none()) {
                be.items[i] = s.with(1);
                if let Some(c) = rules().remainder(s.id) {
                    h.give.push(c);
                }
                h.spend();
                let pitch = ((self.float() - self.float()) * 0.7 + 1.0) * 2.0;
                self.lv.sound(p, "entity.item.pickup", 0.2, pitch);
                return Did::Done;
            }
        }
        // removeIngredient
        if (held.is_none() || held.is_some_and(|s| super::itag(s.id, "kaleidoscope_cookery:ingredient_container"))) && status == 1 {
            if let Some(i) = self.entity(p).items[..9].iter().rposition(|s| s.is_some()) {
                let s = self.entity(p).items[i].unwrap();
                match rules().remainder(s.id) {
                    Some(c) if held.is_some_and(|x| x.id == c.id) => h.spend(),
                    Some(c) => {
                        h.say = Some(("tip.kaleidoscope_cookery.kitchen.remove_ingredient.need_container", vec![Arg::Item(c.id)]));
                        return Did::Done;
                    }
                    None => {}
                }
                self.entity(p).items[i] = None;
                h.give.push(s);
                if self.entity(p).data[3] == 1 {
                    h.hurt = (crate::vitals::Cause::InFire, 1.0);
                }
                return Did::Done;
            }
        }
        // takeOutProduct
        let be = self.entity(p);
        if status == 3 && be.data[2] > 0
            && let Some(out) = be.items[9]
        {
            let carrier = be.home().vessel.clone();
            if !carrier.is_empty() && name != carrier {
                if let Some(c) = reg().item(&carrier) {
                    h.say = Some(("tip.kaleidoscope_cookery.pot.need_carrier", vec![Arg::Item(c)]));
                }
                return Did::Pass;
            }
            if !carrier.is_empty() {
                h.spend();
            }
            let out = self.serve_hot(p, out, 60);
            h.give.extend(out.with(1));
            let be = self.entity(p);
            be.data[2] -= 1;
            if be.data[2] == 0 {
                self.stock_reset(p);
            }
            return Did::Done;
        }
        Did::Pass
    }

    // ---------------- 蒸笼（SteamerBlock / SteamerBlockEntity） ----------------
    // 物品 0..4 下层、4..8 上层（整个的才有）；home.cooks[i] = (蒸了多久, 要蒸多久)，蒸好了要蒸多久记成 u16::MAX；data[0] = 火力（0..4）

    /// SteamerBlock.shouldHasBase：下面是蒸笼不要锅架，是热源或者不实心要。
    pub(crate) fn steamer_base(&self, p: IVec3) -> bool {
        let b = self.get(p + vec(DOWN));
        if kind(b) == Kind::KcSteamer {
            return false;
        }
        reg().block(b).has("lit") || btag(b, "kaleidoscope_cookery:heat_source_blocks_without_lit") || !self.sturdy(p + vec(DOWN), UP, world::blocks::Support::Full)
    }

    fn steamer_init(&mut self, p: IVec3) {
        let be = self.entity(p);
        if be.items.len() < 8 {
            be.items.resize(8, None);
        }
        let h = be.home();
        if h.cooks.len() < 8 {
            h.cooks.resize(8, [0, 0]);
        }
    }

    pub(crate) fn tick_kc_steamer(&mut self, p: IVec3, id: BlockId) {
        self.steamer_init(p);
        if self.lv.time % 5 == 0 {
            // updateLitLevel：下面有火 4 级，往上每层整蒸笼少一级，半个的不往上传
            let below = self.get(p + vec(DOWN));
            let lit = if self.kc_hot(p) {
                4
            } else if kind(below) == Kind::KcSteamer {
                if on(below, "half") { 0 } else { self.lv.entities.get(&(p + vec(DOWN))).map_or(0, |b| b.data[0].saturating_sub(1)) }
            } else {
                self.entity(p).data[0]
            };
            self.entity(p).data[0] = lit;
            if self.entity(p).home().cooks.iter().any(|c| c[1] == u16::MAX) && self.float() < 0.5 {
                let y = if on(id, "half") { 0.25 } else { 0.75 };
                let at = p.as_dvec3() + glam::DVec3::new(0.5, y + 0.25, 0.5);
                self.lv.puff("cooking", at, glam::DVec3::new(0.8, 0.25, 0.8), 1);
            }
        }
        let lit = self.entity(p).data[0];
        if lit == 0 {
            // cooldownTick：凉下来进度往回退
            let h = self.entity(p).home();
            for c in h.cooks.iter_mut() {
                if c[0] > 0 && c[1] != u16::MAX {
                    c[0] = c[0].saturating_sub(2).min(c[1]);
                }
            }
            return;
        }
        let above = kind(self.get(p + vec(UP))) == Kind::KcSteamer;
        if !above {
            if self.float() < 0.1 {
                let y = if on(id, "half") { 0.5 } else { 1.0 };
                let at = p.as_dvec3() + glam::DVec3::new(0.5, y + 0.25, 0.5);
                self.lv.puff("cooking", at, glam::DVec3::new(0.5, 0.25, 0.5), 1);
            }
            if !on(id, "has_lid") {
                return;
            }
        }
        for i in 0..8 {
            let be = self.entity(p);
            let Some(s) = be.items[i] else { continue };
            let c = &mut be.home().cooks[i];
            if c[1] == u16::MAX {
                continue;
            }
            let progress = c[0];
            c[0] = c[0].saturating_add(1);
            if progress >= c[1] {
                let out = steamer_recipe(s.id).and_then(|r| r.out).map_or(s, |o| o);
                let be = self.entity(p);
                be.items[i] = Some(out);
                be.home().cooks[i][1] = u16::MAX;
            }
        }
    }

    /// SteamerBlock.useItemOn。
    pub(crate) fn use_kc_steamer(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        self.steamer_init(p);
        let held = *h.held;
        let lid = on(id, "has_lid");
        let above = kind(self.get(p + vec(UP))) == Kind::KcSteamer;
        // 空手潜行：开关盖子
        if held.is_none() && h.shift && !(!lid && above) {
            self.set(p, withb(id, "has_lid", !lid));
            return Did::Done;
        }
        // 拿着蒸笼：一直往上找到最上面那层再放（半个的变整个）
        if let Some(s) = held.filter(|s| s.name() == "steamer") {
            let mut q = p;
            let mut b = id;
            while kind(b) == Kind::KcSteamer && !on(b, "has_lid") && !on(b, "half") {
                q += vec(UP);
                b = self.get(q);
            }
            let state = if kind(b) == Kind::KcSteamer && on(b, "half") && !on(b, "has_lid") {
                withb(b, "half", false)
            } else if b == AIR || reg().state(b).flag(world::blocks::flag::REPLACEABLE) {
                withb(with(reg().block(id).base, "facing", reg().get(id, "facing").unwrap_or("north")), "half", true)
            } else {
                return Did::Pass;
            };
            let state = withb(state, "has_base", !self.falls_through(q + vec(DOWN)) && self.steamer_base(q));
            self.put_placed(q, state);
            self.unpack(q, s);
            self.lv.sound(q, "block.bamboo.place", 1.0, 0.8);
            h.spend();
            return Did::Done;
        }
        let blocked = self.sturdy(p + vec(UP), DOWN, world::blocks::Support::Full);
        // placeFood：一下把这一笼的空格都放满
        if let Some(s) = held
            && !blocked
            && let Some(r) = steamer_recipe(s.id)
        {
            let time = r.int("cook_tick", 1200) as u16;
            let end = if on(id, "half") { 4 } else { 8 };
            let mut n = s.count;
            let mut added = false;
            for i in 0..end {
                if n == 0 {
                    break;
                }
                let be = self.entity(p);
                if be.items[i].is_none() {
                    be.items[i] = s.with(1);
                    be.home().cooks[i] = [0, time];
                    n -= 1;
                    added = true;
                }
            }
            if added {
                if !h.creative {
                    *h.held = s.with(n);
                }
                return Did::Done;
            }
        }
        if blocked {
            return Did::Pass;
        }
        // takeFood：全拿出来；本来就空的就把这一层蒸笼收回来
        let half = on(id, "half");
        let end = if half { 4 } else { 8 };
        let mut any = false;
        for i in 0..end {
            let be = self.entity(p);
            if let Some(s) = be.items[i].take() {
                be.home().cooks[i] = [0, 0];
                h.give.push(s);
                any = true;
            }
        }
        if !any && !lid && !above {
            h.give.extend(Stack::named("steamer", 1));
            self.lv.sound(p, "block.bamboo.break", 1.0, 1.0);
            if half {
                self.entity(p).items.clear();
                self.set(p, AIR);
            } else {
                self.set(p, withb(id, "half", true));
            }
            return Did::Done;
        }
        if any { Did::Done } else { Did::Pass }
    }

    /// 蒸笼放下去（SteamerBlockEntity 的 BlockEntityData）：带着的东西装进下层，叠成整个的装进上层。
    pub(crate) fn steamer_unpack(&mut self, p: IVec3, s: Stack) {
        self.steamer_init(p);
        let Some(items) = (s.tag as usize).checked_sub(1).and_then(|i| self.lv.packs.get(i)).cloned() else { return };
        let at = if on(self.get(p), "half") { 0 } else { 4 };
        for (k, x) in items.into_iter().take(4).enumerate() {
            let be = self.entity(p);
            be.items[at + k] = x;
            let time = x.and_then(|x| steamer_recipe(x.id)).map_or(u16::MAX, |r| r.int("cook_tick", 1200) as u16);
            be.home().cooks[at + k] = [0, time];
        }
    }
}

/// 蒸笼配方（单个原料）。
fn steamer_recipe(item: BlockId) -> Option<&'static super::Recipe> {
    super::recipes("kaleidoscope_cookery:steamer").iter().find(|r| r.ins.first().is_some_and(|i| i.contains(&item)))
}

impl Edits<'_> {
    // ---------------- 石磨（MillstoneBlock / MillstoneBlockEntity） ----------------
    // 物品 0 磨着的，1..5 磨出来的；data[0] 进度，data[3] 有没有牲口拉着；home.timer = 转一圈几刻，home.energy = 停下时的角度（f32 位）

    /// MillstoneBlockEntity.onPutItem：磨盘空着才放，一次最多 8 个。
    fn mill_put(&mut self, p: IVec3, s: Stack) -> bool {
        let be = self.entity(p);
        if be.items.len() < 5 {
            be.items.resize(5, None);
        }
        if be.items[1..5].iter().any(|x| x.is_some()) || be.data[0] > 0 && be.items[0].is_some() || mill_recipe(s.id).is_none() {
            return false;
        }
        be.items[0] = s.with(s.count.min(8));
        let speed = if be.home().timer == 0 { 200 } else { be.home().timer };
        be.data[0] = speed.max(1);
        let pitch = self.float() * 0.2 + 0.9;
        self.lv.sound(p, "block.stone.hit", 0.8, pitch);
        true
    }

    /// MillstoneBlock.useItemOn：点哪一格都算中间那格。
    pub(crate) fn use_kc_mill(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let (x, z) = nine(id);
        let c = p - IVec3::new(x, 0, z);
        let Some(s) = *h.held else { return Did::Pass };
        if kind(self.get(c)) != Kind::KcMill || !self.mill_put(c, s) {
            return Did::Pass;
        }
        if !h.creative {
            *h.held = s.with(s.count - s.count.min(8));
        }
        Did::Done
    }

    pub(crate) fn tick_kc_mill(&mut self, p: IVec3, id: BlockId) {
        if !reg().is(id, "part", "center") {
            return;
        }
        let be = self.entity(p);
        if be.items.len() < 5 {
            be.items.resize(5, None);
        }
        if be.data[3] == 0 {
            return;
        }
        let time = self.lv.time;
        let rot = f32::from_bits(self.entity(p).home().energy);
        let center = p.as_dvec3() + glam::DVec3::new(0.5, 0.0, 0.5);
        let outs = |e: &mut Self| e.entity(p).items[1..5].iter().any(|x| x.is_some());
        // 每秒把磨好的吐到正面那格
        if time % 20 == 9 && outs(self) {
            let front = p + vec(facing_of(id));
            let at = front.as_dvec3() + glam::DVec3::new(0.5, 0.0, 0.5);
            for i in 1..5 {
                if let Some(s) = self.entity(p).items[i].take() {
                    self.lv.events.push(crate::level::Event::Throw { pos: at, vel: glam::DVec3::ZERO, stack: s });
                }
            }
            self.entity(p).data[0] = 0;
        }
        // 上面掉的东西自己吸进来（每 10 刻看一次）
        let idle = !outs(self) && self.entity(p).items[0].is_none() && self.entity(p).data[0] == 0;
        if time % 10 == 0 && idle {
            let (lo, hi) = (p.as_dvec3() + glam::DVec3::new(-0.3125, 1.0, -0.3125), p.as_dvec3() + glam::DVec3::new(1.3125, 1.5, 1.3125));
            for k in 0..self.lv.loose.len() {
                let l = self.lv.loose[k];
                let Some(s) = l.stack else { continue };
                if l.pos.cmpge(lo).all() && l.pos.cmple(hi).all() && self.mill_put(p, s) {
                    let n = s.count.min(8);
                    self.lv.loose[k].stack = s.with(s.count - n);
                    break;
                }
            }
        }
        // 磨的时候飞碎屑
        if time % 5 == 2 {
            let be = self.entity(p);
            if let Some(s) = be.items[1].or(be.items[0]) {
                let (sn, cs) = rot.to_radians().sin_cos();
                let at = center + glam::DVec3::new(sn as f64, 1.0, cs as f64);
                self.lv.events.push(crate::level::Event::Bits { id: s.id, pos: at, count: 5 });
            }
        }
        if time % 25 == 0 {
            let pitch = self.float() * 0.2 + 0.9;
            self.food_sound(p, "cookery.block.millstone", 0.5, pitch);
        }
        let be = self.entity(p);
        if be.data[0] > 0 && be.items[1..5].iter().all(|x| x.is_none()) {
            be.data[0] -= 1;
        }
        if be.data[0] == 0 && be.items[1..5].iter().all(|x| x.is_none())
            && let Some(input) = be.items[0].take()
        {
            match mill_recipe(input.id).and_then(|r| r.out) {
                Some(out) => {
                    // 每个原料出一份，堆进 4 格
                    let mut left = out.count as u32 * input.count as u32;
                    let max = crate::item::max_stack(out.id) as u32;
                    for i in 1..5 {
                        if left == 0 {
                            break;
                        }
                        let n = left.min(max);
                        be.items[i] = out.with(n as u8);
                        left -= n;
                    }
                }
                None => be.items[1] = Some(input),
            }
        }
    }
}

/// 石磨配方（单个原料）。
fn mill_recipe(item: BlockId) -> Option<&'static super::Recipe> {
    super::recipes("kaleidoscope_cookery:millstone").iter().find(|r| r.ins.first().is_some_and(|i| i.contains(&item)))
}

/// 每种牲口拉一圈几刻（millstone_bindable_data.json；没写的 500）。
#[allow(non_upper_case_globals)]
fn mill_speed(k: crate::mob::Kind) -> u16 {
    use crate::mob::kind::names::*;
    match k {
        Cow | Sheep => 400,
        _ => 500,
    }
}

/// 牲口踩上石磨就拴上，拴上了每刻拖着它绕石磨走一格半径 2 的圈（MillstoneBlock.stepOn + MillstoneBlockEntity.tick）。
/// 动物那边动完以后、世界走这一刻之前调。
pub fn drive_mills(mobs: &mut crate::mob::Mobs, lv: &mut crate::level::Level, get: &dyn Fn(IVec3) -> BlockId) {
    let time = lv.time;
    for m in mobs.list.iter_mut() {
        if !m.alive() {
            continue;
        }
        if let Some(c) = m.mill {
            let ok = kind(get(c)) == Kind::KcMill && reg().is(get(c), "part", "center") && lv.entities.contains_key(&c);
            let center = c.as_dvec3() + glam::DVec3::new(0.5, 0.0, 0.5);
            if !ok || m.pos.distance_squared(center) >= 25.0 || m.fall > 0.5 {
                m.mill = None;
                if let Some(be) = lv.entities.get_mut(&c) {
                    be.data[3] = 0;
                    be.home().energy = m.mill_rot.to_bits();
                }
                continue;
            }
            let speed = mill_speed(m.kind);
            m.mill_rot = (m.mill_rot + 360.0 / speed as f32) % 360.0;
            let (s, k) = m.mill_rot.to_radians().sin_cos();
            m.pos = center + glam::DVec3::new(2.0 * s as f64, 0.0, 2.0 * k as f64);
            m.vel = glam::DVec3::ZERO;
            m.yaw = -m.mill_rot - 90.0;
            m.head = m.yaw;
            if let Some(be) = lv.entities.get_mut(&c) {
                be.data[3] = 1;
                let h = be.home();
                h.timer = speed;
                h.energy = m.mill_rot.to_bits();
            }
            continue;
        }
        if time % 5 != 4 || m.height() < 1.0 || !m.on_ground {
            continue;
        }
        let under = (m.pos - glam::DVec3::new(0.0, 0.05, 0.0)).floor().as_ivec3();
        let id = get(under);
        if kind(id) != Kind::KcMill {
            continue;
        }
        let (x, z) = nine(id);
        let c = under - IVec3::new(x, 0, z);
        let Some(be) = lv.entities.get_mut(&c) else { continue };
        if be.data[3] != 0 {
            continue;
        }
        be.data[3] = 1;
        m.mill = Some(c);
        m.mill_rot = f32::from_bits(be.home().energy);
    }
}

/// 汤底（ModSoupBases）：(名字, 桶, 冒泡的粒子)。
pub(crate) const SOUPS: [(&str, &str, &str); 9] = [
    ("minecraft:water", "water_bucket", "stock_water"),
    ("minecraft:lava", "lava_bucket", "stock_lava"),
    ("minecraft:milk", "milk_bucket", "stock_milk"),
    ("minecraft:axolotl_bucket", "axolotl_bucket", "stock_water"),
    ("minecraft:cod_bucket", "cod_bucket", "stock_water"),
    ("minecraft:salmon_bucket", "salmon_bucket", "stock_water"),
    ("minecraft:tropical_fish_bucket", "tropical_fish_bucket", "stock_water"),
    ("minecraft:pufferfish_bucket", "pufferfish_bucket", "stock_water"),
    ("minecraft:tadpole_bucket", "tadpole_bucket", "stock_water"),
];

/// 配方号（home.recipe，从 1 数，先整套的后去重的）对应的配方。
pub fn stock_recipe_of(n: u16) -> Option<&'static super::Recipe> {
    let a = super::recipes("kaleidoscope_cookery:stockpot");
    let i = (n as usize).checked_sub(1)?;
    a.get(i).or_else(|| super::recipes("kaleidoscope_cookery:flex_stockpot").get(i - a.len()))
}

fn stock_rice(n: u16) -> bool {
    stock_recipe_of(n).is_some_and(|r| r.raw["finished_bubble_color"].as_u64() == Some(15328219))
}

// ---------------- 森罗厨房：装饰、坐具、盘子、杯子 ----------------

/// PlateRegistry：盘子 → (最多几份, 一份给的东西)。
const PLATES: [(&str, u32, &[&str]); 11] = [
    ("shengjian_mantou_plate", 5, &["shengjian_mantou"]),
    ("baozi_plate", 5, &["baozi"]),
    ("qingtuan_plate", 4, &["qingtuan"]),
    ("sticky_candy_plate", 4, &["sticky_candy"]),
    ("sticky_rice_cake_plate", 5, &["sticky_rice_cake"]),
    ("zongzi_plate", 4, &["zongzi"]),
    ("berry_platter", 4, &["sweet_berries", "glow_berries"]),
    ("apple_platter", 4, &["apple"]),
    ("tomato_platter", 5, &["cookery_tomato"]),
    ("watermelon_platter", 3, &["melon_slice"]),
    ("chorus_fruit_platter", 5, &["chorus_fruit"]),
];

fn plate(id: BlockId) -> (u32, &'static [&'static str]) {
    let n = reg().block(id).name;
    PLATES.iter().find(|p| p.0 == n).map_or((max_num(id, "servings"), &[][..]), |p| (p.1, p.2))
}

const DYES: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];

/// CarpetColor.getColorByCarpet：十六色羊毛地毯。
fn carpet_color(name: &str) -> Option<&'static str> {
    let c = name.strip_suffix("_carpet")?;
    DYES.iter().copied().find(|d| *d == c)
}

fn same_block(a: BlockId, b: BlockId) -> bool {
    reg().state(a).block == reg().state(b).block
}

/// 八仙桌四格：(往前几格, 往左几格)。
const EIGHT: [(i32, i32, &str); 4] = [(0, 0, "right_bottom"), (0, 1, "left_bottom"), (1, 0, "right_top"), (1, 1, "left_top")];

fn eight_part(id: BlockId) -> (i32, i32) {
    EIGHT.iter().find(|e| reg().is(id, "part", e.2)).map_or((0, 0), |e| (e.0, e.1))
}

/// 八仙桌：(往前, 往左) → 方向向量。
fn eight_off(f: usize, fwd: i32, left: i32) -> IVec3 {
    vec(f) * fwd + vec(ccw(f)) * left
}

/// 物品放下去是哪个方块（茶杯物品 → 茶杯方块）。
fn block_of(s: &Stack) -> Option<BlockId> {
    reg().default_of(s.name())
}

/// 给到手上：空手直接拿着，不然进背包（ItemUtils.getItemToLivingEntity）。
fn hand_give(h: &mut Hand, s: Slot) {
    let Some(s) = s else { return };
    if h.held.is_none() {
        *h.held = Some(s);
    } else {
        h.give.push(s);
    }
}

use crate::item::Slot;

impl Edits<'_> {
    pub(crate) fn kc_deco_survives(&self, c: &str, id: BlockId, p: IVec3) -> Option<bool> {
        Some(match c {
            // ChiliRistraBlock / StrungMushroomsBlock.canSurvive：挂在同类或者上面实心的底面
            "KcChiliRistraBlock" | "KcStrungMushroomsBlock" => {
                let a = self.get(p + vec(UP));
                same_block(a, id) || self.sturdy(p + vec(UP), DOWN, world::blocks::Support::Full)
            }
            _ => return None,
        })
    }

    pub(crate) fn kc_deco_placement(&self, id: BlockId, c: &Ctx) -> Option<Option<BlockId>> {
        let p = c.pos;
        let water = reg().state(self.get(p)).water();
        Some(match kind(id) {
            Kind::KcStool | Kind::KcChair | Kind::KcBoard | Kind::KcFruit | Kind::KcRacks | Kind::KcTrash => Some(withb(face(id, opposite(c.facing())), "waterlogged", water)),
            // TeapotBlock：从下面点上去且上面能挂就吊着，不然下面不实心就带个架子
            Kind::KcTeapot => {
                let s = withb(face(id, opposite(c.facing())), "waterlogged", water);
                Some(if c.u.face == DOWN && self.center(p + vec(UP), DOWN) {
                    set_num(s, "variant", 2)
                } else if !self.sturdy(p + vec(DOWN), UP, world::blocks::Support::Full) {
                    set_num(s, "variant", 1)
                } else {
                    s
                })
            }
            // BambooTrayBlock：叠在竹筛上就是架着的
            Kind::KcTray => Some(withb(id, "stand", kind(self.get(p + vec(DOWN))) == Kind::KcTray)),
            // ShawarmaSpitBlock：朝着人看的方向，上面一格也得放得下
            Kind::KcSpit => {
                let ok = p.y < world::WORLD_HEIGHT - 1 && self.replaceable(self.get(p + vec(UP)), c);
                let pw = self.powered(p) || self.powered(p + vec(UP));
                ok.then(|| withb(withb(face(id, c.facing()), "powered", pw), "waterlogged", water))
            }
            Kind::KcPlate | Kind::KcCup | Kind::KcTeacup | Kind::KcMilkTea => Some(face(id, opposite(c.facing()))),
            // RecipeBlock：FaceAttachedHorizontalDirectionalBlock 的放法，带水
            Kind::KcRecipe => c
                .looking()
                .iter()
                .map(|&d| match d {
                    UP => face(with(id, "face", "ceiling"), c.facing()),
                    DOWN => face(with(id, "face", "floor"), c.facing()),
                    _ => face(with(id, "face", "wall"), opposite(d)),
                })
                .find(|&s| self.survives(s, p))
                .map(|s| withb(s, "waterlogged", water)),
            // TeaBannerBlock：FaceAttachedHorizontalDirectionalBlock 的放法，但第一个能挂的是天花板就放不下
            Kind::KcBanner => c
                .looking()
                .iter()
                .map(|&d| match d {
                    UP => (d, face(with(id, "face", "ceiling"), c.facing())),
                    DOWN => (d, face(with(id, "face", "floor"), c.facing())),
                    _ => (d, face(with(id, "face", "wall"), opposite(d))),
                })
                .find(|&(_, s)| self.survives(s, p))
                .filter(|&(d, _)| d != UP)
                .map(|(_, s)| s),
            // HorizontalDirectionalBlock 没写放置：默认朝北
            Kind::KcStack => Some(id),
            // LongBenchBlock：顺着人的左右方向摆，接上两边的
            Kind::KcBench => {
                let a = if axis(cw(c.facing())) == axis(E) { "x" } else { "z" };
                Some(self.bench_links(p, with(id, "axis", a)))
            }
            // TableBlock.getStateForPlacement
            Kind::KcTable => {
                let base = withb(id, "waterlogged", water);
                Some(if axis(c.facing()) == axis(E) { self.table_ns(p, base) } else { self.table_ew(p, base) })
            }
            // EightImmortalsTableBlock：朝人看的方向，往前、往左各占一格
            Kind::KcEight => {
                let f = c.facing();
                let ok = EIGHT.iter().all(|e| {
                    let q = p + eight_off(f, e.0, e.1);
                    (0..world::WORLD_HEIGHT).contains(&q.y) && self.replaceable(self.get(q), c)
                });
                ok.then(|| with(face(id, f), "part", "right_bottom"))
            }
            _ => return self.kg_placement(id, c),
        })
    }

    pub(crate) fn kc_deco_shape(&self, id: BlockId, p: IVec3, d: usize, n: BlockId) -> Option<BlockId> {
        Some(match kind(id) {
            Kind::KcRistra if d == DOWN => withb(id, "is_head", !same_block(n, id)),
            Kind::KcTray if d == DOWN => withb(id, "stand", kind(n) == Kind::KcTray),
            Kind::KcTeapot if d == DOWN && num(id, "variant") != 2 => set_num(id, "variant", if self.sturdy(p + vec(DOWN), UP, world::blocks::Support::Full) { 0 } else { 1 }),
            Kind::KcTeapot if d == UP && num(id, "variant") != 1 => set_num(id, "variant", if self.center(p + vec(UP), DOWN) { 2 } else { 0 }),
            // ShawarmaSpitBlock.updateShape：另一半没了跟着没，朝向和通电跟另一半
            Kind::KcSpit if d == if reg().is(id, "half", "lower") { UP } else { DOWN } => {
                if same_block(n, id) && reg().get(n, "half") != reg().get(id, "half") {
                    with(withb(face(id, facing_of(n)), "powered", on(n, "powered")), "half", reg().get(id, "half").unwrap_or("lower"))
                } else {
                    AIR
                }
            }
            Kind::KcBench if horizontal(d) && (axis(d) == axis(E)) == reg().is(id, "axis", "x") => self.bench_links(p, id),
            Kind::KcTable if horizontal(d) => {
                if axis(d) == axis(E) { self.table_ew(p, id) } else { self.table_ns(p, id) }
            }
            // 八仙桌：四格里哪格没了整张都没
            Kind::KcEight if horizontal(d) => {
                let f = facing_of(id);
                let (a, b) = eight_part(id);
                let q = IVec3::new(a, 0, b);
                let fwd = vec(d).dot(vec(f));
                let left = vec(d).dot(vec(ccw(f)));
                let r = q + IVec3::new(fwd, 0, left);
                let inside = (0..2).contains(&r.x) && (0..2).contains(&r.z);
                if inside && !(same_block(n, id) && facing_of(n) == f) { AIR } else { return None }
            }
            _ => return self.kg_shape(id, p, d, n),
        })
    }

    /// LongBenchBlock.updateConnections。
    fn bench_links(&self, p: IVec3, id: BlockId) -> BlockId {
        let x = reg().is(id, "axis", "x");
        let neg = if x { W } else { N };
        let link = |d: usize| {
            let s = self.get(p + vec(d));
            same_block(s, id) && reg().is(s, "axis", if x { "x" } else { "z" })
        };
        let (a, b) = (link(neg), link(opposite(neg)));
        set_num(id, "position", match (a, b) {
            (true, true) => 2,
            (true, false) => 1,
            (false, true) => 3,
            _ => 0,
        })
    }

    /// TableBlock.checkIfShouldLink。
    fn table_link(&self, s: BlockId, id: BlockId, ax: &str) -> bool {
        same_block(s, id) && (!reg().is(s, "axis", ax) || num(s, "position") == 0)
    }

    /// TableBlock.checkEastWestState。
    fn table_ew(&self, p: IVec3, id: BlockId) -> BlockId {
        if reg().is(id, "axis", "z") && num(id, "position") != 0 {
            return id;
        }
        let (w, e) = (self.table_link(self.get(p + vec(W)), id, "z"), self.table_link(self.get(p + vec(E)), id, "z"));
        match (e, w) {
            (true, true) => with(set_num(id, "position", 2), "axis", "x"),
            (true, false) => with(set_num(id, "position", 1), "axis", "x"),
            (false, true) => with(set_num(id, "position", 3), "axis", "x"),
            _ => set_num(id, "position", 0),
        }
    }

    /// TableBlock.checkNorthSouthState。
    fn table_ns(&self, p: IVec3, id: BlockId) -> BlockId {
        if reg().is(id, "axis", "x") && num(id, "position") != 0 {
            return id;
        }
        let (n, s) = (self.table_link(self.get(p + vec(N)), id, "x"), self.table_link(self.get(p + vec(S)), id, "x"));
        match (s, n) {
            (true, true) => with(set_num(id, "position", 2), "axis", "z"),
            (true, false) => with(set_num(id, "position", 1), "axis", "z"),
            (false, true) => with(set_num(id, "position", 3), "axis", "z"),
            _ => set_num(id, "position", 0),
        }
    }

    /// EightImmortalsTableBlock.setPlacedBy：另外三格。
    pub(crate) fn place_eight(&mut self, p: IVec3, state: BlockId) {
        let f = facing_of(state);
        for e in &EIGHT[1..] {
            self.set(p + eight_off(f, e.0, e.1), with(state, "part", e.2));
        }
    }

    /// 森罗的装饰方块右键。
    pub(crate) fn use_kc_deco(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        let held = *h.held;
        let name = held.map_or("", |s| s.name());
        let sit = |y: f64, yaw: f32| Did::Sit { pos: p, at: p.as_dvec3() + glam::DVec3::new(0.5, y, 0.5), yaw: Some(yaw) };
        match kind(id) {
            // 摘辣椒 / 蘑菇：空手或者拿着同样的东西，一次 3 个，第二次整串没了
            Kind::KcRistra => {
                let fruit = if named(id, "chili_ristra") { "red_chili" } else { "brown_mushroom" };
                if held.is_some() && name != fruit {
                    return Did::Pass;
                }
                self.set(p, if on(id, "sheared") { AIR } else { withb(id, "sheared", true) });
                hand_give(h, Stack::named(fruit, 3));
                let pitch = 0.8 + self.float() * 0.4;
                self.lv.sound(p, "block.sweet_berry_bush.pick_berries", 1.0, pitch);
                self.lv.events.push(crate::level::Event::Bits { id, pos: p.as_dvec3() + 0.5, count: 20 });
                Did::Done
            }
            // 坐上去（SitEntity 0.4375 / 0.5 / 0.5125 高，乘客再 +0.1−0.0625）
            Kind::KcStool if !u.shift => sit(0.475, crate::furniture::yaw(facing_of(id))),
            Kind::KcBench if !u.shift => sit(0.5375, if reg().is(id, "axis", "x") { 0.0 } else { 270.0 }),
            Kind::KcChair => match carpet_color(name) {
                Some(_) => self.lay_carpet(p, id, 0, 0.25, h),
                None => sit(0.55, crate::furniture::yaw(facing_of(id))),
            },
            Kind::KcTable => {
                if carpet_color(name).is_some() {
                    return self.lay_carpet(p, id, 4, 0.75, h);
                }
                // TableBlock.useWithOther：最多摆 4 样，空手拿走最后放的
                let items = &self.entity(p).items;
                let last = (0..4).rev().find(|&i| items[i].is_some());
                match (held, last) {
                    (None, Some(i)) => {
                        let s = self.entity(p).items[i].take();
                        self.lv.sound(p, "entity.item_frame.remove_item", 1.0, 1.0);
                        if let Some(s) = s {
                            self.pop_at(p, 0.75, s);
                        }
                        Did::Done
                    }
                    (Some(s), _) if last.is_none_or(|i| i < 3) => {
                        let at = last.map_or(0, |i| i + 1);
                        self.entity(p).items[at] = Some(Stack { count: 1, ..s });
                        if !h.creative {
                            *h.held = s.with(s.count - 1);
                        }
                        self.lv.sound(p, "entity.item_frame.add_item", 1.0, 1.0);
                        Did::Done
                    }
                    _ => Did::Pass,
                }
            }
            // PlateBlock.useItemOn
            Kind::KcPlate => {
                let (max, give) = plate(id);
                let count = num(id, "servings");
                if held.is_some() && count < max && give.len() == 1 && name == give[0] {
                    h.spend();
                    self.lv.sound(p, "entity.item_frame.add_item", 1.0, 1.0);
                    self.set(p, set_num(id, "servings", count + 1));
                } else if count > 0 {
                    for g in give {
                        let s = Stack::named(g, 1);
                        if held.is_none() {
                            h.give.extend(s);
                        } else if let Some(s) = s {
                            self.pop(p, s);
                        }
                    }
                    self.lv.sound(p, "entity.item_frame.remove_item", 1.0, 1.0);
                    self.set(p, set_num(id, "servings", count - 1));
                } else {
                    self.destroy(p, id, None, true);
                }
                Did::Done
            }
            // StackableFoodBlock.useItemOn：竹筒饭摞起来 / 拿走一个
            Kind::KcStack => {
                let item = reg().block(id).name;
                let count = num(id, "count");
                if name == item && count < max_num(id, "count") {
                    self.set(p, set_num(id, "count", count + 1));
                    self.lv.events.push(crate::level::Event::Placed { pos: p, id });
                    h.spend();
                    return Did::Done;
                }
                if held.is_some() {
                    return Did::Pass;
                }
                self.set(p, if count > 1 { set_num(id, "count", count - 1) } else { AIR });
                h.give.extend(Stack::named(item, 1));
                Did::Done
            }
            // EmptyCupBlock.useItemOn（茶壶倒茶在茶壶那里做）
            Kind::KcCup => {
                let count = num(id, "cup_count");
                // 拿茶壶倒：空杯子变成那种茶（多出来的空杯还给人）
                if name == "teapot" {
                    let Some(t) = held.and_then(|s| teapot_pour_out(&s)).and_then(|t| reg().as_block(t)).map(|b| b.base).filter(|t| kind(*t) == Kind::KcTeacup) else { return Did::Done };
                    let max = max_num(t, "cup_count");
                    if count > max {
                        h.give.extend(Stack::named("empty_cup", (count - max) as u8));
                    }
                    self.pour_tea(p, h);
                    self.set(p, face(set_num(set_num(t, "cup_count", count.min(max)), "tea_count", 1), facing_of(id)));
                    return Did::Done;
                }
                if let Some(t) = held.and_then(|s| block_of(&s)).filter(|t| kind(*t) == Kind::KcTeacup) {
                    if count < max_num(t, "cup_count") {
                        let s = set_num(set_num(t, "cup_count", count + 1), "tea_count", 1);
                        self.set(p, face(s, facing_of(id)));
                        self.lv.events.push(crate::level::Event::Placed { pos: p, id });
                        h.spend();
                    }
                    return Did::Done;
                }
                if name == "empty_cup" {
                    if count < 4 {
                        self.set(p, set_num(id, "cup_count", count + 1));
                        self.lv.events.push(crate::level::Event::Placed { pos: p, id });
                        h.spend();
                    }
                    return Did::Done;
                }
                if held.is_some() {
                    return Did::Pass;
                }
                hand_give(h, Stack::named("empty_cup", 1));
                self.set(p, if count == 1 { AIR } else { set_num(id, "cup_count", count - 1) });
                self.lv.events.push(crate::level::Event::Broke { pos: p, id });
                Did::Done
            }
            // TeacupBlock.useItemOn
            Kind::KcTeacup => {
                let (cups, teas, max) = (num(id, "cup_count"), num(id, "tea_count"), max_num(id, "cup_count"));
                if name == "teapot" && held.and_then(|s| teapot_pour_out(&s)).and_then(|t| reg().as_block(t)).is_some_and(|b| b.base == reg().block(id).base) && teas < cups {
                    self.set(p, set_num(id, "tea_count", teas + 1));
                    self.pour_tea(p, h);
                    return Did::Done;
                }
                if name == "empty_cup" && cups < max {
                    self.set(p, set_num(id, "cup_count", cups + 1));
                    self.lv.events.push(crate::level::Event::Placed { pos: p, id });
                    h.spend();
                    return Did::Done;
                }
                if name == reg().block(id).name {
                    if cups < max {
                        self.set(p, set_num(set_num(id, "cup_count", cups + 1), "tea_count", teas + 1));
                        self.lv.events.push(crate::level::Event::Placed { pos: p, id });
                        h.spend();
                    }
                    return Did::Done;
                }
                let tea = Stack::named(reg().block(id).name, 1);
                if held.is_none() {
                    hand_give(h, tea);
                } else if let Some(t) = tea {
                    self.pop(p, t);
                }
                let next = if cups == 1 {
                    AIR
                } else if teas == 1 {
                    let cup = reg().default_of("empty_cup").unwrap_or(AIR);
                    face(set_num(cup, "cup_count", cups - 1), facing_of(id))
                } else {
                    set_num(set_num(id, "tea_count", teas - 1), "cup_count", cups - 1)
                };
                self.set(p, next);
                self.lv.events.push(crate::level::Event::Broke { pos: p, id });
                Did::Done
            }
            // ClayPotMilkTeaBlock.useWithoutItem：整罐拿起来
            Kind::KcMilkTea => {
                h.give.extend(Stack::named(reg().block(id).name, 1));
                self.set(p, AIR);
                self.lv.sound(p, "block.decorated_pot.break", 1.0, 1.0);
                Did::Done
            }
            _ => Did::Pass,
        }
    }

    /// ChairBlock / TableBlock.useWithCarpets：铺地毯，换颜色把原来的弹出来。地毯存在方块实体的 slot 格。
    fn lay_carpet(&mut self, p: IVec3, id: BlockId, slot: usize, up: f64, h: &mut Hand) -> Did {
        let Some(s) = *h.held else { return Did::Pass };
        let old = self.entity(p).items[slot];
        if on(id, "has_carpet") && old.is_some_and(|o| o.name() == s.name()) {
            return Did::Pass;
        }
        if let Some(o) = old {
            self.pop_at(p, up, o);
        }
        self.entity(p).items[slot] = Some(Stack { count: 1, ..s });
        self.set(p, withb(id, "has_carpet", true));
        self.lv.sound(p, "block.wool.place", 1.0, 1.0);
        h.spend();
        Did::Done
    }

    /// BlockDrop.popResource：从方块中间往上 up 格的地方弹出来。
    fn pop_at(&mut self, p: IVec3, up: f64, s: Stack) {
        let at = p.as_dvec3() + glam::DVec3::new(0.5, up, 0.5);
        self.lv.events.push(crate::level::Event::Throw { pos: at, vel: glam::DVec3::new(0.0, 0.1, 0.0), stack: s });
    }
}

/// 森罗装饰的额外掉落（PlateBlock / StackableFoodBlock / EmptyCupBlock / TeacupBlock.getDrops）。
pub(crate) fn deco_drops(id: BlockId, out: &mut Vec<Stack>) {
    match kind(id) {
        Kind::KcPlate => {
            let k = num(id, "servings");
            if k > 0 {
                for g in plate(id).1 {
                    out.extend(Stack::named(g, k as u8));
                }
            }
        }
        Kind::KcStack => out.extend(Stack::named(reg().block(id).name, num(id, "count") as u8)),
        Kind::KcCup => out.extend(Stack::named("empty_cup", num(id, "cup_count") as u8)),
        Kind::KcTeacup => {
            let (c, t) = (num(id, "cup_count"), num(id, "tea_count"));
            if c > t {
                out.extend(Stack::named("empty_cup", (c - t) as u8));
            }
            out.extend(Stack::named(reg().block(id).name, t as u8));
        }
        _ => {}
    }
}

// ---------------- 森罗厨房：砧板、竹筛、果篮、厨具架、烤肉架 ----------------

/// NeoForge Tags.Items.TOOLS（c:tools）：剑、斧、镐、锹、锄、刀、矛和几样单独的工具。
fn is_tool(s: &Stack) -> bool {
    let n = s.name();
    ["_sword", "_axe", "_pickaxe", "_shovel", "_hoe", "_knife", "_spear"].iter().any(|t| n.ends_with(t))
        || matches!(n, "shears" | "bow" | "crossbow" | "trident" | "fishing_rod" | "brush" | "mace" | "shield")
        || super::itag(s.id, "farmersdelight:tools/knives")
        || super::itag(s.id, "kaleidoscope_cookery:kitchen_knife")
}

/// 砧板配方（ChoppingBoardRecipe，单个原料）。下标从 0。
fn board_recipe(item: BlockId) -> Option<usize> {
    super::recipes("kaleidoscope_cookery:chopping_board").iter().position(|r| r.ins.first().is_some_and(|i| i.contains(&item)))
}

pub fn board_recipe_of(n: u16) -> Option<&'static super::Recipe> {
    super::recipes("kaleidoscope_cookery:chopping_board").get((n as usize).checked_sub(1)?)
}

fn recipe_outs(r: &super::Recipe) -> Vec<Stack> {
    r.out.into_iter().chain(r.outs.iter().map(|o| o.0)).collect()
}

/// 竹筛配方：晾干（drying）或泡湿（wetting）。
fn tray_recipe(item: BlockId, wet: bool) -> Option<&'static super::Recipe> {
    let want = if wet { "wetting" } else { "drying" };
    super::recipes("kaleidoscope_cookery:bamboo_tray").iter().find(|r| r.raw["subtype"].as_str() == Some(want) && r.ins.first().is_some_and(|i| i.contains(&item)))
}

impl Edits<'_> {
    /// ChoppingBoardBlock.useItemOn：放上去 → 拿刀切 → 切够了随便点一下出成品；潜行空手拿回没切过的。
    pub(crate) fn use_kc_board(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        let _ = id;
        let held = *h.held;
        let (cut, recipe) = {
            let be = self.entity(p);
            (be.data[0], be.home.as_ref().map_or(0, |x| x.recipe))
        };
        // onPutItem
        if recipe == 0
            && let Some(s) = held
            && let Some(i) = board_recipe(s.id)
        {
            let be = self.entity(p);
            be.items[0] = Some(Stack { count: 1, ..s });
            be.data[0] = 0;
            be.home().recipe = i as u16 + 1;
            h.spend();
            self.lv.sound(p, "block.wood.place", 1.0, 1.2);
            return Did::Done;
        }
        // onCutItem
        if let Some(r) = board_recipe_of(recipe) {
            let max = r.int("cut_count", 4) as u16;
            if cut < max {
                if held.is_some_and(|s| super::itag(s.id, "kaleidoscope_cookery:kitchen_knife")) {
                    self.entity(p).data[0] = cut + 1;
                    self.board_chop(p);
                    if self.float() < 0.25 {
                        h.wear();
                    }
                    return Did::Done;
                }
            } else {
                // 森罗烧烤 ChoppingBoardBlockEntityMixin：切完的是生鸡肉，再掉 1~3 块鸡皮
                let chicken = max > 0 && self.entity(p).items[0].is_some_and(|s| s.name() == "chicken");
                for s in recipe_outs(r) {
                    self.board_pop(p, s);
                }
                if chicken && let Some(s) = Stack::named("chicken_skin", 1 + self.lv.int(3) as u8) {
                    self.board_pop(p, s);
                }
                self.board_reset(p);
                let pitch = 2.0 + self.float() * 0.2;
                self.lv.sound(p, "block.wood.place", 1.0, pitch);
                return Did::Done;
            }
        }
        // onTakeOut
        if u.shift && cut == 0 && let Some(s) = self.entity(p).items[0] {
            h.give.push(s);
            self.board_reset(p);
            let pitch = 1.2 + self.float() * 0.2;
            self.lv.sound(p, "entity.item_frame.remove_item", 1.0, pitch);
            return Did::Done;
        }
        if held.is_some_and(|s| super::itag(s.id, "kaleidoscope_cookery:kitchen_knife")) {
            self.board_chop(p);
            return Did::Done;
        }
        Did::Pass
    }

    /// playParticlesSound：两点暴击粒子 + 木头声。
    fn board_chop(&mut self, p: IVec3) {
        let at = p.as_dvec3() + glam::DVec3::new(0.25 + self.float() as f64 / 2.0, 0.25, 0.25 + self.float() as f64 / 2.0);
        self.lv.puff("crit", at, glam::DVec3::ZERO, 2);
        let pitch = 1.5 + self.float() * 0.4;
        // 森罗烧烤：切红薯粉第 2 刀是倒水声
        let be = self.entity(p);
        let water = be.data[0] == 2 && be.items[0].is_some_and(|s| s.name() == "sweet_potato_powder");
        self.lv.sound(p, if water { "item.bucket.empty" } else { "block.wood.place" }, 1.0, pitch);
    }

    fn board_pop(&mut self, p: IVec3, s: Stack) {
        let at = p.as_dvec3() + glam::DVec3::new(0.5, 0.25, 0.5);
        self.lv.events.push(crate::level::Event::Throw { pos: at, vel: glam::DVec3::ZERO, stack: s });
    }

    fn board_reset(&mut self, p: IVec3) {
        let be = self.entity(p);
        be.items[0] = None;
        be.data[0] = 0;
        be.home().recipe = 0;
    }

    /// BambooTrayBlock.useItemOn：点上面，按点的位置分四格；空手拿一个（潜行拿一组），拿着东西往里放。
    pub(crate) fn use_kc_tray(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        let Some(held) = Some(*h.held) else { return Did::Pass };
        if u.face != UP || held.is_some_and(|s| s.name() == reg().block(id).name) {
            return Did::Pass;
        }
        let (x, z) = (u.point.x - p.x as f64, u.point.z - p.z as f64);
        let slot = if z >= 0.5 { 2 } else { 0 } + if x >= 0.5 { 1 } else { 0 };
        let done = self.tray_done(p, slot);
        match held {
            None => {
                let Some(s) = self.entity(p).items[slot] else { return Did::Done };
                let n = if u.shift { s.count } else { 1 };
                self.entity(p).items[slot] = s.with(s.count - n);
                if self.entity(p).items[slot].is_none() {
                    self.tray_reset(p, slot);
                }
                hand_give(h, s.with(n));
                self.lv.sound(p, "entity.item_frame.remove_item", 1.0, 1.0);
            }
            Some(s) => {
                let max = crate::item::max_stack(s.id);
                let moved = match self.entity(p).items[slot] {
                    None => {
                        self.entity(p).items[slot] = Some(s);
                        self.tray_reset(p, slot);
                        s.count
                    }
                    Some(t) if !done && t.id == s.id && t.tag == s.tag => {
                        let m = s.count.min(max.saturating_sub(t.count));
                        self.entity(p).items[slot] = t.with(t.count + m);
                        m
                    }
                    _ => 0,
                };
                if moved == 0 {
                    return Did::Done;
                }
                if !h.creative {
                    *h.held = s.with(s.count - moved);
                }
                self.lv.sound(p, "entity.item_frame.add_item", 1.0, 1.0);
            }
        }
        Did::Done
    }

    /// 这格晒好 / 泡好了（CompletionState：0 没有，1 晒好，2 泡好；两位一格存在 recipe 里）。
    fn tray_state(&mut self, p: IVec3, slot: usize) -> u16 {
        self.entity(p).home().recipe >> (slot * 2) & 3
    }

    fn tray_done(&mut self, p: IVec3, slot: usize) -> bool {
        self.tray_state(p, slot) != 0
    }

    fn tray_set(&mut self, p: IVec3, slot: usize, v: u16) {
        let h = self.entity(p).home();
        h.recipe = h.recipe & !(3 << (slot * 2)) | v << (slot * 2);
    }

    fn tray_reset(&mut self, p: IVec3, slot: usize) {
        self.entity(p).data[slot] = 0;
        self.tray_set(p, slot, 0);
    }

    /// BambooTrayBlockEntity.serverTick：每 19 刻，淋雨或滴水石滴水就泡，不下雨又露天就晒。
    pub(crate) fn tick_kc_tray(&mut self, p: IVec3) {
        let off = (p.x + p.y + p.z) as i64;
        if (self.lv.time as i64 + off).rem_euclid(19) != 0 {
            return;
        }
        let wet = self.raining_at(p + vec(UP)) || self.drip_into(p) == Some(false);
        let dry = !self.lv.weather.is_raining() && self.tray_sun(p);
        if !wet && !dry {
            return;
        }
        let sub = if wet { 2 } else { 1 };
        for slot in 0..4 {
            let Some(s) = self.entity(p).items[slot] else { continue };
            let state = self.tray_state(p, slot);
            if state == sub {
                continue;
            }
            let Some(r) = tray_recipe(s.id, wet) else {
                self.entity(p).data[slot] = 0;
                continue;
            };
            if state != 0 {
                self.tray_reset(p, slot);
            }
            let dur = r.int("duration", 1800).min(u16::MAX as u32) as u16;
            let prog = self.entity(p).data[slot].saturating_add(19);
            self.entity(p).data[slot] = prog;
            if prog >= dur
                && let Some(o) = r.out
            {
                let n = (o.count as u32 * s.count as u32).min(crate::item::max_stack(o.id) as u32) as u8;
                self.entity(p).items[slot] = Some(Stack { count: n, ..o });
                self.entity(p).data[slot] = dur;
                self.tray_set(p, slot, sub);
            }
        }
    }

    /// hasDryingExposure：上面看得见天，或者一路往上只有空气、无色玻璃和别的竹筛。
    fn tray_sun(&self, p: IVec3) -> bool {
        let up = p + vec(UP);
        if self.world.roof(up.x, up.z) <= up.y {
            return true;
        }
        (up.y..world::WORLD_HEIGHT).all(|y| {
            let s = self.get(IVec3::new(p.x, y, p.z));
            s == AIR || named(s, "glass") || named(s, "glass_pane") || kind(s) == Kind::KcTray
        })
    }

    /// FruitBasketBlock.useItemOn：潜行拿出第一格，拿着东西就往里塞（能放进容器的才行）。
    pub(crate) fn use_kc_fruit(&mut self, p: IVec3, u: &Use, h: &mut Hand) -> Did {
        if u.shift {
            if let Some(i) = self.entity(p).items.iter().position(|s| s.is_some()) {
                let s = self.entity(p).items[i].take();
                h.give.extend(s);
                self.lv.sound(p, "entity.item_frame.remove_item", 1.0, 1.0);
            }
            return Did::Done;
        }
        let Some(s) = *h.held else { return Did::Pass };
        // canFitInsideContainerItems：潜影盒、收纳袋这类不行
        if s.name() == "transmutation_lunch_bag" {
            return Did::Pass;
        }
        if s.name().ends_with("shulker_box") || s.name().ends_with("bundle") {
            return Did::Done;
        }
        let max = crate::item::max_stack(s.id);
        let mut left = s.count;
        let items = &mut self.entity(p).items;
        for t in items.iter_mut().flatten() {
            if t.id == s.id && t.tag == s.tag && t.count < max {
                let m = left.min(max - t.count);
                t.count += m;
                left -= m;
            }
        }
        for t in items.iter_mut() {
            if left > 0 && t.is_none() {
                let m = left.min(max);
                *t = Some(Stack { count: m, ..s });
                left -= m;
            }
        }
        if left != s.count {
            *h.held = s.with(left);
            self.lv.sound(p, "entity.item_frame.add_item", 1.0, 1.0);
        }
        Did::Done
    }

    /// KitchenwareRacksBlock.useItemOn：按点在左半还是右半，挂一件工具 / 空手取下来。
    pub(crate) fn use_kc_racks(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        // hit 相对中心，转到 facing 反面朝南的坐标里看 x
        let back = opposite(facing_of(id));
        let d = u.point - (p.as_dvec3() + 0.5);
        let yaw = (crate::furniture::yaw(back) as f64).to_radians();
        let x = d.x * yaw.cos() + d.z * yaw.sin();
        let slot = if x > 0.0 { 0 } else { 1 };
        let have = self.entity(p).items[slot];
        match (*h.held, have) {
            (None, Some(s)) => {
                self.entity(p).items[slot] = None;
                hand_give(h, Some(s));
                self.lv.sound(p, "entity.item_frame.remove_item", 1.0, 1.0);
                Did::Done
            }
            (Some(s), None) if is_tool(&s) => {
                self.entity(p).items[slot] = Some(Stack { count: 1, ..s });
                *h.held = s.with(s.count - 1);
                self.lv.sound(p, "entity.item_frame.add_item", 1.0, 1.0);
                Did::Done
            }
            _ => Did::Pass,
        }
    }

    /// ShawarmaSpitBlock.useItemOn：上下两半各串一份（最多 8 个），能在营火上烤的才行；拿的时候通着电烫手。
    pub(crate) fn use_kc_spit(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        if u.shift {
            return Did::Pass;
        }
        let (cooking, cooked, time) = {
            let be = self.entity(p);
            (be.items[0], be.items[1], be.data[0])
        };
        if cooking.is_none()
            && cooked.is_none()
            && let Some(s) = *h.held
            && let Some((out, t)) = rules().campfire(s.id)
        {
            let n = s.count.min(8);
            let be = self.entity(p);
            be.items[0] = Some(Stack { count: n, ..s });
            be.items[1] = Stack::new(out, n).into();
            be.data[0] = t;
            *h.held = s.with(s.count - n);
            let (v, pitch) = (0.5 + self.float(), self.float() * 0.7 + 0.6);
            self.lv.sound(p, "entity.item_frame.add_item", v, pitch);
            return Did::Done;
        }
        let take = if time == 0 { cooked } else { cooking };
        let Some(s) = take else { return Did::Pass };
        let be = self.entity(p);
        be.items = vec![None, None];
        be.data[0] = 0;
        if on(id, "powered") {
            h.hurt = (crate::vitals::Cause::InFire, h.hurt.1 + 1.0);
        }
        h.give.push(s);
        let (v, pitch) = (0.5 + self.float(), self.float() * 0.7 + 0.6);
        self.lv.sound(p, "entity.item_frame.remove_item", v, pitch);
        Did::Done
    }

    /// ShawarmaSpitBlockEntity.tick（通着电才转）：冒烟噼啪，烤好了嗤一声。
    pub(crate) fn tick_kc_spit(&mut self, p: IVec3, id: BlockId) {
        if !on(id, "powered") {
            return;
        }
        let (cooking, cooked, time) = {
            let be = self.entity(p);
            (be.items[0], be.items[1], be.data[0])
        };
        if cooking.is_none() && cooked.is_none() {
            return;
        }
        if self.float() < 0.25 {
            self.lv.puff("cooking", p.as_dvec3() + 0.5, glam::DVec3::new(0.25, 0.2, 0.25), 1);
        }
        if self.int(20) == 0 {
            let (v, pitch) = (0.5 + self.float(), self.float() * 0.7 + 0.6);
            self.lv.sound(p, "block.campfire.crackle", v, pitch);
        }
        if cooking.is_some() {
            if time > 0 {
                self.entity(p).data[0] = time - 1;
            } else {
                let (v, pitch) = (0.5 + self.float(), self.float() * 0.7 + 0.6);
                self.lv.sound(p, "block.fire.extinguish", v, pitch);
                self.entity(p).items[0] = None;
            }
        }
    }

    /// ShawarmaSpitBlock.neighborChanged：两半任一半有信号就通电。
    pub(crate) fn kc_spit_signal(&mut self, p: IVec3, id: BlockId) {
        let other = p + vec(if reg().is(id, "half", "lower") { UP } else { DOWN });
        let v = self.powered(p) || self.powered(other);
        if v != on(id, "powered") {
            self.set(p, withb(id, "powered", v));
        }
    }
}

// ---------------- 森罗厨房：茶壶 ----------------
// 方块实体：items[0] 放进去的料，items[1] 煮好的茶（12 杯）；data[0] 状态（0 放料 / 1 煮着 / 2 煮好），
// data[1] 壶里的水（0 空 / 1 水 / 2 岩浆 / 3 牛奶），data[2] 还要几刻 + 1（0 = -1）。
// 茶壶物品的 tag：状态 2 位 | 水 2 位 << 2 | 杯数 4 位 << 4 | 茶 16 位 << 8。

const TEA_FLUIDS: [(&str, &str, &str); 3] = [("minecraft:water", "water_bucket", "item.bucket.empty"), ("minecraft:lava", "lava_bucket", "item.bucket.empty_lava"), ("minecraft:milk", "milk_bucket", "item.bucket.empty")];

/// 桶 → 壶里的水编号。
fn bucket_fluid(name: &str) -> Option<u16> {
    TEA_FLUIDS.iter().position(|f| f.1 == name).map(|i| i as u16 + 1)
}

/// TeapotRecipe：料 + 水对得上。
fn teapot_recipe(item: BlockId, fluid: u16) -> Option<&'static super::Recipe> {
    let f = TEA_FLUIDS.get((fluid as usize).checked_sub(1)?)?.0;
    super::recipes("kaleidoscope_cookery:teapot").iter().find(|r| r.raw["tea_fluid"].as_str() == Some(f) && r.ins.first().is_some_and(|i| i.contains(&item)))
}

/// 茶壶物品里倒得出来的茶（TeapotItem.getPourOut）。
pub fn teapot_pour_out(s: &Stack) -> Option<BlockId> {
    (s.name() == "teapot" && s.tag & 3 == 2 && (s.tag >> 4 & 15) > 0).then_some((s.tag >> 8) as BlockId)
}

/// TeapotItem.pourOut：少一杯，倒光了变回空壶。
pub fn teapot_poured(s: Stack) -> Stack {
    let n = (s.tag >> 4 & 15).saturating_sub(1);
    Stack { tag: if n == 0 { 0 } else { s.tag & !(15 << 4) | n << 4 }, ..s }
}

/// 状态 0 时壶里有没有水（物品）。
fn teapot_item_fluid(s: &Stack) -> u16 {
    if s.tag & 3 == 0 { (s.tag >> 2 & 3) as u16 } else { 0 }
}

impl Edits<'_> {
    fn teapot_state(&mut self, p: IVec3) -> (u16, u16, i32) {
        let be = self.entity(p);
        (be.data[0], be.data[1], be.data[2] as i32 - 1)
    }

    fn teapot_tick_set(&mut self, p: IVec3, t: i32) {
        self.entity(p).data[2] = (t + 1).clamp(0, u16::MAX as i32) as u16;
    }

    /// TeapotBlockEntity.getDrops：放料时料和带水的壶，煮着只给空壶，煮好了壶里带着茶。
    pub(crate) fn teapot_drops(&mut self, p: IVec3) -> Vec<Stack> {
        let Some(be) = self.lv.entities.get_mut(&p) else { return Stack::named("teapot", 1).into_iter().collect() };
        let items = std::mem::take(&mut be.items);
        let (status, fluid) = (be.data[0], be.data[1]);
        let mut out = Vec::new();
        let tag = match status {
            0 => {
                out.extend(items.first().copied().flatten());
                (fluid as u32) << 2
            }
            1 => 0,
            _ => items.get(1).copied().flatten().map_or(0, |r| 2 | (r.count.min(15) as u32) << 4 | (r.id as u32) << 8),
        };
        out.extend(Stack::named("teapot", 1).map(|s| Stack { tag, ..s }));
        out
    }

    /// 放下带东西的茶壶：装回去（BlockItem 的方块实体数据）。
    pub(crate) fn teapot_unpack(&mut self, p: IVec3, s: Stack) {
        let be = self.entity(p);
        be.items.resize(2, None);
        be.data = [0; 4];
        match s.tag & 3 {
            0 => be.data[1] = (s.tag >> 2 & 3) as u16,
            _ => {
                be.data[0] = 2;
                be.data[1] = 1;
                be.items[1] = Some(Stack::new((s.tag >> 8) as BlockId, (s.tag >> 4 & 15) as u8));
            }
        }
    }

    /// TeapotBlock.useItemOn。
    pub(crate) fn use_kc_teapot(&mut self, p: IVec3, u: &Use, h: &mut Hand) -> Did {
        let (status, fluid, _) = self.teapot_state(p);
        let say = |h: &mut Hand, k: &'static str| h.say = Some((k, vec![]));
        let name = h.held.map_or("", |s| s.name());
        if let Some(f) = bucket_fluid(name) {
            if status != 0 {
                say(h, "tooltip.kaleidoscope_cookery.teapot.add_tea_fluid.state_incorrect");
            } else if fluid != 0 {
                say(h, "tooltip.kaleidoscope_cookery.teapot.add_tea_fluid.has_fluid");
            } else {
                self.entity(p).data[1] = f;
                self.lv.sound(p, TEA_FLUIDS[f as usize - 1].2, 1.0, 1.0);
                h.trade(Stack::named("bucket", 1));
            }
            return Did::Done;
        }
        if name == "bucket" {
            if status == 0 && fluid != 0 && self.entity(p).items[0].is_none() {
                self.entity(p).data[1] = 0;
                self.teapot_tick_set(p, -1);
                self.lv.sound(p, if fluid == 2 { "item.bucket.fill_lava" } else { "item.bucket.fill" }, 1.0, 1.0);
                h.trade(Stack::named(TEA_FLUIDS[fluid as usize - 1].1, 1));
            } else {
                say(h, "tooltip.kaleidoscope_cookery.teapot.take_tea_fluid.blocked");
            }
            return Did::Done;
        }
        if let Some(s) = *h.held {
            if status != 0 {
                say(h, "tooltip.kaleidoscope_cookery.teapot.add_ingredient.state_incorrect");
            } else if fluid == 0 {
                say(h, "tooltip.kaleidoscope_cookery.teapot.add_ingredient.no_fluid");
            } else if self.entity(p).items[0].is_some() {
                say(h, "tooltip.kaleidoscope_cookery.teapot.add_ingredient.has_ingredient");
            } else {
                self.entity(p).items[0] = Some(Stack { count: 1, ..s });
                self.teapot_tick_set(p, 200);
                *h.held = s.with(s.count - 1);
            }
            return Did::Done;
        }
        if u.shift {
            if status == 0 && let Some(s) = self.entity(p).items[0].take() {
                hand_give(h, Some(s));
            }
            return Did::Done;
        }
        // takeTeapot：整个拿起来
        if status == 1 {
            say(h, "tooltip.kaleidoscope_cookery.teapot.take_teapot.state_incorrect");
            return Did::Done;
        }
        for s in self.teapot_drops(p) {
            hand_give(h, Some(s));
        }
        let pitch = 0.8 + self.float() * 0.2;
        self.lv.sound(p, "block.lantern.break", 0.6, pitch);
        self.set(p, AIR);
        Did::Done
    }

    /// 下面是点着的（有 lit 就看 lit，没有就看 heat_source_blocks_without_lit 标签）。
    fn teapot_heat(&self, p: IVec3) -> bool {
        let b = self.get(p + vec(DOWN));
        if reg().get(b, "lit").is_some() { on(b, "lit") } else { btag(b, "kaleidoscope_cookery:heat_source_blocks_without_lit") }
    }

    /// TeapotBlockEntity.tick。
    pub(crate) fn tick_kc_teapot(&mut self, p: IVec3) {
        let (status, fluid, t) = self.teapot_state(p);
        let hash = (p.y as i64 + p.z as i64 * 31) * 31 + p.x as i64;
        let at = |k: i64, time: u64| (time as i64 + hash).rem_euclid(k) == 0;
        let time = self.lv.time;
        match status {
            0 if at(23, time) => {
                if fluid == 0 || !self.teapot_heat(p) {
                    return;
                }
                self.teapot_processing(p);
                let Some(input) = self.entity(p).items[0] else { return };
                if t > 0 {
                    self.teapot_tick_set(p, (t - 23).max(-1));
                    return;
                }
                let (out, ticks) = match teapot_recipe(input.id, fluid) {
                    Some(r) => (r.out.map(|o| Stack { count: 12, ..o }), r.int("time", 240) as i32),
                    None => (Stack::named("mystery_tea", 4), 2400),
                };
                let be = self.entity(p);
                be.items[1] = out;
                be.data[0] = 1;
                self.teapot_tick_set(p, ticks);
            }
            1 if at(23, time) => {
                if !self.teapot_heat(p) {
                    return;
                }
                self.teapot_processing(p);
                if t > 0 {
                    self.teapot_tick_set(p, (t - 23).max(-1));
                    return;
                }
                self.entity(p).data[0] = 2;
                self.teapot_tick_set(p, -1);
            }
            2 if at(11, time) => {
                let boil = self.teapot_heat(p);
                self.entity(p).data[3] = boil as u16;
                if boil {
                    let pitch = 0.8 + self.float() * 0.2;
                    self.lv.sound(p, "block.fire.extinguish", 0.4, pitch);
                    let at = p.as_dvec3() + glam::DVec3::new(0.5 + (self.float() as f64 - 0.5), 0.6 + self.float() as f64 / 5.0, 0.5 + (self.float() as f64 - 0.5));
                    self.lv.puff("cooking", at, glam::DVec3::new(0.025, 0.1, 0.025), 3);
                } else {
                    self.teapot_steam(p);
                }
            }
            _ => {}
        }
    }

    fn teapot_processing(&mut self, p: IVec3) {
        let pitch = 0.8 + self.float() * 0.2;
        self.food_sound(p, "cookery.block.teapot.processing", 0.6, pitch);
        self.teapot_steam(p);
    }

    /// onFinishEffects：壶嘴冒一口热气。
    fn teapot_steam(&mut self, p: IVec3) {
        let s = |e: &mut Self| e.float() as f64 / 4.0 * if e.int(2) == 0 { 1.0 } else { -1.0 };
        let at = p.as_dvec3() + glam::DVec3::new(0.5 + s(self), 0.8 + self.float() as f64 / 3.0, 0.5 + s(self));
        self.lv.puff("cooking", at, glam::DVec3::ZERO, 1);
    }

    /// TeapotBlock.randomTick：空壶在滴水石锥下面，过一会儿接满水 / 岩浆。
    pub(crate) fn teapot_drip_check(&mut self, p: IVec3) {
        let (status, fluid, _) = self.teapot_state(p);
        if status != 0 || fluid != 0 || self.entity(p).items[0].is_some() {
            return;
        }
        if self.drip_into(p).is_some() {
            let tip = (1..=11).find(|&k| self.get(p + IVec3::Y * k) != AIR).unwrap_or(1);
            self.lv.schedule(p, 50 + tip as u64, 0, false);
        }
    }

    /// TeapotBlock.tick：接到了。
    pub(crate) fn teapot_drip_fill(&mut self, p: IVec3) {
        let (status, fluid, _) = self.teapot_state(p);
        if status != 0 || fluid != 0 || self.entity(p).items[0].is_some() {
            return;
        }
        let Some(lava) = self.drip_into(p) else { return };
        self.entity(p).data[1] = if lava { 2 } else { 1 };
        self.lv.sound(p, if lava { "block.pointed_dripstone.drip_lava_into_cauldron" } else { "block.pointed_dripstone.drip_water_into_cauldron" }, 1.0, 1.0);
    }

    /// TeapotItem.use：空茶壶对着水 / 岩浆源舀一壶。
    pub fn teapot_scoop(&mut self, hit: IVec3, h: &mut Hand) -> bool {
        let Some(s) = *h.held else { return false };
        if teapot_item_fluid(&s) != 0 || s.tag & 3 != 0 {
            return false;
        }
        let id = self.get(hit);
        let Some(f) = crate::fluid::fluid_of(id).filter(|f| f.source && (f.water() || f.lava())) else { return false };
        let _ = id;
        if self.scoop(hit).is_none() {
            return false;
        }
        let code = if f.lava() { 2 } else { 1 };
        *h.held = Some(Stack { tag: code << 2, ..s });
        true
    }

    /// EmptyCupBlock / TeacupBlock 里拿茶壶倒茶。返回 None = 不是能倒的茶壶。
    fn pour_tea(&mut self, p: IVec3, h: &mut Hand) {
        let Some(s) = *h.held else { return };
        *h.held = Some(teapot_poured(s));
        self.lv.sound(p, "block.brewing_stand.brew", 1.0, 1.0);
        let r = 0.12 + self.float() as f64 * 0.04;
        self.lv.puff("cooking", p.as_dvec3() + glam::DVec3::new(0.5, 0.35, 0.5), glam::DVec3::new(r, 0.08, r), 4);
    }
}

/// 茶壶的方块实体要几格。
pub(crate) const TEAPOT_SLOTS: usize = 2;

// ---------------- 森罗厨房：垃圾桶 ----------------
// 方块实体：三格；data[0] / data[1] / data[2] = 放进去 / 拿出来 / 摔进去那一刻（时间低 16 位，0 = 没有），客户端拿来放动画。

/// 动画开始的刻（不能是 0）。
fn stamp(time: u64) -> u16 {
    (time as u16).max(1)
}

impl Edits<'_> {
    /// TrashCanBlock.useItemOn：空手潜行拿出最后放的那组，手里有东西就整组扔进去（放不下就挤掉最早的）。
    pub(crate) fn use_kc_trash(&mut self, p: IVec3, h: &mut Hand) -> Did {
        let time = self.lv.time;
        let Some(s) = *h.held else {
            if !h.shift {
                return Did::Pass;
            }
            let be = self.entity(p);
            let Some(i) = (0..be.items.len()).rev().find(|&i| be.items[i].is_some()) else { return Did::Done };
            *h.held = be.items[i].take();
            be.data[1] = stamp(time);
            self.trash_fx(p, "block.barrel.close", 0.8);
            self.inventory_changed(p);
            return Did::Done;
        };
        let be = self.entity(p);
        let left = crate::item::insert(&mut be.items, s);
        if left == s.count {
            // 满了：往前挤一格，最早的那组没了
            be.items.remove(0);
            be.items.push(Some(s));
            *h.held = None;
        } else {
            *h.held = s.with(left);
        }
        be.data[0] = stamp(time);
        self.trash_fx(p, "block.barrel.open", 0.5);
        self.inventory_changed(p);
        Did::Done
    }

    fn trash_fx(&mut self, p: IVec3, sound: &str, pitch: f32) {
        self.lv.puff("smoke", p.as_dvec3() + DVec3::new(0.5, 1.25, 0.5), DVec3::new(0.25, 0.05, 0.25), 3);
        self.lv.sound(p, sound.to_string(), 1.0, pitch);
    }

    /// TrashCanBlock.fallOn：从 1 格以上摔进去就坐在里面（屁股 0.875 高，脸朝桶的朝向）。
    pub(crate) fn kc_trash_fall(&mut self, p: IVec3, id: BlockId, distance: f64) -> Option<Did> {
        if kind(id) != Kind::KcTrash || distance <= 1.0 {
            return None;
        }
        let time = self.lv.time;
        self.entity(p).data[2] = stamp(time);
        let yaw = crate::furniture::yaw(facing_of(id));
        Some(Did::Sit { pos: p, at: p.as_dvec3() + DVec3::new(0.5, 0.875, 0.5), yaw: Some(yaw) })
    }

    /// TrashCanBlock.entityInside（通电时）：掉在桶顶上那 1/16 格里的掉落物，桶里有同样的东西就收进那一格，
    /// 放不下的也一起没了（原版就是直接 discard）。
    pub(crate) fn kc_trash_suck(&mut self) {
        for k in 0..self.lv.loose.len() {
            let l = self.lv.loose[k];
            let Some(s) = l.stack else { continue };
            let cell = (l.pos + DVec3::new(0.0, 0.01, 0.0)).floor().as_ivec3();
            let id = self.get(cell);
            if kind(id) != Kind::KcTrash || !on(id, "powered") || l.pos.y + 0.25 <= cell.y as f64 + 15.0 / 16.0 {
                continue;
            }
            let be = self.entity(cell);
            let Some(i) = be.items.iter().position(|t| t.is_some_and(|t| t.id == s.id)) else { continue };
            crate::item::put(&mut be.items[i], s);
            self.lv.loose[k].stack = None;
            self.lv.puff("cloud", l.pos + DVec3::new(0.0, 0.2125, 0.0), DVec3::splat(0.1), 1);
            self.inventory_changed(cell);
        }
    }

    /// TrashCanBlock.neighborChanged：跟着红石信号开关。
    pub(crate) fn kc_trash_signal(&mut self, p: IVec3, id: BlockId) {
        let v = self.powered(p);
        if v != on(id, "powered") {
            self.set(p, withb(id, "powered", v));
        }
    }
}

// ---------------- 森罗厨房：茶旗 ----------------
// 方块实体 data[0] = 底色 + 1（0 = 红），data[1] = 图案 + 1（0 = 默认的“茶”字）。茶旗物品的 tag 一样：底色 + 1 | 图案 + 1 << 5。

/// TeaBannerBlockEntity.getPatternTexture 认的旗帜图案。
pub const BANNER_PATTERNS: [&str; 8] = ["creeper", "skull", "flower", "mojang", "globe", "piglin", "flow", "guster"];

/// 底色（DyeColor 序号）。
pub fn banner_color(data: u16) -> &'static str {
    DYES[if data == 0 { 14 } else { (data as usize - 1).min(15) }]
}

/// 图案贴图名。
pub fn banner_pattern(data: u16) -> &'static str {
    BANNER_PATTERNS.get((data as usize).wrapping_sub(1)).copied().unwrap_or("tea")
}

impl Edits<'_> {
    /// TeaBannerBlock.useItemOn：染料换底色，旗帜图案换图案（换下来的弹出来），剪刀剪掉图案。
    pub(crate) fn use_kc_banner(&mut self, p: IVec3, h: &mut Hand) -> Did {
        let Some(s) = *h.held else { return Did::Pass };
        let name = s.name();
        if let Some(c) = name.strip_suffix("_dye").and_then(|c| DYES.iter().position(|d| *d == c)) {
            let be = self.entity(p);
            if banner_color(be.data[0]) == DYES[c] {
                return Did::Pass;
            }
            be.data[0] = c as u16 + 1;
            h.spend();
            self.lv.sound(p, "item.dye.use", 1.0, 1.0);
            self.inventory_changed(p);
            return Did::Done;
        }
        if let Some(k) = name.strip_suffix("_banner_pattern").and_then(|n| BANNER_PATTERNS.iter().position(|d| *d == n)) {
            let be = self.entity(p);
            let old = be.data[1];
            if old == k as u16 + 1 {
                return Did::Pass;
            }
            be.data[1] = k as u16 + 1;
            h.spend();
            if old != 0
                && let Some(s) = Stack::named(&format!("{}_banner_pattern", banner_pattern(old)), 1)
            {
                self.pop(p, s);
            }
            self.lv.sound(p, "block.wool.place", 1.0, 1.0);
            self.inventory_changed(p);
            return Did::Done;
        }
        if name == "shears" && self.entity(p).data[1] != 0 {
            let be = self.entity(p);
            let old = std::mem::take(&mut be.data[1]);
            if let Some(s) = Stack::named(&format!("{}_banner_pattern", banner_pattern(old)), 1) {
                self.pop(p, s);
            }
            h.wear();
            self.lv.sound(p, "entity.sheep.shear", 1.0, 1.0);
            self.inventory_changed(p);
            return Did::Done;
        }
        Did::Pass
    }

    /// 掉一面带着底色和图案的茶旗（战利品表是空的，全靠 getDrops）。
    pub(crate) fn banner_drops(&mut self, p: IVec3) -> Vec<Stack> {
        let d = self.lv.entities.get(&p).map_or([0; 4], |b| b.data);
        Stack::named("tea_banner", 1).map(|s| Stack { tag: d[0] as u32 | (d[1] as u32) << 5, ..s }).into_iter().collect()
    }

    pub(crate) fn banner_unpack(&mut self, p: IVec3, s: Stack) {
        let be = self.entity(p);
        be.data[0] = (s.tag & 31).min(16) as u16;
        be.data[1] = (s.tag >> 5 & 15).min(BANNER_PATTERNS.len() as u32) as u16;
    }
}

// ---------------- 森罗厨房：菜谱 ----------------
// 菜谱物品的 tag：Level::packs 里一份 [做出来的菜, 炒锅 / 汤锅, 料……]（0 = 白纸）。
// 菜谱方块：items[0] 就是贴上去的那张菜谱。

/// 菜谱上记的：(做出来的菜, 是不是汤锅, 料)。
pub fn recipe_record(packs: &[Vec<Slot>], tag: u32) -> Option<(Stack, bool, Vec<Stack>)> {
    let l = packs.get((tag as usize).checked_sub(1)?)?;
    let out = (*l.first()?)?;
    let stock = l.get(1).copied().flatten()?.name() == "stockpot";
    Some((out, stock, l.iter().skip(2).flatten().copied().collect()))
}

impl Edits<'_> {
    /// 汤锅现在这锅料会出什么（StockpotRecipe → FlexStockpotRecipe → 可疑的炖菜）。
    fn stock_out(&mut self, p: IVec3) -> Stack {
        let be = self.entity(p);
        let inputs: Vec<BlockId> = be.items[..9].iter().flatten().map(|s| s.id).collect();
        let base = SOUPS.get(be.data[3] as usize).map_or("minecraft:water", |s| s.0);
        let mut seen = Vec::new();
        for &i in &inputs {
            if !seen.contains(&i) {
                seen.push(i);
            }
        }
        for (t, have) in [("kaleidoscope_cookery:stockpot", &inputs[..]), ("kaleidoscope_cookery:flex_stockpot", &seen[..])] {
            if let Some(out) = super::recipes(t).iter().find(|r| r.raw["soup_base"].as_str().unwrap_or("minecraft:water") == base && super::matches(&r.ins, have)).and_then(|r| r.out) {
                return out;
            }
        }
        Stack::named("suspicious_stew", 1).unwrap()
    }

    /// RecipeItem.useOn 对着炒锅 / 汤锅：白纸记下锅里的料和会做出的菜；记过的从背包里一键下料。
    /// 返回 false = 不是锅（照常放下菜谱方块）。
    pub(crate) fn use_recipe_item(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> bool {
        let stock = match kind(id) {
            Kind::KcPot => false,
            Kind::KcStockpot => true,
            _ => return false,
        };
        let Some(held) = *h.held else { return false };
        let n = if stock { 11 } else { 10 };
        if self.entity(p).items.len() < n {
            self.entity(p).items.resize(n, None);
        }
        let be = self.entity(p);
        let status = be.data[0];
        let inputs: Vec<Stack> = be.items[..9].iter().flatten().copied().collect();
        // 炒锅要在下料（0），汤锅要在放了汤底（1）
        let ready = if stock { status == 1 } else { status == 0 };
        match recipe_record(&self.lv.packs, held.tag) {
            None => {
                if !ready || inputs.is_empty() {
                    return true;
                }
                let out = if stock { self.stock_out(p) } else { pot_recipe(&inputs.iter().map(|s| s.id).collect::<Vec<_>>()).0 };
                let kind_item = Stack::named(if stock { "stockpot" } else { "pot" }, 1);
                let list: Vec<Slot> = [Some(out), kind_item].into_iter().chain(inputs.iter().map(|s| s.with(1))).collect();
                let tag = self.lv.pack(list);
                // itemInHand.split(1)：创造模式也拿走一张
                *h.held = held.with(held.count - 1);
                h.give.push(Stack { count: 1, tag, ..held });
                true
            }
            Some((_, rec_stock, want)) => {
                let has_oil = stock || on(id, "has_oil");
                if rec_stock != stock || !ready || !has_oil || !inputs.is_empty() || stock && on(id, "has_lid") {
                    return true;
                }
                self.put_recipe(p, stock, &want, h);
                true
            }
        }
    }

    /// RecipeItem.handlePutRecipe：背包（36 格）里料够才一次全扣、全下锅；不够就说缺什么。
    fn put_recipe(&mut self, p: IVec3, stock: bool, want: &[Stack], h: &mut Hand) {
        let Some(bag) = h.bag.as_mut() else { return };
        let mut need: Vec<(BlockId, u32)> = Vec::new();
        for s in want {
            match need.iter_mut().find(|(i, _)| *i == s.id) {
                Some(n) => n.1 += 1,
                None => need.push((s.id, 1)),
            }
        }
        let have = |id: BlockId| bag.iter().flatten().filter(|s| s.id == id).map(|s| s.count as u32).sum::<u32>();
        let missing: Vec<(BlockId, u32)> = need.iter().filter(|(i, n)| have(*i) < *n).map(|&(i, n)| (i, n - have(i))).collect();
        if !missing.is_empty() {
            h.say = Some(("tooltip.kaleidoscope_cookery.recipe_item.missing", missing.iter().flat_map(|&(i, n)| [Arg::Item(i), Arg::Num(n as i32)]).collect()));
            return;
        }
        for (i, mut n) in need {
            for slot in bag.iter_mut() {
                if n == 0 {
                    break;
                }
                if let Some(s) = *slot
                    && s.id == i
                {
                    let k = n.min(s.count as u32);
                    *slot = s.with(s.count - k as u8);
                    n -= k;
                }
            }
        }
        // addAllIngredients
        for (i, s) in want.iter().take(9).enumerate() {
            if let Some(c) = rules().remainder(s.id) {
                h.give.push(c);
            }
            self.entity(p).items[i] = s.with(1);
        }
        if stock {
            let pitch = ((self.float() - self.float()) * 0.7 + 1.0) * 2.0;
            self.lv.sound(p, "entity.item.pickup", 0.2, pitch);
        } else {
            self.lv.sound(p, "block.lantern.place", 1.0, 0.5);
        }
        self.inventory_changed(p);
    }

    /// RecipeBlock.useItemOn：空手把贴着的菜谱揭下来（方块没了，不掉东西）。
    pub(crate) fn use_kc_recipe(&mut self, p: IVec3, h: &mut Hand) -> Did {
        if h.held.is_some() {
            return Did::Pass;
        }
        let Some(s) = self.entity(p).items.first_mut().and_then(|s| s.take()) else { return Did::Pass };
        *h.held = Some(s);
        self.set(p, AIR);
        self.food_sound(p, "cookery.block.recipe_block", 1.0, 1.0);
        Did::Done
    }
}

// ---------------- 森罗厨房：镰刀 ----------------

impl Edits<'_> {
    /// SickleItem.useOn：以点的那格为中心 5×2×5 收割——熟了的茶树、作物收一份退回 0 龄，草、花这类直接割掉。
    pub(crate) fn kc_sickle(&mut self, p: IVec3, h: &mut Hand) -> bool {
        let tool = *h.held;
        for x in -2..=2 {
            for y in 0..=1 {
                for z in -2..=2 {
                    self.sickle_one(p + IVec3::new(x, y, z), tool, h.creative);
                }
            }
        }
        self.lv.sound(h.eye.floor().as_ivec3(), "entity.player.attack.sweep", 1.0, 1.0);
        h.wear();
        true
    }

    fn sickle_one(&mut self, mut q: IVec3, tool: Slot, creative: bool) {
        let mut id = self.get(q);
        if id == AIR || btag(id, "kaleidoscope_cookery:sickle_harvest_blacklist") {
            return;
        }
        let crop = is(id, "CropBlock");
        if kind(id) == Kind::KcTea || crop {
            if kind(id) == Kind::KcRice {
                q -= IVec3::Y * num(id, "location") as i32;
                id = self.get(q);
            }
            if !reg().block(id).has("age") || num(id, "age") < crate::grow::max_age(id) {
                return;
            }
            // playerDestroy（空手的战利品表）+ 退回 0 龄，原地碎一下
            for s in self.drops(q, id, None) {
                self.pop(q, s);
            }
            self.lv.events.push(crate::level::Event::Broke { pos: q, id });
            if kind(id) == Kind::KcRice {
                self.rice_age(q, 0);
            } else {
                self.set(q, set_num(id, "age", 0));
            }
            return;
        }
        if is(id, "VegetationBlock") {
            self.dig_quiet(q, tool, creative);
        }
    }
}

// ---------------- 森罗厨房：转化便当袋 ----------------
// 物品 tag：Level::packs 里一份 24 格（0 = 空袋子）。

pub const LUNCH_SLOTS: usize = 24;

/// 袋子里的 24 格。
pub fn lunch_items(packs: &[Vec<Slot>], tag: u32) -> Vec<Slot> {
    let mut v = (tag as usize).checked_sub(1).and_then(|i| packs.get(i)).cloned().unwrap_or_default();
    v.resize(LUNCH_SLOTS, None);
    v
}

/// TransmutationLunchBagItem.canAdd：能吃的（有 FOOD 组件：茶、奶茶这种只能喝的不算），还得能放进容器。
pub fn lunch_can_add(s: &Stack) -> bool {
    let n = s.name();
    let food = crate::vitals::food(n).is_some_and(|f| !(f.drink && f.nutrition == 0));
    food && n != "transmutation_lunch_bag" && !n.ends_with("shulker_box") && !n.ends_with("bundle")
}

/// 往袋子里塞（insertItemStacked），返回塞进去几个。
pub fn lunch_add(items: &mut [Slot], s: Stack) -> u8 {
    if !lunch_can_add(&s) {
        return 0;
    }
    s.count - crate::item::insert(items, s)
}

/// removeOne：第一格不空的整组拿出来。
pub fn lunch_take(items: &mut [Slot]) -> Slot {
    items.iter_mut().find(|s| s.is_some())?.take()
}

impl Edits<'_> {
    /// TransmutationLunchBagItem.useOn 对着果篮：袋子有东西、果篮空着就倒进果篮，不然把果篮里能吃的装进袋子。
    pub(crate) fn lunch_on_basket(&mut self, p: IVec3, h: &mut Hand) -> bool {
        let Some(bag) = *h.held else { return false };
        let mut items = lunch_items(&self.lv.packs, bag.tag);
        let be = self.entity(p);
        be.items.resize(8, None);
        let empty = be.items.iter().all(|s| s.is_none());
        let sound = if bag.tag != 0 && empty {
            for s in items.iter_mut() {
                if let Some(x) = *s {
                    let left = crate::item::insert(&mut be.items, x);
                    *s = x.with(left);
                }
            }
            "item.bundle.remove_one"
        } else {
            for s in be.items.iter_mut() {
                if let Some(x) = *s {
                    let n = lunch_add(&mut items, x);
                    *s = x.with(x.count - n);
                }
            }
            "item.bundle.drop_contents"
        };
        let tag = self.lv.pack(items);
        *h.held = Some(Stack { tag, ..bag });
        let pitch = 0.8 + self.float() * 0.4;
        self.lv.sound(h.eye.floor().as_ivec3(), sound, 0.8, pitch);
        self.inventory_changed(p);
        true
    }
}
