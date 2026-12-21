//! 屠宰工艺（Butchercraft）：肉钩、屠宰台（案板）、绞肉机、兽皮地毯、动物头、屠宰刀、尸体、肥皂、几个效果。照原模组的类写，后端按咱们的方式。
//!
//! 方块实体：
//! - 肉钩（MeatHookBlockEntity，只有 dummy=0 那格用）/ 屠宰台（ButcherBlockBlockEntity，dummy=false 那格）：items[0] 挂着 / 摆着的东西；
//!   data = [第几步, 这一步砍了几下, 藏着工具（displayTools 取反）]。
//! - 绞肉机（GrinderBlockEntity）：items = [料（≤8）, 刀头, 肠衣]；data = [摇了几下, 要摇几下, 一次用几个料, 是灌肠头]；
//!   total[0] = 出什么（配方序号 + 1，0 = 没有）。
//!
//! 和原版不一样的：肉钩、屠宰台下面 / 上面占位的那几格敲掉什么都不掉（原版掉一个肉钩，能无限复制）。

use super::recipes;
use crate::item::{Slot, Stack};
use crate::level::{Event, Kind, kind};
use crate::place::*;
use crate::rules::{Loot, rules};
use crate::uses::{Did, Hand};
use crate::vitals::Effect;
use glam::{DVec3, IVec3};
use serde_json::Value;
use std::sync::LazyLock;
use world::blocks::{opposite, reg};
use world::{AIR, BlockId};

// ---------------- 配方（HookRecipe / ButcherBlockRecipe：AnimatedRecipeItemUse 一步步来） ----------------

/// AnimatedFloat：渲染器里的动画量。
#[derive(Clone, Copy, Debug, Default)]
pub struct AnimF {
    pub min: f32,
    pub max: f32,
    pub offset: f32,
    pub speed: f32,
    pub looping: bool,
    pub pingpong: bool,
}

impl AnimF {
    /// AnimatedFloat.animate(time)。不循环的：speed 第一次让 t + speed ≥ max 就被清成 0，以后一直是 max（渲染器的 timer 全局共用，
    /// 进游戏几帧就到了），这里直接取 max。
    pub fn at(&self, time: f32) -> f32 {
        let m = self.max - self.min;
        if m == 0.0 {
            return 0.0;
        }
        if !self.looping || self.speed == 0.0 {
            return self.max;
        }
        let mut t = time * self.speed % m;
        if self.pingpong && time * self.speed % (m * 2.0) >= m {
            t = m - t;
        }
        t + self.min
    }
}

/// 一步里画的东西（BlacklistedModel）。
pub struct Shown {
    /// true = 独立的方块模型（模型路径），false = 物品。
    pub block: bool,
    pub model: String,
    pub item: Option<BlockId>,
    /// 位置、旋转、缩放，各 xyz。
    pub anim: [[AnimF; 3]; 3],
}

/// 一步（AnimatedRecipeItemUse）。
pub struct Step {
    pub tool: Vec<BlockId>,
    pub count: u8,
    pub uses: u16,
    pub loot: String,
    /// (效果, 刻, 等级, 概率)：nextFloat ≥ 概率才上。
    pub effects: Vec<(Effect, i32, u8, f32)>,
    pub shown: Vec<Shown>,
}

pub struct Butcher {
    pub carcass: Vec<BlockId>,
    pub steps: Vec<Step>,
}

fn load(t: &str) -> Vec<Butcher> {
    let f = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
    recipes(t)
        .iter()
        .filter_map(|r| {
            let carcass: Vec<BlockId> = r.raw["carcass"].as_array()?.iter().filter_map(|n| reg().item(n.as_str()?)).collect();
            let steps = r.raw["tools"]
                .as_array()?
                .iter()
                .map(|s| Step {
                    tool: s["tool"].as_array().into_iter().flatten().filter_map(|n| reg().item(n.as_str()?)).collect(),
                    count: s["count"].as_u64().unwrap_or(1) as u8,
                    uses: s["uses"].as_u64().unwrap_or(1) as u16,
                    loot: s["loot"].as_str().unwrap_or("").to_string(),
                    effects: s["effects"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|e| Some((Effect::parse(e[0].as_str()?)?, e[1].as_i64()? as i32, e[2].as_u64()? as u8, f(&e[3]))))
                        .collect(),
                    shown: s["models"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|m| {
                            let name = m[1].as_str().unwrap_or("").to_string();
                            let block = m[0].as_bool().unwrap_or(false);
                            let anim = std::array::from_fn(|k| {
                                std::array::from_fn(|x| {
                                    let a = &m[2][k][x];
                                    AnimF { min: f(&a[0]), max: f(&a[1]), offset: f(&a[2]), speed: f(&a[3]), looping: a[4].as_bool().unwrap_or(false), pingpong: a[5].as_bool().unwrap_or(false) }
                                })
                            });
                            Shown { block, item: (!block).then(|| reg().item(&name)).flatten(), model: name, anim }
                        })
                        .collect(),
                })
                .collect::<Vec<_>>();
            (!carcass.is_empty() && !steps.is_empty()).then_some(Butcher { carcass, steps })
        })
        .collect()
}

