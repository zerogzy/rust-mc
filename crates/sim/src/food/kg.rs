//! 森罗烧烤（Kaleidoscope Grilling）：串串、烤架、油、调料、热食。照原模组的类写，后端按咱们的方式。
//!
//! 串串、调料瓶、热的菜要带的数据（穿了什么、撒了什么调料、热到什么时候、用了几次）原模组放在 CUSTOM_DATA 里，
//! 这里存成 Level::packs 的一包（`Rec`），物品的 tag 指着它；内容一样的共用一包，所以一样的还能叠在一起。

use super::itag;
use crate::item::{Slot, Stack};
use crate::level::Level;
use std::sync::LazyLock;
use world::BlockId;
use world::blocks::reg;

/// 物品身上的烧烤数据。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rec {
    /// 穿上去的（SkewerIngredientStacks），最多 3 个。
    pub ings: Vec<BlockId>,
    /// 每一块的样子（SkewerModelVariants，4..9），和 ings 一一对应。
    pub var: Vec<u8>,
    /// 撒的调料（SeasoningIngredients，一样东西可以有好几份）。
    pub season: Vec<BlockId>,
    /// 热到第几刻（HotUntil，按 100 刻取整；0 = 不热）。
    pub hot: u64,
    /// 调料瓶用了几次（SeasoningUses，满 16 变空瓶）。
    pub uses: u8,
    /// 秘制串烤好了（Cooked）。
    pub cooked: bool,
    /// 调料瓶的样子（SeasoningVariant 0..7）。
    pub look: u8,
}

/// 包头用的物品（随便一个肯定有的东西）。
static HEAD: LazyLock<BlockId> = LazyLock::new(|| reg().item("stick").unwrap_or(world::AIR));

/// 物品的 tag → 烧烤数据（不是烧烤数据的包就当没有）。
pub fn rec(lv: &Level, tag: u32) -> Rec {
    rec_of(&lv.packs, tag)
}

pub fn rec_of(packs: &[Vec<Slot>], tag: u32) -> Rec {
    let Some(p) = (tag as usize).checked_sub(1).and_then(|i| packs.get(i)) else { return Rec::default() };
    let Some(Some(h)) = p.first() else { return Rec::default() };
    if h.id != *HEAD {
        return Rec::default();
    }
    let n = ((h.damage >> 9) & 3) as usize;
    let body: Vec<Stack> = p[1..].iter().flatten().copied().collect();
    Rec {
        ings: body.iter().take(n).map(|s| s.id).collect(),
        var: body.iter().take(n).map(|s| s.count).collect(),
        season: body.iter().skip(n).map(|s| s.id).collect(),
        hot: h.tag as u64 * 100,
        uses: (h.damage & 31) as u8,
        cooked: h.damage >> 5 & 1 != 0,
        look: (h.damage >> 6 & 7) as u8,
    }
}

/// 存成一包，返回 tag（什么都没有就是 0）。
pub fn put(lv: &mut Level, r: &Rec) -> u32 {
    if *r == Rec::default() {
        return 0;
    }
    let n = r.ings.len().min(3);
    let damage = r.uses.min(16) as u16 | (r.cooked as u16) << 5 | (r.look as u16 & 7) << 6 | (n as u16) << 9;
    let mut v = vec![Some(Stack { damage, tag: (r.hot / 100) as u32, ..Stack::new(*HEAD, 1) })];
    v.extend(r.ings.iter().take(n).enumerate().map(|(i, &id)| Some(Stack::new(id, r.var.get(i).copied().unwrap_or(4).max(1)))));
    v.extend(r.season.iter().map(|&id| Some(Stack::new(id, 1))));
    lv.pack(v)
}

/// 改一下物品身上的数据。
pub fn edit(lv: &mut Level, s: &mut Stack, f: impl FnOnce(&mut Rec)) {
    let mut r = rec(lv, s.tag);
    f(&mut r);
    s.tag = put(lv, &r);
}

// ---------------- 热食（FoodState） ----------------

/// 热着（HotUntil > 现在）。
pub fn is_hot(lv: &Level, s: &Stack) -> bool {
    s.tag != 0 && rec(lv, s.tag).hot > lv.time
}

/// FoodState.setHot：热到 `until`（按 100 刻往下取整）。
pub fn set_hot(lv: &mut Level, s: &mut Stack, until: u64) {
    edit(lv, s, |r| r.hot = until - until % 100);
}

/// FoodState.clearExpired：凉了就把热的标记去掉（好和凉的叠在一起）。返回变没变。
pub fn clear_expired(lv: &mut Level, s: &mut Stack) -> bool {
    if s.tag == 0 {
        return false;
    }
    let r = rec(lv, s.tag);
    if r.hot == 0 || r.hot > lv.time {
        return false;
    }
    edit(lv, s, |r| r.hot = 0);
    true
}

/// FoodState.canMergeHot：都热或都凉，除了热到几时、每块的样子以外一模一样（按住 Caps Lock 点着合并用）。
pub fn hot_same(packs: &[Vec<Slot>], now: u64, a: &Stack, b: &Stack) -> bool {
    if a.id != b.id || a.damage != b.damage || a.title != b.title {
        return false;
    }
    if a.tag == b.tag {
        return true;
    }
    let (ra, rb) = (rec_of(packs, a.tag), rec_of(packs, b.tag));
    // 不是烧烤数据的包（tag 不一样就是不一样的东西）
    if a.tag != 0 && ra == Rec::default() || b.tag != 0 && rb == Rec::default() || (ra.hot > now) != (rb.hot > now) {
        return false;
    }
    let plain = |r: Rec| Rec { hot: 0, var: Vec::new(), ..r };
    plain(ra) == plain(rb)
}

/// FoodState.mergeHot：`source` 往 `target` 上并，都热就按件数平均剩下的热度。返回并了几件。
pub fn merge_hot(lv: &mut Level, target: &mut Stack, source: &mut Slot) -> u8 {
    let Some(s) = *source else { return 0 };
    if !hot_same(&lv.packs, lv.time, target, &s) {
        return 0;
    }
    let moved = (crate::item::max_stack(target.id).saturating_sub(target.count)).min(s.count);
    if moved == 0 {
        return 0;
    }
    let (ra, rb) = (rec(lv, target.tag), rec(lv, s.tag));
    let now = lv.time;
    let both = ra.hot > now && rb.hot > now;
    let heat = (ra.hot.saturating_sub(now) * target.count as u64 + rb.hot.saturating_sub(now) * moved as u64) / (target.count as u64 + moved as u64);
    target.count += moved;
    *source = s.with(s.count - moved);
    if both {
        set_hot(lv, target, now + heat);
    }
    moved
}

// ---------------- 串串（SkewerRecipes / SkeweringHandler） ----------------

enum Sel {
    Item(BlockId),
    Tag(String),
}

impl Sel {
    fn hit(&self, id: BlockId) -> bool {
        match self {
            Sel::Item(i) => *i == id,
            Sel::Tag(t) => itag(id, t),
        }
    }
}

struct Skewer {
    raw: BlockId,
    cooked: BlockId,
    slots: Vec<Vec<Sel>>,
}

/// grilling/skewers.json 里有原料的那些（tools\食物导出 写成 kg_skewers.json：[生, 熟, [[物品 或 #标签]...]]）。
static SKEWERS: LazyLock<Vec<Skewer>> = LazyLock::new(|| {
    let j: Vec<(String, String, Vec<Vec<String>>)> = serde_json::from_str(include_str!("../../data/kg_skewers.json")).expect("kg_skewers.json 坏了");
    let r = reg();
    j.into_iter()
        .filter_map(|(raw, cooked, slots)| {
            let slots = slots
                .into_iter()
                .map(|s| s.into_iter().filter_map(|x| if let Some(t) = x.strip_prefix('#') { Some(Sel::Tag(t.to_string())) } else { r.item(&x).map(Sel::Item) }).collect())
                .collect();
            Some(Skewer { raw: r.item(&raw)?, cooked: r.item(&cooked)?, slots })
        })
        .collect()
});

fn prefix(k: &Skewer, ins: &[BlockId]) -> bool {
    ins.len() <= k.slots.len() && ins.iter().zip(&k.slots).all(|(&id, s)| s.iter().any(|x| x.hit(id)))
}

/// canAppend：照某个配方穿下一块正好对得上。
fn can_append(ins: &[BlockId], next: BlockId) -> bool {
    SKEWERS.iter().any(|k| ins.len() < k.slots.len() && prefix(k, ins) && k.slots[ins.len()].iter().any(|x| x.hit(next)))
}

/// isConfiguredIngredient：哪个配方里都用得上。
fn configured(id: BlockId) -> bool {
    SKEWERS.iter().any(|k| k.slots.iter().any(|s| s.iter().any(|x| x.hit(id))))
}

/// completedResult：穿够了，正好是某种串。
fn completed(ins: &[BlockId]) -> Option<BlockId> {
    SKEWERS.iter().find(|k| k.slots.len() == ins.len() && prefix(k, ins)).map(|k| k.raw)
}

/// expectedSize：照现在穿的这几块看，一共要穿几块。
pub fn expected(ins: &[BlockId]) -> usize {
    SKEWERS.iter().filter(|k| prefix(k, ins)).map(|k| k.slots.len()).max().unwrap_or(3)
}

/// isRawSkewer：能上烤架的生串。
pub fn is_raw(id: BlockId) -> bool {
    SKEWERS.iter().any(|k| k.raw == id)
}

