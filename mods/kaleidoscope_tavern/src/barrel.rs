//! 酒桶（BarrelBlock / BarrelBlockEntity）：3×3×3 一个，只有底层正中那格存东西：液体、四格料、出的酒、酿到哪了。

use modapi::building::sim::place::Edits;
use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockId, Cmd, IVec3, InteractionResult, PlaceCtx, Stack, command::Text, reg};
use modapi::building::world::blocks::flag;
use serde::{Deserialize, Serialize};

use crate::blocks::{K, kind};
use crate::bottles::{filled, is_bottle, level_key};
use crate::hand::*;
use crate::table::{BUCKETS, Brew, NS, bucket_fluid, bucket_sound, matches, recipes, st};

/// 3 层：底、中、顶（AttachFace FLOOR / WALL / CEILING）。
const LAYERS: [&str; 3] = ["floor", "wall", "ceiling"];

/// 配方对不上，出醋。
const VINEGAR: u16 = 0xFFFF;
pub const CAP: u16 = 4000;
/// 每 97 刻看一次。
const CHECK: u64 = 97;
/// 前四格是料，这一格是出的酒。
pub const OUT: usize = 4;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Barrel {
    pub fluid: u16,
    /// 液体种类，见 `table::FLUIDS`。
    pub kind: u16,
    pub open: bool,
    /// 0 = 没在酿，1～6 是酿到几级。
    pub level: u8,
    /// 配方序号 + 1；[`VINEGAR`] = 没对上。
    pub recipe: u16,
    /// 还要多久升一级，-1 = 不算。
    pub time: i32,
}

impl Default for Barrel {
    fn default() -> Self {
        Self { fluid: 0, kind: 0, open: true, level: 0, recipe: 0, time: -1 }
    }
}

saved!(Barrel);

impl Barrel {
    pub fn brewing(&self) -> bool {
        self.level >= 1
    }

    fn maxed(&self) -> bool {
        self.level >= 6
    }

    fn brew(&self) -> Option<&'static Brew> {
        (self.recipe != 0 && self.recipe != VINEGAR).then(|| recipes().barrel.get(self.recipe as usize - 1)).flatten()
    }

    /// getBrewTimeForLevel：配方的单位时间（醋 2400）× 等级；满级不算。
    fn time_for_level(&self) -> i32 {
        match self.brew() {
            None => 2400 * self.level as i32,
            Some(_) if self.maxed() => -1,
            Some(r) => r.time * self.level as i32,
        }
    }

    /// getCurrentCarrier：配方要的容器；醋是空酒瓶。
    fn carrier(&self) -> Option<BlockId> {
        self.brew().map(|r| r.carrier).or_else(|| st("empty_bottle", 1).map(|s| s.id))
    }

    fn result(&self) -> Option<BlockId> {
        self.brew().map(|r| r.out).or_else(|| st("vinegar", 1).map(|s| s.id))
    }
}

/// getOriginPos：底层正中那格。
pub fn origin(p: IVec3, id: BlockId) -> IVec3 {
    let y = LAYERS.iter().position(|l| reg().is(id, "layer", l)).unwrap_or(0) as i32;
    let i = num(id, "index") as i32;
    p - IVec3::new(i % 3 - 1, y, i / 3 - 1)
}

/// 存东西、掉东西的那一格。
pub fn is_main(id: BlockId) -> bool {
    reg().is(id, "layer", "floor") && num(id, "index") == 4
}