static HOOK: LazyLock<Vec<Butcher>> = LazyLock::new(|| load("butchercraft:meat_hook"));
static BLOCK: LazyLock<Vec<Butcher>> = LazyLock::new(|| load("butchercraft:butcher_block"));

/// 肉钩（true）/ 屠宰台的配方：挂着 / 摆着的东西对得上的第一条。
pub fn butcher_recipe(hook: bool, item: BlockId) -> Option<&'static Butcher> {
    if hook { &HOOK } else { &BLOCK }.iter().find(|r| r.carcass.contains(&item))
}

/// 绞肉机配方（GrinderRecipe）：料、刀头、一次几个料、摇几下、出什么。
pub struct Grind {
    pub ingredient: Vec<BlockId>,
    pub attachment: Vec<BlockId>,
    pub count: u8,
    pub grinds: u16,
    pub out: Stack,
}

static GRINDER: LazyLock<Vec<Grind>> = LazyLock::new(|| {
    recipes("butchercraft:grinder")
        .iter()
        .filter_map(|r| {
            let list = |v: &Value| -> Vec<BlockId> { v.as_array().into_iter().flatten().filter_map(|n| reg().item(n.as_str()?)).collect() };
            Some(Grind {
                ingredient: list(&r.raw["ingredient"]),
                attachment: list(&r.raw["attachment"]),
                count: r.raw["ingredientCount"].as_u64().unwrap_or(1) as u8,
                grinds: r.raw["grinds"].as_u64().unwrap_or(1) as u16,
                out: r.out?,
            })
        })
        .collect()
});

pub fn grinder_recipes() -> &'static [Grind] {
    &GRINDER
}

fn grind_recipe(input: Slot, tip: Slot) -> Option<usize> {
    let (i, t) = (input?, tip?);
    GRINDER.iter().position(|g| g.ingredient.contains(&i.id) && g.attachment.contains(&t.id))
}

// ---------------- 物品 ----------------

/// 尸体（CarcassItem）。
pub fn carcass(id: BlockId) -> bool {
    crate::item::name(id).ends_with("_carcass")
}

/// ToolTipItem / ButcherKnifeItem.appendHoverText：深紫色的一行（翻译键）。
pub fn tooltip(id: BlockId) -> Option<&'static str> {
    match crate::item::name(id) {
        "extruder_tip" | "grinder_tip" => Some("butchercraft.tooltip.grinder_tip"),
        "butcher_knife" => Some("butchercraft.butcherknife.rightclick"),
        _ => None,
    }
}

/// 穿戴（ArmorItem）：(盔甲格 3 头 2 胸 1 腿 0 脚, 模型, 贴图)。护甲值都是 1（BCArmorMaterial.ONE），韧性 0。
pub fn armor(id: BlockId) -> Option<(usize, &'static str, &'static str)> {
    armor_named(crate::item::name(id))
}