/// 生串烤好变成什么（cookedResult）。
pub fn cooked_of(id: BlockId) -> Option<BlockId> {
    SKEWERS.iter().find(|k| k.raw == id).map(|k| k.cooked)
}

fn named(n: &str) -> BlockId {
    reg().item(n).unwrap_or(world::AIR)
}

/// SkeweringHandler.onRightClickItem：副手是木棍 / 没穿完的串 / 生的秘制串，主手拿着能穿的东西，右键穿一块上去。
/// `roll` = 这块的样子（4..9）。返回新的副手东西。
pub fn thread(lv: &mut Level, off: Stack, food: Stack, roll: u8) -> Option<Stack> {
    let name = off.name();
    let mut r = rec(lv, off.tag);
    let ok = match name {
        "stick" => true,
        "unfinished_skewer" => true,
        "secret_skewer" => !r.cooked,
        _ => false,
    };
    if !ok || r.ings.len() >= 3 || !(can_append(&r.ings, food.id) || configured(food.id)) {
        return None;
    }
    if name == "stick" {
        r = Rec::default();
    }
    r.ings.push(food.id);
    r.var.push(roll);
    let what = completed(&r.ings).unwrap_or_else(|| named(if r.ings.len() >= 3 { "secret_skewer" } else { "unfinished_skewer" }));
    let tag = put(lv, &Rec { ings: r.ings, var: r.var, ..Rec::default() });
    Some(Stack { tag, ..Stack::new(what, 1) })
}

/// canDisassemble：没穿完的、生串、生的秘制串。
pub fn can_split(lv: &Level, s: &Stack) -> bool {
    match s.name() {
        "unfinished_skewer" => true,
        "secret_skewer" => !rec(lv, s.tag).cooked,
        _ => is_raw(s.id),
    }
}

/// disassemble：拆下来的东西（穿上去的 + 一根木棍）；没记着穿了什么的拆不了。
pub fn split(lv: &Level, s: &Stack) -> Option<Vec<Stack>> {
    let r = rec(lv, s.tag);
    if r.ings.is_empty() {
        return None;
    }
    let mut v: Vec<Stack> = r.ings.iter().map(|&id| Stack::new(id, 1)).collect();
    v.push(Stack::new(named("stick"), 1));
    Some(v)
}

/// UnfinishedSkewerItem.use（finishAsSecret）：穿了 3 块但不是哪种串的，变成秘制串。
pub fn finish_secret(lv: &mut Level, s: &Stack) -> Option<Stack> {
    let r = rec(lv, s.tag);
    if r.ings.len() != 3 {
        return None;
    }
    let tag = put(lv, &Rec { ings: r.ings, var: r.var, ..Rec::default() });
    Some(Stack { tag, ..Stack::new(named("secret_skewer"), 1) })
}