/// StringUtil.formatTickDuration：m:ss（一小时以上 h:mm:ss）。
fn tick_duration(t: i32) -> String {
    let s = t.max(0) / 20;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

/// BarrelBlockEntity.tick：盖着、没满级时每 97 刻看一次（每个桶错开）：酿着就倒计时、到点升一级；
/// 没酿、液体满了就对配方（对不上出 16 瓶醋），清掉原料和液体，从 1 级开始。
pub fn tick(c: &mut BlockCtx, o: IVec3, id: BlockId) {
    if !is_main(id) {
        return;
    }
    let now = c.game_time();
    let e = c.edits();
    let v = data::<Barrel>(e, o);
    if v.open || v.maxed() {
        return;
    }
    let off = (o.x.wrapping_mul(73_856_093) ^ o.y.wrapping_mul(19_349_663) ^ o.z.wrapping_mul(83_492_791)).rem_euclid(CHECK as i32) as u64;
    if (now + off) % CHECK != 0 {
        return;
    }
    if v.brewing() {
        if v.time > 0 {
            v.time -= CHECK as i32;
        } else {
            v.level = (v.level + 1).min(6);
            v.time = v.time_for_level();
        }
        return;
    }
    if v.fluid < CAP {
        return;
    }
    let fluid = v.kind;
    let have: Vec<Stack> = e.entity(o).items.iter().take(OUT).flatten().cloned().collect();
    let ids: Vec<BlockId> = have.iter().map(|s| s.id).collect();
    let hit = recipes().barrel.iter().position(|r| r.fluid == fluid && matches(&r.ins, &ids));
    // BarrelRecipe.assemble：原料最少的那格有几个就出几瓶（最多 16）
    let n = have.iter().map(|s| s.count).min().unwrap_or(16).min(16);
    let out = match hit {
        Some(i) => Stack::new(recipes().barrel[i].out, n).with(n),
        None => st("vinegar", 16),
    };
    let v = data::<Barrel>(e, o);
    *v = Barrel { open: false, level: 1, recipe: hit.map_or(VINEGAR, |i| i as u16 + 1), ..Barrel::default() };
    v.time = v.time_for_level();
    let items = &mut e.entity(o).items;
    items.iter_mut().take(OUT).for_each(|s| *s = None);
    items[OUT] = out;
}

/// BarrelBlock.useItemOn（只认主手）。
pub fn used(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    use InteractionResult::{Pass, Success};
    if offhand(c) {
        return Pass;
    }
    let o = origin(p, id);
    if kind(c.get(o)) != K::Barrel || !is_main(c.get(o)) {
        return Pass;
    }
    if !reg().is(id, "layer", "ceiling") {
        info(c, o);
        return Success;
    }
    let up = o + IVec3::new(0, 2, 0);
    let v = data::<Barrel>(c.edits(), o);
    if !v.open {
        // openLid：酿着不能开
        if v.brewing() {
            say(c, "message.kaleidoscope_tavern.barrel.brewing_unable_to_open");
            return Pass;
        }
        v.open = true;
        c.edits().lv.sound(up, "block.barrel.open", 1.0, 1.0);
        return Success;
    }
    let brewing = v.brewing();
    let lid = num(id, "index") == 4;
    let Some(s) = held(c) else {
        if !lid {
            // closeLid
            data::<Barrel>(c.edits(), o).open = false;
            c.edits().lv.sound(up, "block.barrel.open", 1.0, 1.0);
            return Success;
        }
        // removeIngredient：拿出最后一格
        if brewing {
            return Pass;
        }
        let items = &mut c.edits().entity(o).items;
        let Some(s) = (0..OUT).rev().find_map(|i| items[i].take()) else { return Pass };
        c.give(s);
        c.edits().lv.sound(up, "entity.item_frame.remove_item", 1.0, 1.0);
        return Success;
    };
    if !lid {
        return Pass;
    }
    let full = bucket_fluid(s.name());
    let done = if full > 0 {
        add_fluid(c, o, full)
    } else if s.name() == "bucket" {
        take_fluid(c, o)
    } else {
        add(c, o, s)
    };
    if done { Success } else { Pass }
}

fn has_items(c: &mut BlockCtx, o: IVec3) -> bool {
    c.edits().entity(o).items.iter().take(OUT).any(|s| s.is_some())
}

/// addFluid：原料空着才能倒；一桶 1000，满 4000。
fn add_fluid(c: &mut BlockCtx, o: IVec3, t: u16) -> bool {
    if data::<Barrel>(c.edits(), o).brewing() {
        return false;
    }
    if has_items(c, o) {
        say(c, "message.kaleidoscope_tavern.barrel.add_fluid_ingredient_not_empty");
        return false;
    }
    let v = data::<Barrel>(c.edits(), o);
    if v.fluid > 0 && v.kind != t || v.fluid + 1000 > CAP {
        return false;
    }
    (v.fluid, v.kind) = (v.fluid + 1000, t);
    spend(c);
    if let Some(b) = Stack::named("bucket", 1) {
        c.give(b);
    }
    c.edits().lv.sound(o + IVec3::new(0, 2, 0), bucket_sound(t, false), 1.0, 1.0);
    true
}

/// removeFluid：空桶舀一桶。
fn take_fluid(c: &mut BlockCtx, o: IVec3) -> bool {
    if data::<Barrel>(c.edits(), o).brewing() {
        return false;
    }
    if has_items(c, o) {
        say(c, "message.kaleidoscope_tavern.barrel.remove_fluid_ingredient_not_empty");
        return false;
    }
    let v = data::<Barrel>(c.edits(), o);
    if v.fluid < 1000 || v.kind == 0 {
        return false;
    }
    let t = v.kind;
    v.fluid -= 1000;
    if v.fluid == 0 {
        v.kind = 0;
    }
    spend(c);
    if let Some(b) = Stack::named(BUCKETS[t as usize - 1], 1) {
        c.give(b);
    }
    c.edits().lv.sound(o + IVec3::new(0, 2, 0), bucket_sound(t, true), 1.0, 1.0);
    true
}

/// addIngredient：液体满了才能放；先往同样的那格塞，没有再找空格，每格最多 16。
fn add(c: &mut BlockCtx, o: IVec3, s: Stack) -> bool {
    let v = data::<Barrel>(c.edits(), o);
    if !v.open || v.brewing() {
        return false;
    }
    if v.fluid < CAP {
        say(c, "message.kaleidoscope_tavern.barrel.add_ingredient_fluid_not_full");
        return false;
    }
    let cap = |t: &Stack| 16.min(t.max());
    let items = &mut c.edits().entity(o).items;
    let same = (0..OUT).find(|&i| items[i].clone().is_some_and(|t| t.same(&s) && t.count < cap(&t)));
    let Some(i) = same.or_else(|| (0..OUT).find(|&i| items[i].is_none())) else {
        say(c, "message.kaleidoscope_tavern.barrel.add_ingredient_no_space");
        return false;
    };
    let have = items[i].clone().map_or(0, |t| t.count);
    let put = (cap(&s) - have).min(s.count);
    items[i] = s.with(have + put);
    // 用掉放进去的那几个（创造模式也扣：原版 stack.shrink 不看模式）
    c.set_held(s.with(s.count - put));
    c.edits().lv.sound(o + IVec3::new(0, 2, 0), "entity.item_frame.add_item", 1.0, 1.0);
    true
}

/// tipBrewInfo：点下面两层看酿到哪了。
fn info(c: &mut BlockCtx, o: IVec3) {
    let v = data::<Barrel>(c.edits(), o).clone();
    if !v.brewing() {
        return say(c, "message.kaleidoscope_tavern.barrel.not_brewing");
    }
    let out = c.edits().entity(o).items[OUT].clone();
    let (name, n) = out.map_or((Text::translatable("block.minecraft.air", &[]), 0), |s| (Text::ItemName(s.clone()), s.count));
    let mut args = vec![name, Text::Literal(n.to_string()), Text::translatable(level_key(v.level), &[])];
    let key = if v.maxed() {
        "message.kaleidoscope_tavern.barrel.brew_info.full"
    } else {
        args.push(Text::Literal(tick_duration(v.time)));
        "message.kaleidoscope_tavern.barrel.brew_info.next"
    };
    c.cmd(Cmd::Overlay(Text::TranslatableWith { key: key.into(), args }));
}

/// getStateForPlacement：上面三层 3×3 都要能放。
pub fn fits(c: &PlaceCtx) -> bool {
    let free = |q: IVec3| {
        let id = c.view.get(q);
        id == AIR || reg().state(id).flag(flag::REPLACEABLE)
    };
    (0..3).all(|y| (-1..=1).all(|z| (-1..=1).all(|x| (x, y, z) == (0, 0, 0) || free(c.pos + IVec3::new(x, y, z)))))
}

/// setPlacedBy：其余 26 格摆上。
pub fn placed(e: &mut Edits, p: IVec3, state: BlockId) {
    for y in 0..3 {
        for row in 0..3 {
            for col in 0..3 {
                if (y, row, col) != (0, 1, 1) {
                    let s = set_num(with(state, "layer", LAYERS[y as usize]), "index", (row * 3 + col) as u32);
                    e.set(p + IVec3::new(col - 1, y, row - 1), s);
                }
            }
        }
    }
    *data::<Barrel>(e, p) = Barrel::default();
}

/// handleRemove：挖一格整个桶都没；`p` 那格由引擎自己拆。
pub fn removed(e: &mut Edits, p: IVec3, id: BlockId, drop: bool) {
    let o = origin(p, id);
    for y in 0..3 {
        for z in -1..=1 {
            for x in -1..=1 {
                let q = o + IVec3::new(x, y, z);
                let b = e.get(q);
                if q != p && kind(b) == K::Barrel {
                    e.destroy(q, b, None, drop);
                }
            }
        }
    }
}

// ---------------- 龙头接酒 ----------------

/// 龙头下面那格摆着、掉着对的容器。
enum Under {
    Placed,
    /// `lv.loose` 里第几个。
    Loose(usize),
}

fn find_carrier(e: &Edits, tap: IVec3, carrier: BlockId) -> Option<Under> {
    let below = tap + vec(DOWN);
    if reg().item_id(e.get(below)) == Some(carrier) {
        return Some(Under::Placed);
    }
    e.lv.loose.iter().position(|l| l.stack.clone().is_some_and(|s| s.id == carrier) && l.pos.floor().as_ivec3() == below).map(Under::Loose)
}

/// canTapExtract：酿着、有产物，下面摆着或掉着对的容器。不行时返回要说的话。
pub fn can_tap(e: &mut Edits, o: IVec3, tap: IVec3) -> Result<(), &'static str> {
    let v = data::<Barrel>(e, o).clone();
    if !v.brewing() {
        return Err("message.kaleidoscope_tavern.barrel.tap_extract_not_brewing");
    }
    if e.entity(o).items[OUT].is_none() {
        return Err("message.kaleidoscope_tavern.barrel.tap_extract_empty");
    }
    if v.carrier().is_some_and(|c| find_carrier(e, tap, c).is_some()) {
        return Ok(());
    }
    Err(if e.get(tap + vec(DOWN)) == AIR { "message.kaleidoscope_tavern.barrel.tap_extract_empty_container" } else { "message.kaleidoscope_tavern.barrel.tap_extract_invalid_container" })
}