pub fn armor_named(n: &str) -> Option<(usize, &'static str, &'static str)> {
    Some(match n {
        "mask" => (3, "MaskModel", "wool_layer_1"),
        "paper_hat" => (3, "PaperHatModel", "paper_layer_1"),
        "apron" => (1, "ApronModel", "wool_layer_2"),
        "gloves" => (2, "GlovesModel", "wool_layer_1"),
        "boots" => (0, "BootsModel", "wool_layer_1"),
        "pig_hood" => (3, "PigHoodModel", "pig_hood_layer_1"),
        "cow_hood" => (3, "CowHoodModel", "cow_hood_layer_1"),
        "sheep_hood" => (3, "SheepHoodModel", "sheep_hood_layer_1"),
        "goat_hood" => (3, "GoatHoodModel", "goat_hood_layer_1"),
        "chicken_mask" => (3, "ChickenMaskModel", "chicken_mask_layer_1"),
        _ => {
            let (c, kind) = n.split_once("_bunny_")?;
            let c = ["black", "brown", "splotched", "gold", "salt", "white"].into_iter().find(|x| *x == c)?;
            let tex = |k: u8| -> &'static str {
                const T: [[&str; 2]; 6] = [
                    ["bunny_black_layer_1", "bunny_black_layer_2"],
                    ["bunny_brown_layer_1", "bunny_brown_layer_2"],
                    ["bunny_splotched_layer_1", "bunny_splotched_layer_2"],
                    ["bunny_gold_layer_1", "bunny_gold_layer_2"],
                    ["bunny_salt_layer_1", "bunny_salt_layer_2"],
                    ["bunny_white_layer_1", "bunny_white_layer_2"],
                ];
                let i = ["black", "brown", "splotched", "gold", "salt", "white"].iter().position(|x| *x == c).unwrap_or(0);
                T[i][k as usize]
            };
            match kind {
                "ears" => (3, "BunnyEarsModel", tex(0)),
                "tail" => (1, "BunnyTailModel", tex(1)),
                _ => return None,
            }
        }
    })
}

/// 头套类（getHumanoidArmorModel 里 original.body.visible = true：戴在头上身子那块也画）。
pub fn shows_body(id: BlockId) -> bool {
    matches!(crate::item::name(id), "pig_hood" | "cow_hood" | "sheep_hood" | "goat_hood" | "chicken_mask")
}

/// ClothingTemptGoal：动物认哪件穿在身上的（这里只有猪、牛、羊、鸡）。
pub fn hood_for(mob: &str) -> Option<&'static str> {
    match mob {
        "pig" => Some("pig_hood"),
        "cow" => Some("cow_hood"),
        "sheep" => Some("sheep_hood"),
        "chicken" => Some("chicken_mask"),
        _ => None,
    }
}

/// 肥皂洗得掉的（SoapableMobEffect）。
pub fn soapable(e: Effect) -> bool {
    matches!(e, Effect::BloodSplatter | Effect::PungentReek | Effect::BloodTrail | Effect::DirtyHands)
}

/// 肥皂用 32 刻（SoapItem.getUseDuration）。
pub const SOAP_TICKS: u32 = 32;

/// 狼的零食（WolfFoodSpecialItem）：给狼上的效果。
pub fn wolf_treat(name: &str) -> Option<Effect> {
    match name {
        "ear" => Some(Effect::Strength),
        "hoof" => Some(Effect::Speed),
        "snout" => Some(Effect::Absorption),
        _ => None,
    }
}

/// ButcherKnifeItem：拿屠宰刀右键宰哪些动物（butchercraft:butcher_knife_animals）、掉哪张表。
pub fn knife_table(mob: &str) -> Option<&'static str> {
    match mob {
        "cow" => Some("butchercraft:butcher_knife/cow"),
        "sheep" => Some("butchercraft:butcher_knife/sheep"),
        "pig" => Some("butchercraft:butcher_knife/pig"),
        "chicken" => Some("butchercraft:butcher_knife/chicken"),
        _ => None,
    }
}

/// 掷一张屠宰工艺的掉落表。
pub fn roll(table: &str, tool: Slot, random: &mut dyn FnMut() -> f64) -> Vec<Stack> {
    rules().table(table, Loot { block: AIR, tool, above: &|_| AIR, random })
}

// ---------------- 方块 ----------------