/// 吃串的节奏（MultiBiteSkewerItem.AnimationProfile）：(一共几刻, 第几秒咬一口)。
pub fn profile(name: &str, alt: bool) -> Option<(u32, &'static [f32])> {
    const ONE: (u32, &[f32]) = (90, &[1.16667, 3.08333]);
    const TWO: (u32, &[f32]) = (90, &[0.95833, 4.0]);
    const THREE: (u32, &[f32]) = (100, &[0.95833, 2.33333, 3.54167]);
    const THREE_ALT: (u32, &[f32]) = (90, &[0.95833, 2.16667, 3.5]);
    const FOUR: (u32, &[f32]) = (90, &[0.95833, 2.33333, 3.45833, 4.08333]);
    let three = if alt { THREE_ALT } else { THREE };
    let base = name.trim_start_matches("raw_").trim_start_matches("grilled_");
    if !(name.ends_with("_skewer") || name == "dark_grilling") || name == "unfinished_skewer" {
        return None;
    }
    Some(match base {
        "fish_skewer" | "caterpillar_skewer" => ONE,
        "bun_slice_skewer" | "fried_egg_skewer" | "slime_skewer" | "sweet_potato_sheet_skewer" => TWO,
        "beef_skewer" | "chicken_skin_skewer" | "pork_belly_skewer" => FOUR,
        "ender_pearl_skewer" => THREE,
        _ => three,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_beef_skewer() {
        let mut lv = Level::new(11);
        let stick = Stack::new(named("stick"), 5);
        let beef = Stack::new(named("beef_chunks"), 1);
        let chili = Stack::new(named("red_chili"), 1);
        let a = thread(&mut lv, stick, beef, 4).expect("木棍穿牛肉块");
        assert_eq!(a.name(), "unfinished_skewer");
        let b = thread(&mut lv, a, chili, 5).unwrap();
        let c = thread(&mut lv, b, beef, 6).unwrap();
        assert_eq!(c.name(), "raw_beef_skewer");
        assert_eq!(rec(&lv, c.tag).ings.len(), 3);
        assert!(is_raw(c.id));
        assert_eq!(cooked_of(c.id).map(|i| crate::item::name(i)), Some("grilled_beef_skewer"));
        let parts = split(&lv, &c).unwrap();
        assert_eq!(parts.len(), 4);
        // 不在哪个配方里的东西穿不上
        assert!(thread(&mut lv, stick, Stack::new(named("dirt"), 1), 4).is_none());
        // 三块乱穿 = 秘制串
        let d = thread(&mut lv, stick, chili, 4).unwrap();
        let d = thread(&mut lv, d, chili, 4).unwrap();
        let d = thread(&mut lv, d, chili, 4).unwrap();
        assert_eq!(d.name(), "secret_skewer");
        // 热的
        let mut e = Stack::new(named("grilled_beef_skewer"), 1);
        lv.time = 1000;
        set_hot(&mut lv, &mut e, 2050);
        assert!(is_hot(&lv, &e));
        lv.time = 2000;
        assert!(!is_hot(&lv, &e));
        assert!(clear_expired(&mut lv, &mut e));
        assert_eq!(e.tag, 0);
    }
}

// ---------------- 油（OilPotCompat：森罗油壶多了一种“什么油”） ----------------
// 油壶物品的 tag：低 16 位 = 多少油，16..18 位 = 什么油（0 动物油 / 1 菜籽油 / 2 秘制辣椒油 / 3 特级辣椒油）。
// 油壶方块：data[0] = 多少油，data[1] = 什么油。

pub const OILS: [&str; 4] = ["default", "canola", "secret_chili", "premium_chili"];

pub fn oil_count(tag: u32) -> u16 {
    tag as u16
}

pub fn oil_type(tag: u32) -> u8 {
    (tag >> 16) as u8 & 3
}

pub fn oil_tag(count: u16, ty: u8) -> u32 {
    if count == 0 { 0 } else { count as u32 | (ty as u32) << 16 }
}

/// OilPotCompat.capacity：动物油 256，烧烤的油 64。
pub fn oil_cap(ty: u8) -> u16 {
    if ty == 0 { 256 } else { 64 }
}

/// OilPotCompat.heatDuration：刷什么油烤出来热多久（刻）。
pub fn heat_ticks(ty: u8) -> u64 {
    match ty {
        2 => 12000,
        3 => 24000,
        _ => 1200,
    }
}

/// OilFillingHandler.type：哪种油桶。
pub fn bucket_oil(name: &str) -> Option<u8> {
    match name {
        "canola_oil_bucket" => Some(1),
        "secret_chili_oil_bucket" => Some(2),
        "premium_chili_oil_bucket" => Some(3),
        _ => None,
    }
}

// ---------------- 烤架（GrillBlock / GrillBlockEntity） ----------------
// 方块实体：items 3 串；data[0] = 阶段（0 放串 1 刷了油在翻 2 翻好了 3 烤糊了）| 撒了调料 << 4 | 失败 << 5 | 翻了几次 << 8；
// data[1] = 这一阶段过了几刻，data[2] = 翻面冷却；total[0] = 刷的油能热多久，total[1..3] = 调料（Rec 的 tag，低 / 高 16 位）。

use crate::level::{Kind, kind};
use crate::place::*;
use crate::uses::{Arg, Did, Hand};
use glam::IVec3;
use world::blocks::opposite;

const FINISHED: u16 = 800;
const BURNT: u16 = 400;

struct Grill {
    phase: u16,
    seasoned: bool,
    failed: bool,
    flips: u16,
}

fn grill_of(d: u16) -> Grill {
    Grill { phase: d & 15, seasoned: d >> 4 & 1 != 0, failed: d >> 5 & 1 != 0, flips: d >> 8 }
}

fn grill_bits(g: &Grill) -> u16 {
    g.phase | (g.seasoned as u16) << 4 | (g.failed as u16) << 5 | g.flips << 8
}

impl Edits<'_> {
    pub(crate) fn kg_placement(&self, id: BlockId, c: &Ctx) -> Option<Option<BlockId>> {
        let p = c.pos;
        Some(match kind(id) {
            // GrillBlock.getStateForPlacement：朝着人，下面不是实心面就支起腿
            Kind::KgGrill => Some(withb(withb(face(id, opposite(c.facing())), "lit", false), "legged", !self.sturdy(p + vec(DOWN), UP, world::blocks::Support::Full))),
            // SeasoningBottleBlock.getStateForPlacement：只能点在顶面上、下面要实心
            Kind::KgPress | Kind::KgRack => Some(face(id, opposite(c.facing()))),
            Kind::KgBottle => (c.u.face == UP && self.sturdy(p + vec(DOWN), UP, world::blocks::Support::Full)).then(|| face(id, opposite(c.facing()))),
            _ => return self.kt_placement(id, c),
        })
    }

    pub(crate) fn kg_shape(&self, id: BlockId, p: IVec3, d: usize, _n: BlockId) -> Option<BlockId> {
        Some(match kind(id) {
            Kind::KgGrill if d == DOWN => withb(id, "legged", !self.sturdy(p + vec(DOWN), UP, world::blocks::Support::Full)),
            // SkewerRecipeBlock.updateShape：贴着的那面没了就掉
            Kind::KgRecipe if d == opposite(facing_of(id)) && !self.sturdy(p + vec(d), facing_of(id), world::blocks::Support::Full) => world::AIR,
            Kind::KgBottle if d == DOWN && !self.sturdy(p + vec(DOWN), UP, world::blocks::Support::Full) => world::AIR,
            _ => return self.kt_shape(id, p, d, _n),
        })
    }

    fn grill(&mut self, p: IVec3) -> Grill {
        grill_of(self.entity(p).data[0])
    }

    fn set_grill(&mut self, p: IVec3, g: &Grill) {
        self.entity(p).data[0] = grill_bits(g);
    }

    fn grill_season(&mut self, p: IVec3) -> u32 {
        let b = self.entity(p);
        b.total[1] as u32 | (b.total[2] as u32) << 16
    }

    fn grill_reset(&mut self, p: IVec3) {
        let b = self.entity(p);
        b.data = [0, 0, b.data[2], 0];
        b.total = [0; 4];
    }

    fn grill_count(&mut self, p: IVec3) -> usize {
        self.entity(p).items.iter().filter(|s| s.is_some()).count()
    }

    /// GrillBlockEntity.tick：点着、有串时计时；翻好 / 撒好调料后 800 刻没拿走就糊，糊了 400 刻变木炭。
    pub(crate) fn tick_kg_grill(&mut self, p: IVec3, id: BlockId) {
        let b = self.entity(p);
        b.data[2] = b.data[2].saturating_sub(1);
        if !on(id, "lit") || b.items.iter().all(|s| s.is_none()) {
            return;
        }
        b.data[1] += 1;
        let (mut g, t) = (grill_of(b.data[0]), b.data[1]);
        if g.phase <= 2 && t >= FINISHED {
            g.phase = 3;
            self.entity(p).data[1] = 0;
            self.set_grill(p, &g);
        } else if g.phase == 3 && t >= BURNT {
            let n = 1 + (self.float() * 2.0) as u8;
            if let Some(c) = Stack::named("charcoal", n) {
                self.pop(p, c);
            }
            self.entity(p).items.iter_mut().for_each(|s| *s = None);
            self.grill_reset(p);
        }
    }

    /// GrillBlockEntity.cookedOutput：一串烤出来是什么。
    fn grill_output(&mut self, p: IVec3, input: Stack) -> Stack {
        let g = self.grill(p);
        let heat = self.entity(p).total[0] as u64;
        let t = self.grill_season(p);
        let season = rec(self.lv, t).season;
        let until = self.lv.time + heat;
        let failed = |what: &str| Stack { tag: 0, ..Stack::new(named(what), 1) }.failed_from(input);
        let mut out = if g.phase == 3 {
            failed("dark_grilling")
        } else if g.failed {
            failed("mysterious_skewer")
        } else if input.name() == "secret_skewer" {
            let mut r = rec(self.lv, input.tag);
            r.cooked = true;
            Stack { tag: put(self.lv, &r), ..input.with(1).unwrap_or(input) }
        } else if let Some(c) = cooked_of(input.id) {
            let r = rec(self.lv, input.tag);
            Stack { tag: put(self.lv, &Rec { ings: r.ings, var: r.var, ..Rec::default() }), ..Stack::new(c, 1) }
        } else {
            failed("mysterious_skewer")
        };
        if g.phase != 3 && !g.failed {
            let lv = &mut *self.lv;
            edit(lv, &mut out, |r| {
                r.season = season;
                r.hot = until - until % 100;
            });
        }
        out
    }

    /// GrillBlock.useItemOn / useWithoutItem。
    pub(crate) fn use_kg_grill(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let held = *h.held;
        let name = held.map_or("", |s| s.name());
        let lit = on(id, "lit");
        // 打火石点火
        if name == "flint_and_steel" {
            if !lit {
                self.set(p, withb(id, "lit", true));
                let pitch = self.float() * 0.4 + 0.8;
                self.lv.sound(p, "item.flintandsteel.use", 1.0, pitch);
                h.wear();
            }
            return Did::Done;
        }
        // 灭火的工具（kaleidoscope_cookery:extinguish_stove）
        if lit && held.is_some_and(|s| itag(s.id, "kaleidoscope_cookery:extinguish_stove")) {
            self.set(p, withb(id, "lit", false));
            let pitch = 2.6 + (self.float() - self.float()) * 0.8;
            self.lv.sound(p, "block.fire.extinguish", 0.5, pitch);
            return Did::Done;
        }
        let n = self.grill_count(p);
        let mut g = self.grill(p);
        // 油壶刷油（brushOil）：每串一份油
        if let Some(s) = held.filter(|_| name == "oil_pot") {
            let have = oil_count(s.tag) as usize;
            if g.phase == 0 && n > 0 && have >= n {
                let ty = oil_type(s.tag);
                g.phase = 1;
                self.set_grill(p, &g);
                let b = self.entity(p);
                b.data[1] = 0;
                b.total[0] = heat_ticks(ty) as u16;
                if !h.creative {
                    *h.held = Some(Stack { tag: oil_tag((have - n) as u16, ty), ..s });
                }
                self.food_sound(p, "grilling.grill_flip", 0.75, 1.0);
                h.say = Some(("message.kaleidoscope_grilling.oiled", vec![Arg::Num(n as i32)]));
            } else {
                let short = g.phase == 0 && n > 0;
                h.say = Some((if short { "message.kaleidoscope_grilling.not_enough_oil" } else { "message.kaleidoscope_grilling.no_brushable_skewers" }, vec![]));
            }
            return Did::Done;
        }
        // 特制调料（season）：16 次一瓶，每串一次
        if let Some(s) = held.filter(|_| name == "special_seasoning") {
            let r = rec(self.lv, s.tag);
            let left = 16 - r.uses.min(16) as usize;
            if g.phase == 2 && !g.seasoned && n > 0 && left >= n {
                g.seasoned = true;
                self.set_grill(p, &g);
                let t = put(self.lv, &Rec { season: r.season.clone(), ..Rec::default() });
                let b = self.entity(p);
                (b.total[1], b.total[2]) = (t as u16, (t >> 16) as u16);
                if !h.creative {
                    if r.uses as usize + n >= 16 {
                        *h.held = Stack::named("empty_seasoning_bottle", 1);
                    } else {
                        let mut s = s;
                        edit(self.lv, &mut s, |r| r.uses += n as u8);
                        *h.held = Some(s);
                    }
                }
                self.food_sound(p, "grilling.season", 0.85, 1.0);
                h.say = Some(("message.kaleidoscope_grilling.grill_ready_to_take", vec![]));
            } else {
                let short = g.phase == 2 && !g.seasoned && n > 0;
                h.say = Some((if short { "message.kaleidoscope_grilling.not_enough_seasoning" } else { "message.kaleidoscope_grilling.no_seasonable_skewers" }, vec![]));
            }
            return Did::Done;
        }
        // 放生串（insertSkewer）：要点着、还在放串的阶段、有空位
        let raw = held.is_some_and(|s| is_raw(s.id) || s.name() == "secret_skewer" && { let r = rec(self.lv, s.tag); !r.cooked && r.ings.len() == 3 });
        if let Some(s) = held.filter(|_| raw) {
            if !lit {
                h.say = Some(("message.kaleidoscope_grilling.grill_need_heat", vec![]));
                return Did::Done;
            }
            if g.phase == 0 && n < 3 {
                let b = self.entity(p);
                if let Some(slot) = b.items.iter_mut().find(|x| x.is_none()) {
                    *slot = s.with(1);
                }
                if !h.creative {
                    h.spend();
                }
                self.food_sound(p, "grilling.action_success", 0.65, 1.0);
                return Did::Done;
            }
        }
        // useWithoutItem：翻面 / 提示 / 拿出来
        let cool = self.entity(p).data[2] == 0;
        if g.phase == 1 && cool {
            g.flips += 1;
            if g.flips >= 4 {
                g.phase = 2;
                g.failed = false;
            }
            self.set_grill(p, &g);
            let b = self.entity(p);
            (b.data[1], b.data[2]) = (0, 20);
            self.food_sound(p, "grilling.grill_flip", 0.75, 1.0);
            h.say = Some(("message.kaleidoscope_grilling.grill_wait_flip", vec![Arg::Num(g.flips as i32), Arg::Num(4)]));
            return Did::Done;
        }
        if g.phase == 0 && n > 0 {
            h.say = Some(("message.kaleidoscope_grilling.grill_need_oil", vec![]));
            return Did::Done;
        }
        if g.phase == 2 && !g.seasoned {
            h.say = Some(("message.kaleidoscope_grilling.grill_need_seasoning", vec![]));
            return Did::Done;
        }
        if g.phase == 2 && g.seasoned || g.phase == 3 {
            let mut got = 0;
            loop {
                let Some(i) = self.entity(p).items.iter().position(|s| s.is_some()) else { break };
                let input = self.entity(p).items[i].take().unwrap();
                let out = self.grill_output(p, input);
                h.give.push(out);
                got += 1;
                if self.grill_count(p) == 0 {
                    self.grill_reset(p);
                    break;
                }
                if !h.shift {
                    break;
                }
            }
            if got > 0 {
                self.food_sound(p, "grilling.pickup_item", 0.8, 1.0);
            }
            return Did::Done;
        }
        Did::Pass
    }

    /// GrillBlockEntity.dropForBreak：拆的时候还没刷油的原样掉，烤好的掉熟串，糊的掉黑串，半生不熟的掉神秘串。
    pub(crate) fn grill_drops(&mut self, p: IVec3) -> Vec<Stack> {
        let g = self.grill(p);
        let items: Vec<Stack> = self.entity(p).items.iter_mut().filter_map(|s| s.take()).collect();
        let mut out = Vec::new();
        for input in items {
            out.push(match g.phase {
                0 => input,
                2 if g.seasoned && !g.failed => self.grill_output(p, input),
                3 => self.grill_output(p, input),
                _ => Stack::new(named("mysterious_skewer"), 1).failed_from(input),
            });
        }
        self.grill_reset(p);
        out.extend(Stack::named("grill", 1));
        out
    }
}

trait Failed {
    fn failed_from(self, input: Stack) -> Stack;
}

impl Failed for Stack {
    /// FailedSkewerData.create：记着是哪种生串烤坏的（黑串 / 神秘串的样子跟着变）——这里不单记，样子按默认的。
    fn failed_from(self, _input: Stack) -> Stack {
        self
    }
}

// ---------------- 锅里撒调料、盛出来是热的（PotBlockEntityMixin / StockpotBlockEntityMixin） ----------------
// 炒锅 / 汤锅的方块实体：total[1..3] = 撒的调料（Rec 的 tag）。

impl Edits<'_> {
    /// SeasoningUse.apply：记下调料，瓶子用一次（满 16 次变空瓶），沙沙声。
    pub(crate) fn season_pot(&mut self, p: IVec3, h: &mut Hand) -> Did {
        let Some(s) = *h.held else { return Did::Pass };
        let r = rec(self.lv, s.tag);
        if r.season.is_empty() {
            return Did::Done;
        }
        let t = put(self.lv, &Rec { season: r.season.clone(), ..Rec::default() });
        let b = self.entity(p);
        (b.total[1], b.total[2]) = (t as u16, (t >> 16) as u16);
        self.food_sound(p, "grilling.season", 0.85, 1.0);
        if !h.creative {
            if r.uses + 1 >= 16 {
                *h.held = Stack::named("empty_seasoning_bottle", 1);
            } else {
                let mut s = s;
                edit(self.lv, &mut s, |r| r.uses += 1);
                *h.held = Some(s);
            }
        }
        Did::Done
    }

    /// HotFoodApi.makeHot + SeasoningData.set：盛出来的菜热 `secs` 秒，带上锅里撒的调料。
    pub(crate) fn serve_hot(&mut self, p: IVec3, mut out: Stack, secs: u64) -> Stack {
        let b = self.entity(p);
        let t = b.total[1] as u32 | (b.total[2] as u32) << 16;
        let season = rec(self.lv, t).season;
        let until = self.lv.time + secs * 20;
        edit(self.lv, &mut out, |r| {
            r.hot = until - until % 100;
            if !season.is_empty() {
                r.season = season;
            }
        });
        out
    }
}