/// doTapExtract：取一瓶出来，下面摆着容器就换成酒，掉着的就扣一个、在下面摆一瓶（摆不下就掉出来）；取空了桶清零。
pub fn extract(e: &mut Edits, o: IVec3, tap: IVec3) {
    let v = data::<Barrel>(e, o).clone();
    let Some(out) = e.entity(o).items[OUT].clone().filter(|_| v.brewing()) else { return };
    let (Some(result), Some(carrier)) = (v.result(), v.carrier()) else { return };
    let below = tap + vec(DOWN);
    let was = e.get(below);
    let Some(under) = find_carrier(e, tap, carrier) else { return };
    e.entity(o).items[OUT] = out.with(out.count - 1);
    if let Under::Loose(k) = under
        && let Some(l) = e.lv.loose[k].stack.clone()
    {
        e.lv.loose[k].stack = l.with(l.count - 1);
    }
    let placed = matches!(under, Under::Placed);
    let bottle = Stack::new(result, 1);
    let bottle = if is_bottle(&bottle) { filled(result, v.level) } else { bottle };
    match bottle.name().strip_prefix(NS).and_then(|_| reg().default_of(bottle.name())) {
        Some(b) if placed || was == AIR => {
            let b = if reg().get(b, "facing").is_some() && reg().get(was, "facing").is_some() { face(b, facing_of(was)) } else { b };
            e.set(below, b);
            if kind(b) == K::Drink {
                e.entity(below).items[0] = Some(bottle);
            }
        }
        _ => {
            if placed {
                e.set(below, AIR);
            }
            e.pop(below, bottle);
        }
    }
    // resetIfOutputEmpty
    if e.entity(o).items[OUT].is_none() {
        *data::<Barrel>(e, o) = Barrel { open: v.open, ..Barrel::default() };
        e.entity(o).items.iter_mut().for_each(|s| *s = None);
    }
}