impl Edits<'_> {
    pub(crate) fn bc_placement(&self, id: BlockId, c: &crate::place::Ctx) -> Option<Option<BlockId>> {
        let p = c.pos;
        let water = self.water_at(p);
        let wl = |s: BlockId| if reg().block(s).has("waterlogged") { withb(s, "waterlogged", water) } else { s };
        Some(match kind(id) {
            // ButcherBlockBlock：朝着玩家看的方向（不是反过来）
            Kind::BcBlock => Some(wl(withb(face(id, c.facing()), "dummy", false))),
            // GrinderBlock：玩家朝向逆时针转一下
            Kind::BcGrinder => Some(wl(face(id, ccw(c.facing())))),
            Kind::BcHook => Some(wl(with(face(id, opposite(c.facing())), "dummy", "0"))),
            // HideBlock.canSurvive：底下不是空气
            Kind::BcHide => (self.get(p + vec(DOWN)) != AIR).then(|| face(id, opposite(c.facing()))),
            _ => return None,
        })
    }

    /// HideBlock.updateShape：底下空了就没了。
    pub(crate) fn bc_shape(&self, id: BlockId, d: usize, n: BlockId) -> Option<BlockId> {
        (kind(id) == Kind::BcHide && d == DOWN && n == AIR).then_some(AIR)
    }

    /// 肉钩（hook = true，挂着的在下面两格）/ 屠宰台（摆着的在上面一格）占位的那几格。
    fn bc_spaces(p: IVec3, hook: bool) -> Vec<IVec3> {
        if hook { vec![p - IVec3::Y, p - IVec3::Y * 2] } else { vec![p + IVec3::Y] }
    }

    /// placeBelow / placeAbove：空着的才放占位。
    fn bc_place_dummies(&mut self, p: IVec3, id: BlockId, hook: bool) {
        for (i, q) in Self::bc_spaces(p, hook).into_iter().enumerate() {
            if self.get(q) == AIR {
                let s = if hook { with(id, "dummy", &(i + 1).to_string()) } else { withb(id, "dummy", true) };
                self.set(q, s);
            }
        }
    }

    /// removeBelow / removeAbove：是同一种方块就拆掉（不掉东西）。
    fn bc_remove_dummies(&mut self, p: IVec3, hook: bool) {
        let k = if hook { Kind::BcHook } else { Kind::BcBlock };
        for q in Self::bc_spaces(p, hook) {
            let n = self.get(q);
            if kind(n) == k {
                self.lv.events.push(Event::Broke { pos: q, id: n });
                let left = self.leftover(n);
                self.set(q, left);
            }
        }
    }

    /// 占位格 → 真正的那格（肉钩往上 dummy 格，屠宰台往下一格）。
    fn bc_main(&self, p: IVec3, id: BlockId) -> Option<IVec3> {
        match kind(id) {
            Kind::BcHook => {
                let d = num(id, "dummy") as i32;
                let q = p + IVec3::Y * d;
                (d == 0 || kind(self.get(q)) == Kind::BcHook && num(self.get(q), "dummy") == 0).then_some(q)
            }
            Kind::BcBlock => {
                if !on(id, "dummy") {
                    return Some(p);
                }
                let q = p - IVec3::Y;
                (kind(self.get(q)) == Kind::BcBlock && !on(self.get(q), "dummy")).then_some(q)
            }
            _ => None,
        }
    }

    /// neighborChanged：挂着 / 摆着东西就把占位补上；占位格转给本体。
    pub(crate) fn bc_neighbor(&mut self, p: IVec3, id: BlockId) {
        let Some(q) = self.bc_main(p, id) else { return };
        let hook = kind(id) == Kind::BcHook;
        let full = self.lv.entities.get(&q).is_some_and(|b| b.items.first().copied().flatten().is_some());
        if full {
            let main = self.get(q);
            self.bc_place_dummies(q, main, hook);
        }
    }

    /// 本体没了：占位一起拆（onRemove → removeBelow / removeAbove）。
    pub(crate) fn bc_removed(&mut self, p: IVec3, was: BlockId) {
        match kind(was) {
            Kind::BcHook if num(was, "dummy") == 0 => self.bc_remove_dummies(p, true),
            Kind::BcBlock if !on(was, "dummy") => self.bc_remove_dummies(p, false),
            _ => {}
        }
    }

    /// 肉钩、屠宰台的右键（MeatHookBlock / ButcherBlockBlock.useItemOn）。
    pub(crate) fn use_bc_station(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let hook = kind(id) == Kind::BcHook;
        let Some(q) = self.bc_main(p, id) else { return Did::Done };
        let main = self.get(q);
        let b = self.entity(q);
        if b.items.is_empty() {
            b.items.resize(1, None);
        }
        let have = b.items[0];
        let [stage, progress, ..] = b.data;
        if h.shift {
            // 潜行：还没动刀才能取下来（extractItem）
            if stage == 0
                && progress == 0
                && let Some(s) = have
            {
                self.entity(q).items[0] = None;
                h.give.push(s);
                self.bc_remove_dummies(q, hook);
            }
            return Did::Done;
        }
        if have.is_none() {
            let room = Self::bc_spaces(q, hook).into_iter().all(|x| self.get(x) == AIR);
            if !room {
                h.say = Some((if hook { "butchercraft.block.meathook.no_space" } else { "butchercraft.block.butcherblock.no_space" }, Vec::new()));
                return Did::Done;
            }
            // insertItem：对得上配方才收，一次一个（创造模式也扣，和原版一样）
            if let Some(s) = *h.held
                && butcher_recipe(hook, s.id).is_some()
            {
                let b = self.entity(q);
                b.items[0] = Some(s.with(1).unwrap());
                b.data = [0; 4];
                *h.held = s.with(s.count - 1);
                self.bc_place_dummies(q, main, hook);
            }
            return Did::Done;
        }
        if h.held.is_some_and(|s| s.name() == "paper") {
            let b = self.entity(q);
            b.data[2] ^= 1;
            return Did::Done;
        }
        self.bc_butcher(q, hook, h)
    }

    /// MeatHookBlockEntity / ButcherBlockBlockEntity.butcher：手里是这一步的工具就砍一下，砍够了掉东西、上效果、进下一步。
    fn bc_butcher(&mut self, q: IVec3, hook: bool, h: &mut Hand) -> Did {
        let Some(have) = self.entity(q).items[0] else { return Did::Pass };
        let Some(r) = butcher_recipe(hook, have.id) else { return Did::Pass };
        let stage = (self.entity(q).data[0] as usize).min(r.steps.len() - 1);
        let step = &r.steps[stage];
        let Some(tool) = *h.held else { return Did::Pass };
        if !step.tool.contains(&tool.id) {
            return Did::Pass;
        }
        if tool.count < step.count {
            return Did::Done;
        }
        let progress = self.entity(q).data[1] + 1;
        let damageable = tool.durability() > 0;
        if progress >= step.uses {
            if !h.creative {
                // 肉钩用完一步：没耐久的扣 1；屠宰台：扣这一步要的个数
                *h.held = if damageable { tool.wear(1) } else { tool.with(tool.count.saturating_sub(if hook { 1 } else { step.count })) };
            }
            let at = q.as_dvec3() + DVec3::new(0.5, if hook { -1.5 } else { 1.5 }, 0.5);
            let mut rnd = || self.lv.float() as f64;
            for s in roll(&step.loot, Some(tool), &mut rnd) {
                self.lv.events.push(Event::Throw { pos: at, vel: DVec3::ZERO, stack: s });
            }
            for &(e, t, a, chance) in &step.effects {
                if self.float() >= chance {
                    h.effects.push((e, t, a));
                }
            }
            if stage + 1 >= r.steps.len() {
                // finishRecipe：东西没了，占位拆掉
                let b = self.entity(q);
                b.items[0] = None;
                b.data[0] = 0;
                b.data[1] = 0;
                self.bc_remove_dummies(q, hook);
            } else {
                let b = self.entity(q);
                b.data[0] = stage as u16 + 1;
                b.data[1] = 0;
            }
            self.lv.sound(q, "entity.slime.squish", 1.0, 1.0);
        } else {
            // 没砍完：有耐久的磨一点（创造模式不磨），没耐久的扣（肉钩扣 uses 个、屠宰台扣 count 个）
            if damageable {
                if !h.creative {
                    *h.held = tool.wear(1);
                }
            } else {
                let k = if hook { step.uses.min(255) as u8 } else { step.count };
                *h.held = tool.with(tool.count.saturating_sub(k));
            }
            self.entity(q).data[1] = progress;
            let n = 1 + self.int(4) as u32;
            // 肉钩：FALLING_LAVA，钩子下面 1.5 格；屠宰台：FALLING_DRIPSTONE_LAVA，台面下 0.5..1.5 格
            let (kind, y, dy) = if hook { ("falling_lava", -1.5, 0.0) } else { ("falling_dripstone_lava", -1.0, 0.5) };
            self.lv.events.push(Event::Puff { kind, pos: q.as_dvec3() + DVec3::new(0.5, y, 0.5), spread: DVec3::new(0.25, dy, 0.25), count: n });
            self.lv.sound(q, "entity.slime.squish_small", 1.0, 1.0);
        }
        Did::Done
    }

    /// GrinderBlock.useItemOn：潜行拿东西出来；手里有东西就放进去；空手摇一下。
    pub(crate) fn use_bc_grinder(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let b = self.entity(p);
        if b.items.len() < 3 {
            b.items.resize(3, None);
        }
        if h.shift {
            // extractItem：先料，再肠衣，最后刀头（料空着才拿刀头）
            let b = self.entity(p);
            if let Some(k) = [0, 2, 1].into_iter().find(|&k| b.items[k].is_some()) {
                h.give.extend(b.items[k].take());
                b.data = [0; 4];
                b.total[0] = 0;
            }
            return Did::Done;
        }
        if let Some(s) = *h.held {
            *h.held = self.bc_grinder_insert(p, s);
            return Did::Done;
        }
        self.bc_grind(p, id)
    }

    /// GrinderBlockEntity.insertItem：挨个格子试，第一个收得下的。
    fn bc_grinder_insert(&mut self, p: IVec3, s: Stack) -> Slot {
        let items = self.entity(p).items.clone();
        let tag = |n: &str| super::itag(s.id, n);
        for slot in 0..3 {
            if items[slot].is_some() {
                continue;
            }
            let ok = match slot {
                // 料：放进去时要对得上配方（拿现在装着的刀头比）
                0 => grind_recipe(Some(s), items[1]),
                1 => tag("butchercraft:grinder_attachment").then_some(0),
                _ => (tag("butchercraft:sausage_casing") && items[1].is_some_and(|t| t.name() == "extruder_tip")).then_some(0),
            };
            let Some(r) = ok else { continue };
            let limit = if slot == 0 { 8 } else { 1 };
            let k = s.count.min(limit);
            let b = self.entity(p);
            b.items[slot] = s.with(k);
            if slot == 0 {
                // setupRecipe
                let g = &GRINDER[r];
                b.data = [0, g.grinds, g.count as u16, items[1].is_some_and(|t| t.name() == "extruder_tip") as u16];
                b.total[0] = r as u16 + 1;
            }
            return s.with(s.count - k);
        }
        Some(s)
    }

    /// GrinderBlockEntity.grind：没摇够就摇一下；够了出东西，剩下的料再放回去。
    fn bc_grind(&mut self, p: IVec3, id: BlockId) -> Did {
        let b = self.entity(p);
        let [grinds, max, used, extruder] = b.data;
        let out = b.total[0];
        let (input, casing) = (b.items[0], b.items[2]);
        if out == 0 || extruder != 0 && casing.is_none() || input.map_or(0, |s| s.count as u16) < used {
            return Did::Pass;
        }
        if grinds < max {
            self.entity(p).data[0] = grinds + 1;
            if let Some(s) = input {
                let n = 1 + self.int(4) as u32;
                self.lv.events.push(Event::Bits { id: s.id, pos: p.as_dvec3() + DVec3::new(0.5, 0.25, 0.25), count: n });
            }
            self.lv.sound(p, "block.grindstone.use", 1.0, 1.0);
            return Did::Done;
        }
        let result = GRINDER[out as usize - 1].out;
        let n = if casing.is_some() && input.is_some() { casing.map_or(1, |c| c.count) } else { 1 };
        for _ in 0..n {
            self.bc_grinder_drop(p, id, result);
        }
        let left = input.and_then(|s| s.with(s.count.saturating_sub(used as u8)));
        let b = self.entity(p);
        b.items[0] = None;
        b.items[2] = None;
        b.total[0] = 0;
        if let Some(s) = left
            && let Some(rest) = self.bc_grinder_insert_input(p, s)
        {
            self.bc_grinder_drop(p, id, rest);
        }
        Did::Done
    }

    /// 剩下的料放回料格（对不上配方就掉出来）。
    fn bc_grinder_insert_input(&mut self, p: IVec3, s: Stack) -> Option<Stack> {
        let tip = self.entity(p).items[1];
        let Some(r) = grind_recipe(Some(s), tip) else { return Some(s) };
        let g = &GRINDER[r];
        let k = s.count.min(8);
        let b = self.entity(p);
        b.items[0] = s.with(k);
        b.data = [0, g.grinds, g.count as u16, tip.is_some_and(|t| t.name() == "extruder_tip") as u16];
        b.total[0] = r as u16 + 1;
        s.with(s.count - k)
    }

    /// GrinderBlockEntity.dropLoot：按朝向从出口掉出来。
    fn bc_grinder_drop(&mut self, p: IVec3, id: BlockId, stack: Stack) {
        let o = p.as_dvec3();
        let (pos, vel) = match facing_of(id) {
            N => (o + DVec3::new(1.0, 0.0, 0.0), DVec3::ZERO),
            S => (o + DVec3::new(0.5, 0.0, 1.25), DVec3::new(0.0, 0.0, 0.1)),
            E => (o + DVec3::new(0.0, 0.0, 1.0), DVec3::ZERO),
            _ => (o + DVec3::new(0.0, 0.0, -1.0), DVec3::ZERO),
        };
        self.lv.events.push(Event::Throw { pos, vel, stack });
    }
}