/// OilFillingHandler.onRightClickItem：主手油桶、副手油壶，倒 8 份进油壶（同一种油、最多 64）。
pub fn fill_pot_item(pot: Stack, t: u8) -> Option<Stack> {
    let (n, cur) = (oil_count(pot.tag), oil_type(pot.tag));
    (n <= 56 && if cur == 0 { n == 0 } else { cur == t }).then(|| Stack { tag: oil_tag((n + 8).min(64), t), ..pot })
}

// ---------------- 吃（HotFoodHandler / FoodState.applySeasoning / SecretSkewerItem） ----------------

use crate::player::Player;
use crate::vitals::{Effect, Food, food};

/// grilling/skewers.json 的 seasoning_effects：调料里每样东西算哪一类。
fn season_kind(id: BlockId) -> Option<&'static str> {
    Some(match crate::item::name(id) {
        "redstone" => "speed",
        "gunpowder" => "strength",
        "houttuynia_powder" => "duration",
        "totem_powder" => "totem",
        "dragon_egg_powder" => "vitality",
        "sichuan_pepper" => "numbness",
        _ => return None,
    })
}

/// GrillingDataManager.seasoningCount：调料里某一类有几份。
pub fn season_count(season: &[BlockId], kind: &str) -> usize {
    season.iter().filter(|&&i| season_kind(i) == Some(kind)).count()
}

/// 吃之前记一下（HotFoodHandler.onStart：效果和饱和）。
pub struct Before {
    effects: Vec<(Effect, i32, u8)>,
    saturation: f32,
}

pub fn before_eat(p: &Player) -> Before {
    Before { effects: p.vitals.effects.clone(), saturation: p.vitals.saturation }
}

/// 吃完（HotFoodHandler.finishEarly）：热的菜新加的效果时间翻倍（无敌除外），饱和多给 25%；再按调料加效果（FoodState.applySeasoning）。
pub fn after_eat(p: &mut Player, b: &Before, r: &Rec, hot: bool) {
    if !hot {
        return;
    }
    let v = &mut p.vitals;
    for e in v.effects.iter_mut().filter(|e| e.0 != Effect::Invincible) {
        let old = b.effects.iter().find(|x| x.0 == e.0).map_or(0, |x| x.1);
        if e.1 > old {
            e.1 = old + (e.1 - old) * 2;
        }
    }
    let gained = (v.saturation - b.saturation).max(0.0);
    if gained > 0.0 {
        v.saturation = (v.saturation + gained * 0.25).min(v.food as f32);
    }
    let s = &r.season;
    let hout = season_count(s, "duration");
    let k = if hout >= 4 { 4 } else if hout > 0 { 2 } else { 1 };
    let duration = 3600 * k;
    let lv2 = |n: usize| (n >= 4) as u8;
    let (red, gun, pepper) = (season_count(s, "speed"), season_count(s, "strength"), season_count(s, "numbness"));
    if red > 0 {
        p.affect(Effect::Speed, duration, lv2(red));
    }
    if gun > 0 {
        p.affect(Effect::Strength, duration, lv2(gun));
    }
    if pepper >= 4 {
        p.affect(Effect::Numb, 900 * k, 0);
    }
    // AdvancedSeasoningHandler.apply：图腾粉 → 重金属（中毒期间不给），龙蛋粉 → 龙血
    let (totem, dragon) = (season_count(s, "totem"), season_count(s, "vitality"));
    if totem > 0 && !p.vitals.has(Effect::HeavyMetalPoisoning) {
        p.affect(Effect::HeavyMetal, duration, lv2(totem));
    }
    if dragon > 0 {
        p.affect(Effect::DragonBlood, duration, lv2(dragon));
    }
}

/// SecretSkewerItem.getFoodProperties：营养 = 料的营养和 × 0.6（有重样的再 × 0.8），饱和按料平均；生的减半。
/// 烤好的按烟熏炉配方换成熟的料（ensureCookedIngredientStacks）。返回 (这一串的营养, 料)。
pub fn secret_food(lv: &Level, s: &Stack) -> (Food, Vec<BlockId>) {
    let r = rec(lv, s.tag);
    let ings: Vec<BlockId> = r
        .ings
        .iter()
        .map(|&i| if r.cooked { crate::rules::rules().smelt_in("smoking", i).map(|c| c.0).filter(|&c| food(crate::item::name(c)).is_some()).unwrap_or(i) } else { i })
        .collect();
    let mut total = 0;
    let mut weighted = 0.0;
    for &i in &ings {
        if let Some(f) = food(crate::item::name(i)) {
            total += f.nutrition;
            weighted += f.nutrition as f32 * f.modifier * 2.0 * 0.5;
        }
    }
    if total <= 0 {
        return (Food::plain(1, 0.0), ings);
    }
    let dup = (1..r.ings.len()).any(|i| r.ings[..i].contains(&r.ings[i]));
    let mut n = ((total as f32 * 0.6 * if dup { 0.8 } else { 1.0 }).floor() as i32).max(1);
    let mut m = (weighted / total as f32).max(0.0);
    if !r.cooked {
        n = ((n as f32 * 0.5).floor() as i32).max(1);
        m *= 0.5;
    }
    (Food::plain(n, m), ings)
}

// ---------------- 调料瓶（SeasoningBottleBlock / SeasoningBottleBlockEntity / PendingSeasoningItem） ----------------
// 方块实体 items[0..4] = 叠着的瓶子（下面先放的），每个瓶子的 tag 是它的 Rec（season = 加进去的调料，uses、look 是特制调料的）。

/// SeasoningTooltip.REQUIRED：青椒粉、花椒、洋葱粉三样底料。
pub const BASE: [&str; 3] = ["green_chili_powder", "sichuan_pepper", "onion_powder"];

pub fn has_base(season: &[BlockId]) -> bool {
    BASE.iter().all(|b| season.iter().any(|&s| crate::item::name(s) == *b))
}

/// SeasoningAutomationApi.isValidIngredient：三样底料 + 有效果的调料。
pub fn valid_spice(id: BlockId) -> bool {
    BASE.contains(&crate::item::name(id)) || season_kind(id).is_some()
}

pub fn is_bottle(id: BlockId) -> bool {
    matches!(crate::item::name(id), "empty_seasoning_bottle" | "pending_seasoning" | "special_seasoning")
}

/// normalizeForPickup：空瓶里底料齐了就成了待摇匀的调料。
pub fn bottle_pickup(lv: &Level, s: Stack) -> Stack {
    if s.name() == "empty_seasoning_bottle" && has_base(&rec(lv, s.tag).season) {
        if let Some(p) = Stack::named("pending_seasoning", 1) {
            return Stack { tag: s.tag, ..p };
        }
    }
    s
}

/// PendingSeasoningItem.finishUsingItem：摇匀了，变成特制调料，随机一种瓶子。
pub fn finish_pending(lv: &mut Level, s: Stack, roll: u32) -> Option<Stack> {
    let r = rec(lv, s.tag);
    let out = Stack::named("special_seasoning", 1)?;
    let tag = put(lv, &Rec { season: r.season, look: (roll % 8) as u8, ..Rec::default() });
    Some(Stack { tag, ..out })
}

impl Edits<'_> {
    fn bottle_count(&mut self, p: IVec3) -> usize {
        self.entity(p).items.iter().filter(|s| s.is_some()).count()
    }

    /// sync：方块的 count 跟着瓶子数（至少 1）。
    fn bottle_sync(&mut self, p: IVec3) {
        let n = self.bottle_count(p).max(1);
        let id = self.get(p);
        self.set(p, with(id, "count", &n.to_string()));
    }

    pub(crate) fn use_kg_bottle(&mut self, p: IVec3, _id: BlockId, h: &mut Hand) -> Did {
        {
            let b = self.entity(p);
            b.items.resize(4, None);
        }
        let n = self.bottle_count(p);
        // 空手：拿走最上面一瓶（拿完了方块就没了）
        let Some(held) = *h.held else {
            if n == 0 {
                return Did::Pass;
            }
            let top = self.entity(p).items[n - 1].take();
            let Some(top) = top else { return Did::Pass };
            let s = bottle_pickup(self.lv, top);
            if n == 1 {
                self.set(p, world::AIR);
            } else {
                self.bottle_sync(p);
            }
            *h.held = Some(s);
            self.food_sound(p, "grilling.seasoning_bottle_place", 1.0, 1.0);
            self.warn_base(s, h);
            return Did::Done;
        };
        // 再叠一瓶（最多 4 瓶）
        if is_bottle(held.id) {
            if n < 4 {
                self.entity(p).items[n] = held.with(1);
                self.bottle_sync(p);
                h.spend();
                self.food_sound(p, "grilling.seasoning_bottle_stack", 1.0, 1.0);
            }
            return Did::Done;
        }
        // 往最上面那瓶里加调料（canAdd：还没摇匀、不到 8 样、是调料）
        let top = n.checked_sub(1).and_then(|i| self.entity(p).items[i]);
        let Some(top) = top else { return Did::Pass };
        let season = rec(self.lv, top.tag).season;
        if top.name() != "special_seasoning" && season.len() < 8 && valid_spice(held.id) {
            let mut t = top;
            edit(self.lv, &mut t, |r| r.season.push(held.id));
            // promotePendingIfReady
            let t = bottle_pickup(self.lv, t);
            self.entity(p).items[n - 1] = Some(t);
            h.spend();
            self.food_sound(p, "grilling.action_success", 0.65, 1.0);
        } else {
            h.say = Some((if season.len() >= 8 { "message.kaleidoscope_grilling.bottle_full" } else { "message.kaleidoscope_grilling.invalid_seasoning" }, vec![]));
        }
        Did::Done
    }

    /// warnMissingBase：加了料但底料不齐。
    fn warn_base(&mut self, s: Stack, h: &mut Hand) {
        let season = rec(self.lv, s.tag).season;
        if !season.is_empty() && !has_base(&season) {
            h.say = Some(("message.kaleidoscope_grilling.missing_base_seasoning", vec![]));
        }
    }
}

// ---------------- 榨油机、大缸（OilPressBlock / BigVatBlock） ----------------
// 榨油机方块实体：data = [油饼数, 进度 0..16, 完成倒计时, 等着放油的缸]，total = [砸下去还有几刻, 这一下几分, 冷却]。
// 大缸方块实体：data = [多少毫桶（≤8000）, 装的什么（VAT 的下标）]；掉出来的物品 tag = 毫桶 | 种类 << 16。

/// 大缸里能装的：空、水、菜籽油、秘制辣油、极品辣油、岩浆。
pub const VAT: [&str; 6] = ["", "water", "canola", "secret_chili", "premium_chili", "lava"];

/// 装满的桶、倒空的声音、装桶的声音（油没有声音：OilFluidType 没设）。
fn vat_bucket(t: usize) -> (&'static str, Option<&'static str>, Option<&'static str>) {
    match t {
        1 => ("water_bucket", Some("item.bucket.empty"), Some("item.bucket.fill")),
        2 => ("canola_oil_bucket", None, None),
        3 => ("secret_chili_oil_bucket", None, None),
        4 => ("premium_chili_oil_bucket", None, None),
        _ => ("lava_bucket", Some("item.bucket.empty_lava"), Some("item.bucket.fill_lava")),
    }
}

/// OilPressTools.progress：铁砧砸一下 4 分，press_stones（石头、圆石、深板岩、圆石深板岩、黑石）1 分。
fn press_power(s: &Stack) -> u16 {
    match s.name() {
        "anvil" | "chipped_anvil" | "damaged_anvil" => 4,
        "stone" | "cobblestone" | "deepslate" | "cobbled_deepslate" | "blackstone" => 1,
        _ => 0,
    }
}

/// visualStage：进度 → 压下去几格。
fn press_stage(progress: u16) -> u16 {
    match progress {
        0 => 0,
        1..=4 => 1,
        5..=8 => 2,
        9..=12 => 3,
        _ => 4,
    }
}

impl Edits<'_> {
    /// sync：方块的油饼数、压下去几格跟着方块实体。
    fn press_sync(&mut self, p: IVec3) {
        let d = self.entity(p).data;
        let id = self.get(p);
        let to = with(with(id, "cake_count", &d[0].min(4).to_string()), "press_stage", &press_stage(d[1]).to_string());
        if to != id {
            self.set(p, to);
        }
    }

    /// tryFinish：附近（±4、±2、±4）找大缸倒 4 桶菜籽油；倒成了吐 4 个油渣，不然等着。返回要说的话。
    fn press_finish(&mut self, p: IVec3) -> Option<&'static str> {
        let mut found: Option<(IVec3, bool)> = None; // (位置, 满了而不是装着别的)
        let mut ready = None;
        let mut near: Vec<IVec3> = self.lv.entities.keys().copied().filter(|q| (q - p).abs().cmple(IVec3::new(4, 2, 4)).all()).collect();
        near.sort_by_key(|q| (q.x, q.y, q.z));
        for q in near {
            if kind(self.get(q)) != Kind::KgVat {
                continue;
            }
            let d = self.entity(q).data;
            if d[0] > 0 && d[1] != 2 {
                found = found.or(Some((q, false)));
            } else if d[0] + 4000 <= 8000 {
                ready = Some(q);
                break;
            } else if found.is_none_or(|f| !f.1) {
                found = Some((q, true));
            }
        }
        if let Some(q) = ready {
            let b = self.entity(q);
            (b.data[0], b.data[1]) = (b.data[0] + 4000, 2);
            let f = vec(facing_of(self.get(p))).as_dvec3();
            let at = p.as_dvec3() + glam::DVec3::new(0.5 + f.x * 0.72, 0.58, 0.5 + f.z * 0.72);
            if let Some(s) = Stack::named("oil_residue", 4) {
                self.lv.events.push(crate::level::Event::Throw { pos: at, vel: glam::DVec3::new(f.x * 0.22, 0.18, f.z * 0.22), stack: s });
            }
            let b = self.entity(p);
            b.data = [0, 0, 0, 0];
            self.lv.sound(p, "block.piston.contract", 0.8, 0.9);
            self.press_sync(p);
            return None;
        }
        let b = self.entity(p);
        (b.data[1], b.data[3]) = (15, 1);
        self.press_sync(p);
        Some(match found {
            Some((_, true)) => "message.kaleidoscope_grilling.press_vat_full",
            Some((_, false)) => "message.kaleidoscope_grilling.press_wrong_vat",
            None => "message.kaleidoscope_grilling.press_no_vat",
        })
    }

    pub(crate) fn tick_kg_press(&mut self, p: IVec3, _id: BlockId) {
        let b = self.entity(p);
        b.total[2] = b.total[2].saturating_sub(1);
        if b.data[2] > 0 {
            b.data[2] -= 1;
            if b.data[2] == 0 && b.data[1] >= 16 {
                self.press_finish(p);
            }
        }
        // tickPendingImpacts：抡下去 6 刻后才砸到
        let b = self.entity(p);
        if b.total[0] > 0 {
            b.total[0] -= 1;
            if b.total[0] == 0 && b.data[0] == 4 && b.data[3] == 0 {
                b.data[1] = (b.data[1] + b.total[1]).min(16);
                if b.data[1] >= 16 && b.data[2] == 0 {
                    b.data[2] = 10;
                }
                let pitch = 0.82 + self.float() * 0.12;
                self.lv.sound(p, "block.anvil.land", 1.15, pitch);
                self.press_sync(p);
            }
        }
    }

    pub(crate) fn use_kg_press(&mut self, p: IVec3, _id: BlockId, h: &mut Hand) -> Did {
        let d = self.entity(p).data;
        let status = |d: [u16; 4]| ("message.kaleidoscope_grilling.press_status", vec![Arg::Num(d[0] as i32), Arg::Num(d[1] as i32), Arg::Num(16)]);
        // 等着放缸：再看一眼
        if d[3] != 0 {
            if let Some(k) = self.press_finish(p) {
                h.say = Some((k, vec![]));
            }
            return Did::Done;
        }
        let held = *h.held;
        if let Some(s) = held.filter(|s| s.name() == "oil_cake") {
            let _ = s;
            if d[0] < 4 {
                self.entity(p).data[0] += 1;
                self.press_sync(p);
                h.spend();
                self.lv.sound(p, "block.grass.place", 0.8, 1.0);
            } else {
                h.say = Some(("message.kaleidoscope_grilling.press_full", vec![]));
            }
            return Did::Done;
        }
        let power = held.map_or(0, |s| press_power(&s));
        if power > 0 {
            if d[0] < 4 {
                h.say = Some(("message.kaleidoscope_grilling.press_need_full_batch", vec![Arg::Num(d[0] as i32), Arg::Num(4)]));
            }
            let b = self.entity(p);
            if b.data[0] == 4 && b.data[1] < 16 && b.total[2] == 0 {
                (b.total[0], b.total[1], b.total[2]) = (6, power, 10);
                let mut d = b.data;
                d[1] = (d[1] + power).min(16);
                h.say = Some(status(d));
                return Did::Done;
            }
            return Did::Done;
        }
        h.say = Some(status(d));
        Did::Done
    }

    pub(crate) fn use_kg_vat(&mut self, p: IVec3, h: &mut Hand) -> Did {
        let [amount, t, ..] = self.entity(p).data;
        let (amount, t) = (amount as usize, t as usize);
        let held = *h.held;
        let name = held.map_or("", |s| s.name());
        // 油壶舀油（fillOilPot）：每 8 份一桶
        if let Some(s) = held.filter(|_| name == "oil_pot" && (2..=4).contains(&t) && amount > 0) {
            let (count, ty) = (oil_count(s.tag) as usize, oil_type(s.tag) as usize);
            let oil = t - 1;
            let needed = (amount / 1000).min(64usize.saturating_sub(count) / 8);
            if (if ty == 0 { count == 0 } else { ty == oil }) && needed > 0 {
                let b = self.entity(p);
                b.data[0] -= (needed * 1000) as u16;
                if b.data[0] == 0 {
                    b.data[1] = 0;
                }
                let n = (count + needed * 8).min(64);
                *h.held = Some(Stack { tag: oil_tag(n as u16, oil as u8), ..s });
                let pitch = 0.8 + 0.5 * n as f32 / 64.0;
                self.lv.sound(p, if t == 4 { "item.bucket.empty_lava" } else { "item.bucket.empty" }, 0.9, pitch);
            } else {
                h.say = Some(("message.kaleidoscope_grilling.big_vat_reject", vec![]));
            }
            return Did::Done;
        }
        // 倒进去一桶：油桶（fillFromOilBucket）、水桶、岩浆桶（FluidUtil.interactWithFluidHandler）
        let pour = match name {
            "canola_oil_bucket" => 2,
            "secret_chili_oil_bucket" => 3,
            "premium_chili_oil_bucket" => 4,
            "water_bucket" => 1,
            "lava_bucket" => 5,
            _ => 0,
        };
        if pour > 0 {
            if (amount == 0 || t == pour) && amount + 1000 <= 8000 {
                let b = self.entity(p);
                (b.data[0], b.data[1]) = ((amount + 1000) as u16, pour as u16);
                if pour >= 2 && pour <= 4 {
                    let pitch = 0.8 + 0.5 * (amount + 1000) as f32 / 8000.0;
                    self.lv.sound(p, if pour == 4 { "item.bucket.empty_lava" } else { "item.bucket.empty" }, 0.9, pitch);
                } else if let (_, Some(snd), _) = vat_bucket(pour) {
                    self.lv.sound(p, snd, 1.0, 1.0);
                }
                if !h.creative {
                    *h.held = Stack::named("bucket", 1);
                }
            } else if pour >= 2 && pour <= 4 {
                h.say = Some(("message.kaleidoscope_grilling.big_vat_reject", vec![]));
            } else {
                h.say = Some(("message.kaleidoscope_grilling.big_vat_status", vec![Arg::Tenths(amount as i32 / 100), Arg::Num(8)]));
            }
            return Did::Done;
        }
        // 空桶舀一桶出来
        if name == "bucket" && amount >= 1000 && t > 0 {
            let (full, _, snd) = vat_bucket(t);
            let b = self.entity(p);
            b.data[0] -= 1000;
            if b.data[0] == 0 {
                b.data[1] = 0;
            }
            if let Some(snd) = snd {
                self.lv.sound(p, snd, 1.0, 1.0);
            }
            h.trade(Stack::named(full, 1));
            return Did::Done;
        }
        h.say = Some(("message.kaleidoscope_grilling.big_vat_status", vec![Arg::Tenths(amount as i32 / 100), Arg::Num(8)]));
        Did::Done
    }
}

// ---------------- 串盘（SkewerPlateBlock / SkewerPlateItem / SkewerPlatePlacement） ----------------
// 方块实体 items[0..5] = 盘里的串（挤在前面）；物品的 tag = 这些串打成的一包。

/// SkewerPlateItem.isSkewer：能放进盘子的串（没穿完的不算）。
pub fn plate_skewer(id: BlockId) -> bool {
    is_raw(id) || SKEWERS.iter().any(|k| k.cooked == id) || matches!(crate::item::name(id), "secret_skewer" | "mysterious_skewer" | "dark_grilling" | "ordinary_skewer" | "grilled_golden_skewer")
}

/// SkewerPlateItem.read：盘子物品里的串。
pub fn plate_items(packs: &[Vec<Slot>], tag: u32) -> Vec<Stack> {
    (tag as usize).checked_sub(1).and_then(|i| packs.get(i)).map_or(Vec::new(), |p| p.iter().flatten().copied().filter(|s| plate_skewer(s.id)).take(5).collect())
}

impl Edits<'_> {
    /// SkewerPlatePlacement.place：点在实心方块（或森罗的桌子）顶上，上面一格放个盘子，装上这些串。
    pub fn place_plate(&mut self, clicked: IVec3, side: usize, yaw: f32, skewers: Vec<Stack>) -> bool {
        if side != UP || skewers.is_empty() {
            return false;
        }
        let support = self.get(clicked);
        if kind(support) != Kind::KcTable && !self.sturdy(clicked, UP, world::blocks::Support::Full) {
            return false;
        }
        let at = clicked + vec(UP);
        let here = self.get(at);
        if here != world::AIR && !reg().state(here).flag(world::blocks::flag::REPLACEABLE) {
            return false;
        }
        let Some(plate) = reg().default_of("skewer_plate") else { return false };
        self.set(at, face(plate, from_yaw(yaw)));
        let mut items: Vec<Slot> = skewers.into_iter().take(5).map(|s| s.with(1)).collect();
        items.resize(5, None);
        self.entity(at).items = items;
        self.lv.sound(at, "block.wood.place", 0.8, 1.0);
        true
    }

    pub(crate) fn use_kg_plate(&mut self, p: IVec3, h: &mut Hand) -> Did {
        self.entity(p).items.resize(5, None);
        let n = self.entity(p).items.iter().filter(|s| s.is_some()).count();
        let Some(held) = *h.held else {
            // 空手：拿走最后放的那串
            if n == 0 {
                return Did::Pass;
            }
            let s = self.entity(p).items[n - 1].take();
            *h.held = s;
            self.lv.sound(p, "entity.item_frame.remove_item", 0.8, 1.0);
            return Did::Done;
        };
        if plate_skewer(held.id) && n < 5 {
            self.entity(p).items[n] = held.with(1);
            h.spend();
            self.lv.sound(p, "entity.item_frame.add_item", 0.8, 1.0);
        }
        Did::Done
    }
}

// ---------------- 串谱（SkewerRecipeBookItem / SkewerRecipeBlock / SkewerRecipeCraftingRecipe） ----------------
// 串谱物品的 tag：0 = 空白；1<<31 | 编号 = 记的生串 / 诅咒串；1<<30 | 秘制串的 tag = 记的秘制串（不用另打包，合成格里就能做）。
// 挂墙上的方块实体 items[0] = 串谱。

/// readRecipeStack：串谱记的是哪串。
pub fn book_record(tag: u32) -> Option<Stack> {
    if tag >> 31 != 0 {
        Some(Stack::new((tag & 0x3FFF_FFFF) as BlockId, 1))
    } else if tag >> 30 != 0 {
        Stack::named("secret_skewer", 1).map(|s| Stack { tag: tag & 0x3FFF_FFFF, ..s })
    } else {
        None
    }
}

/// setRecipeStack：记下这串的串谱 tag。
pub fn book_tag(s: &Stack) -> u32 {
    if s.name() == "secret_skewer" { 1 << 30 | s.tag } else { 1 << 31 | s.id as u32 }
}

/// isRecordableSkewer：能记进串谱的。
pub fn recordable(lv: &Level, s: &Stack) -> bool {
    is_raw(s.id) || s.name() == "ordinary_skewer" || s.name() == "secret_skewer" && rec(lv, s.tag).ings.len() == 3
}

/// SkewerRecipeBookItem.craft：照串谱从背包里（主手那格和副手不算）每格找一样料，全找到才扣、给一串。
/// Ok(None) = 这串没配方；Err = 缺的第一样。
pub fn book_craft(lv: &mut Level, book_tag: u32, bag: &mut [Slot; 36], sel: usize, creative: bool) -> Result<Option<Stack>, BlockId> {
    let Some(recorded) = book_record(book_tag) else { return Ok(None) };
    let custom = if recorded.name() == "secret_skewer" { rec(lv, recorded.tag).ings } else { Vec::new() };
    let want: Vec<Vec<Sel>> = if !custom.is_empty() {
        custom.iter().map(|&i| vec![Sel::Item(i)]).collect()
    } else {
        match SKEWERS.iter().find(|k| k.raw == recorded.id) {
            Some(k) => k.slots.iter().map(|s| s.iter().map(|x| match x { Sel::Item(i) => Sel::Item(*i), Sel::Tag(t) => Sel::Tag(t.clone()) }).collect()).collect(),
            None => return Ok(None),
        }
    };
    let mut used = [0u8; 36];
    for slot in &want {
        let hit = (0..36).find(|&i| i != sel && bag[i].is_some_and(|s| s.count > used[i] && slot.iter().any(|x| x.hit(s.id))));
        match hit {
            Some(i) => used[i] += 1,
            None => {
                let show = slot.iter().find_map(|x| match x {
                    Sel::Item(i) => Some(*i),
                    Sel::Tag(t) => (0..reg().items.len() as BlockId).find(|&i| itag(i, t)),
                });
                return Err(show.unwrap_or(world::AIR));
            }
        }
    }
    if !creative {
        for i in 0..36 {
            if used[i] > 0
                && let Some(s) = bag[i]
            {
                bag[i] = s.with(s.count - used[i]);
            }
        }
    }
    let out = if !custom.is_empty() {
        let mut s = recorded.with(1).unwrap_or(recorded);
        edit(lv, &mut s, |r| r.cooked = false);
        s
    } else {
        Stack::new(recorded.id, 1)
    };
    Ok(Some(out))
}

impl Edits<'_> {
    /// SkewerRecipeBookItem.useOn：点在方块侧面，贴一张串谱上去。
    pub fn hang_book(&mut self, clicked: IVec3, side: usize, book: Stack) -> bool {
        if !horizontal(side) || book_record(book.tag).is_none() {
            return false;
        }
        let at = clicked + vec(side);
        let here = self.get(at);
        if here != world::AIR && !reg().state(here).flag(world::blocks::flag::REPLACEABLE) {
            return false;
        }
        let Some(b) = reg().default_of("skewer_recipe") else { return false };
        if !self.sturdy(at + vec(opposite(side)), side, world::blocks::Support::Full) {
            return false;
        }
        self.set(at, face(b, side));
        self.entity(at).items = vec![book.with(1)];
        self.lv.sound(at, "entity.item_frame.place", 0.8, 1.0);
        true
    }

    pub(crate) fn use_kg_recipe(&mut self, p: IVec3, h: &mut Hand) -> Did {
        let Some(book) = self.entity(p).items.first().copied().flatten() else { return Did::Pass };
        match *h.held {
            // 空手：把串谱取下来
            None => {
                self.set(p, world::AIR);
                h.give.push(book);
                self.lv.sound(p, "entity.item_frame.remove_item", 0.8, 1.0);
                Did::Done
            }
            // 拿木棍：照着穿一串
            Some(s) if s.name() == "stick" => {
                let Some(mut bag) = h.bag else { return Did::Pass };
                match book_craft(self.lv, book.tag, &mut bag, h.sel, h.creative) {
                    Ok(Some(out)) => {
                        h.bag = Some(bag);
                        h.spend();
                        h.give.push(out);
                        self.food_sound(p, "grilling.action_success", 0.7, 1.0);
                        Did::Done
                    }
                    Ok(None) => Did::Pass,
                    Err(miss) => {
                        h.say = Some(("message.kaleidoscope_grilling.skewer_book_missing", vec![Arg::Item(miss), Arg::Num(1)]));
                        Did::Done
                    }
                }
            }
            _ => Did::Pass,
        }
    }
}

// ---------------- 高级厨具架（AdvancedRackBlockEntity） ----------------
// 方块实体的 items：0..9 九个仓位（前 5 格调料、后 4 格厨具），9..18 每格记住的“过滤”（第一次放进去的东西，一件）。

/// 仓位数（COMPARTMENT_COUNT）。
pub const RACK: usize = 9;

/// 每个快捷栏格子上次从哪个厨具架的哪一格拿的（玩家 PersistentData 里的 KaleidoscopeGrillingRackMemory）。
pub type RackMem = [Option<(IVec3, u8)>; 9];

fn rack_bottle(id: BlockId) -> bool {
    matches!(crate::item::name(id), "empty_seasoning_bottle" | "pending_seasoning" | "special_seasoning")
}

/// AdvancedRackCompatApi.canPlace：前 5 格放调料（标签 advanced_rack_seasonings），后 4 格放厨具（advanced_rack_tools）。
pub fn rack_can(slot: usize, id: BlockId) -> bool {
    let t = if slot < 5 { "kaleidoscope_grilling:advanced_rack_seasonings" } else { "kaleidoscope_grilling:advanced_rack_tools" };
    slot < RACK && crate::rules::rules().tag(t).contains(&id)
}

/// canShareCategory：调料瓶算一类；油壶、会坏的工具、别的东西都要同一种（这几样东西都没有别的数据要比）。
pub fn rack_share(a: BlockId, b: BlockId) -> bool {
    rack_bottle(a) && rack_bottle(b) || a == b
}

/// canPlaceItem：这格放得进这件东西（过滤是空的，或者同一类）。
pub fn rack_may(items: &[Slot], slot: usize, id: BlockId) -> bool {
    rack_can(slot, id) && items.get(RACK + slot).copied().flatten().is_none_or(|f| rack_share(f.id, id))
}

/// setItem：放进去的东西没过滤就记成过滤；items 不够 18 格补上。
pub fn rack_note(items: &mut Vec<Slot>) {
    items.resize(RACK * 2, None);
    for i in 0..RACK {
        if items[RACK + i].is_none() {
            items[RACK + i] = items[i].and_then(|s| Stack { count: 1, ..s }.with(1));
        }
    }
}

/// 往 `slot` 里放最多 `n` 件 `s`（放进去的件数）。原模组 grow 不看是不是同一种，这里只往同一种上加。
fn rack_put(items: &mut [Slot], slot: usize, s: Stack) -> u8 {
    match items[slot] {
        None => {
            let n = s.count.min(crate::item::max_stack(s.id));
            items[slot] = s.with(n);
            n
        }
        Some(x) if x.same(&s) => {
            let n = s.count.min(crate::item::max_stack(x.id).saturating_sub(x.count));
            items[slot] = x.with(x.count + n);
            n
        }
        _ => 0,
    }
}

/// depositMatching：快捷栏上记着是从这个架子拿的先放回原格，然后背包里（快捷栏上没记着的）跟过滤同类的都收进去。
pub fn rack_deposit(items: &mut Vec<Slot>, at: IVec3, bag: &mut [Slot; 36], mem: &mut RackMem) -> bool {
    rack_note(items);
    let mut changed = false;
    for h in 0..9 {
        let Some(s) = bag[h] else { continue };
        let Some((_, k)) = mem[h].filter(|m| m.0 == at) else { continue };
        let k = k as usize;
        if !rack_may(items, k, s.id) {
            continue;
        }
        let n = rack_put(items, k, s);
        if n > 0 {
            bag[h] = s.with(s.count - n);
            mem[h] = None;
            changed = true;
        }
    }
    for i in 0..36 {
        let Some(s) = bag[i] else { continue };
        if i < 9 && mem[i].is_some() {
            continue;
        }
        let room = |items: &[Slot], k: usize| items[k].map_or(crate::item::max_stack(s.id), |x| if x.same(&s) { crate::item::max_stack(x.id).saturating_sub(x.count) } else { 0 });
        let Some(k) = (0..RACK).find(|&k| items[RACK + k].is_some() && rack_may(items, k, s.id) && room(items, k) > 0) else { continue };
        let n = rack_put(items, k, s);
        if n > 0 {
            bag[i] = s.with(s.count - n);
            changed = true;
        }
    }
    rack_note(items);
    changed
}

/// AdvancedRackBlockEntity.canFitInInventory：除了 `skip` 那格，背包里放得下 `s`。
fn bag_fits(bag: &[Slot; 36], skip: usize, s: &Stack) -> bool {
    let mut left = s.count as i32;
    for (i, x) in bag.iter().enumerate() {
        if i == skip || left <= 0 {
            continue;
        }
        left -= match x {
            None => crate::item::max_stack(s.id) as i32,
            Some(x) if x.same(s) => crate::item::max_stack(x.id) as i32 - x.count as i32,
            _ => 0,
        };
    }
    left <= 0
}

/// storeInInventory：先叠到一样的上，再放空格。
fn bag_store(bag: &mut [Slot; 36], skip: usize, mut s: Stack) {
    for i in 0..36 {
        if let Some(x) = bag[i].filter(|x| i != skip && x.same(&s)) {
            let n = s.count.min(crate::item::max_stack(x.id).saturating_sub(x.count));
            bag[i] = x.with(x.count + n);
            match s.with(s.count - n) {
                Some(r) => s = r,
                None => return,
            }
        }
    }
    for i in 0..36 {
        if i != skip && bag[i].is_none() {
            let n = s.count.min(crate::item::max_stack(s.id));
            bag[i] = s.with(n);
            match s.with(s.count - n) {
                Some(r) => s = r,
                None => return,
            }
        }
    }
}

impl Edits<'_> {
    /// 架子里的东西变了：没过滤的记上，按前 5 格有几格放了东西换架子上摆的调料（updateDisplayState）。
    pub(crate) fn rack_sync(&mut self, p: IVec3) {
        let be = self.entity(p);
        rack_note(&mut be.items);
        let n = be.items[..5].iter().filter(|s| s.is_some()).count().min(4);
        let id = self.get(p);
        let s = with(id, "spice_level", &n.to_string());
        if s != id {
            self.set(p, s);
        }
    }

    /// 空着的格子点一下：忘掉这格的过滤（clearFilter）。
    pub fn rack_forget(&mut self, p: IVec3, k: usize) {
        let be = self.entity(p);
        rack_note(&mut be.items);
        if k < RACK && be.items[k].is_none() {
            be.items[RACK + k] = None;
        }
    }

    /// 回收按钮（depositMatching）。
    pub fn rack_deposit(&mut self, p: IVec3, bag: &mut [Slot; 36], mem: &mut RackMem) -> bool {
        let mut items = std::mem::take(&mut self.entity(p).items);
        let ok = rack_deposit(&mut items, p, bag, mem);
        self.entity(p).items = items;
        if ok {
            self.rack_sync(p);
            self.lv.sound(p, "entity.item_frame.add_item", 1.0, 1.0);
        }
        ok
    }

    /// 架子在不在、离人 8 格以内（findBoundRack / validRack）。
    fn rack_near(&self, p: IVec3, eye: glam::DVec3) -> bool {
        kind(self.get(p)) == Kind::KgRack && (p.as_dvec3() + 0.5).distance_squared(eye) <= 64.0
    }

    /// canReceiveReturned：这格收得下手上这叠。
    fn rack_takes(&mut self, p: IVec3, k: usize, s: &Stack) -> bool {
        let be = self.entity(p);
        rack_note(&mut be.items);
        k < RACK && rack_may(&be.items, k, s.id) && be.items[k].is_none_or(|x| x.same(s) && x.count as u16 + s.count as u16 <= crate::item::max_stack(x.id) as u16)
    }

    /// swapWithHotbar：把第 `k` 格拿到手上（快捷栏选中那格）；手上原来的先还回上次拿它的架子 / 这个架子里同类的空位，
    /// 都不行就塞进背包。`at` = 玩家的位置（脚下）。
    pub fn rack_swap(&mut self, p: IVec3, k: usize, bag: &mut [Slot; 36], sel: usize, mem: &mut RackMem, at: glam::DVec3) -> bool {
        if k >= RACK || sel >= 9 {
            return false;
        }
        rack_note(&mut self.entity(p).items);
        let Some(want) = self.entity(p).items[k] else { return false };
        let held = bag[sel];
        if let Some(h) = held.filter(|h| h.same(&want)) {
            let n = want.count.min(crate::item::max_stack(h.id).saturating_sub(h.count));
            if n > 0 {
                bag[sel] = h.with(h.count + n);
                self.entity(p).items[k] = want.with(want.count - n);
                self.lv.sound(p, "entity.item_frame.remove_item", 1.0, 1.0);
            }
            mem[sel] = Some((p, k as u8));
            self.rack_sync(p);
            return true;
        }
        let mut back = None;
        if let (Some(h), Some((q, j))) = (held, mem[sel]) {
            if self.rack_near(q, at) && (q != p || j as usize != k) && self.rack_takes(q, j as usize, &h) {
                back = Some((q, j as usize));
            }
        }
        // findReturnSlot：这个架子里别的、有过滤、收得下的格子
        if let (Some(h), None) = (held, back) {
            back = (0..RACK).find(|&j| j != k && self.entity(p).items[RACK + j].is_some() && self.rack_takes(p, j, &h)).map(|j| (p, j));
        }
        if let Some(h) = held
            && back.is_none()
            && !bag_fits(bag, sel, &h)
        {
            return false;
        }
        self.entity(p).items[k] = None;
        if let Some(h) = held {
            match back {
                Some((q, j)) => {
                    let be = self.entity(q);
                    be.items[j] = match be.items[j] {
                        Some(x) => x.with(x.count + h.count),
                        None => Some(h),
                    };
                    self.rack_sync(q);
                }
                None => {
                    bag[sel] = None;
                    bag_store(bag, sel, h);
                }
            }
        }
        bag[sel] = Some(want);
        mem[sel] = Some((p, k as u8));
        self.rack_sync(p);
        self.lv.sound(p, "entity.item_frame.remove_item", 1.0, 1.0);
        true
    }

    /// RackCommand.nearby：8 格以内最近的厨具架。
    pub fn rack_nearest(&self, at: glam::DVec3) -> Option<IVec3> {
        let o = at.floor().as_ivec3();
        let mut best: Option<(f64, IVec3)> = None;
        for (&p, _) in self.lv.entities.iter() {
            if (p - o).abs().max_element() > 8 || kind(self.get(p)) != Kind::KgRack {
                continue;
            }
            let d = (p.as_dvec3() + 0.5).distance_squared(at);
            if d <= 64.0 && best.is_none_or(|b| d < b.0) {
                best = Some((d, p));
            }
        }
        best.map(|b| b.1)
    }
}

#[cfg(test)]
mod rack_tests {
    use super::*;

    fn st(n: &str, k: u8) -> Slot {
        Stack::named(n, k)
    }

    #[test]
    fn rack_filters_and_deposit() {
        let at = IVec3::new(1, 2, 3);
        let mut items = vec![st("oil_pot", 1), None, None, None, None, st("flint_and_steel", 1), None, None, None];
        rack_note(&mut items);
        assert_eq!(items.len(), 2 * RACK);
        assert_eq!(items[RACK].map(|s| s.name()), Some("oil_pot"));
        // 前 5 格只收调料，后 4 格只收厨具；有过滤的格子只收同类
        assert!(rack_may(&items, 1, named("pending_seasoning")));
        assert!(!rack_may(&items, 1, named("flint_and_steel")));
        assert!(!rack_may(&items, 0, named("empty_seasoning_bottle")));
        items[1] = st("empty_seasoning_bottle", 1);
        rack_note(&mut items);
        assert!(rack_may(&items, 1, named("special_seasoning")));
        // 拿走以后过滤还在：回收时背包里同类的放回去，快捷栏记着的放回原格
        items[1] = None;
        items[5] = None;
        let mut bag: [Slot; 36] = [None; 36];
        bag[0] = st("flint_and_steel", 1);
        bag[20] = st("pending_seasoning", 1);
        bag[21] = st("stone", 10);
        let mut mem: RackMem = [None; 9];
        mem[0] = Some((at, 5));
        assert!(rack_deposit(&mut items, at, &mut bag, &mut mem));
        assert_eq!(items[5].map(|s| s.name()), Some("flint_and_steel"));
        assert_eq!(items[1].map(|s| s.name()), Some("pending_seasoning"));
        assert!(bag[0].is_none() && bag[20].is_none() && bag[21].is_some() && mem[0].is_none());
        assert!(!rack_deposit(&mut items, at, &mut bag, &mut mem));
    }
}

// ---------------- 花椒树（PepperTreeFeature） ----------------

impl Edits<'_> {
    /// PepperTreeFeature.place：树干 3~4 格，顶上一圈叶子加十字冠，下面零散几片；o = 树干底。
    /// 树苗长成和世界生成都用这个。
    pub fn pepper_tree(&mut self, o: IVec3) -> bool {
        let height = 2 + self.int(2);
        for y in 0..height + 3 {
            let q = self.get(o + IVec3::Y * y);
            if q != world::AIR && !reg().state(q).flag(world::blocks::flag::REPLACEABLE) {
                return false;
            }
        }
        // 1.21.1 的 #dirt 在 26.3 叫 substrate_overworld
        if !tag(self.get(o - IVec3::Y), "substrate_overworld") {
            return false;
        }
        let log = base("pepper_log");
        for y in 0..=height {
            self.set(o + IVec3::Y * y, log);
        }
        let (lo, hi) = (o.y, o.y + height);
        // 离树干最近的曼哈顿距离，最多 7
        let dist = |q: IVec3| (lo..=hi).map(|y| (q.x - o.x).abs() + (q.y - y).abs() + (q.z - o.z).abs()).min().unwrap_or(7).min(7);
        let leaf = |e: &mut Self, q: IVec3| {
            if e.get(q) == world::AIR && e.fluid_at(q) == 0 {
                let mut s = with(base("pepper_leaves"), "distance", &dist(q).max(1).to_string());
                if e.int(4) == 0 {
                    s = withb(s, "has_pepper", true);
                }
                e.set(q, s);
            }
        };
        for dx in -1..=1 {
            for dz in -1..=1 {
                leaf(self, IVec3::new(o.x + dx, o.y + height, o.z + dz));
            }
        }
        for (dx, dz) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
            leaf(self, IVec3::new(o.x + dx, hi + 1, o.z + dz));
        }
        for dx in -1..=1 {
            for dz in -1..=1 {
                if (dx != 0 || dz != 0) && self.float() >= 0.4 {
                    leaf(self, IVec3::new(o.x + dx, o.y + height - 1, o.z + dz));
                }
            }
        }
        let bottom = o.y + height - 2;
        if bottom > o.y {
            for d in [-1, 1] {
                if self.float() >= 0.5 {
                    leaf(self, IVec3::new(o.x + d, bottom, o.z));
                    leaf(self, IVec3::new(o.x, bottom, o.z + d));
                }
            }
        }
        true
    }
}
