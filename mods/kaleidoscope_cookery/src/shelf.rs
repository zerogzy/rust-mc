//! 往上面放东西的几样：砧板、竹筛、果篮、厨具架、烤肉架。

use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockId, BlockView, DVec3, HandlerCtx, HandlerView, Hit, IVec3, InteractionResult, ItemHandler, PlaceCtx, Slot, Stack, reg, rules};

use crate::addon::addon;
use crate::blocks::{K, kind};
use crate::hand::*;
use crate::recipes;

const DONE: InteractionResult = InteractionResult::Success;
const PASS: InteractionResult = InteractionResult::Pass;

fn take_sound(c: &mut BlockCtx, p: IVec3) {
    sound(c, p, "entity.item_frame.remove_item", 1.0, 1.0);
}

fn put_sound(c: &mut BlockCtx, p: IVec3) {
    sound(c, p, "entity.item_frame.add_item", 1.0, 1.0);
}

// ---- 砧板 ----
// 物品 0 是放着的，data[0] 切了几刀，`Home::recipe` 是配方号（从 1 数）。

/// `ChoppingBoardBlock.useItemOn`：放上去 → 拿刀切 → 切够了随便点一下出成品；潜行空手拿回没切过的。
pub fn use_board(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    let h = held(c);
    let (cut, recipe) = (be(c, p).data[0], home(c, p).recipe);
    if recipe == 0
        && let Some(s) = &h
        && let Some(n) = recipes::board(s.id)
    {
        let b = be(c, p);
        (b.items[0], b.data[0]) = (s.with(1), 0);
        home(c, p).recipe = n;
        spend(c, 1);
        sound(c, p, "block.wood.place", 1.0, 1.2);
        return DONE;
    }
    if let Some(r) = recipes::board_of(recipe) {
        if cut >= r.count.unwrap_or(4) {
            let was = name_of(be(c, p).items[0].clone());
            for s in &r.outs {
                board_pop(c, p, s.clone());
            }
            if let Some(a) = addon().filter(|_| cut > 0) {
                (a.chopped)(c, p, was);
            }
            board_reset(c, p);
            let pitch = 2.0 + c.random_float() * 0.2;
            sound(c, p, "block.wood.place", 1.0, pitch);
            return DONE;
        }
        if knife(h.clone()) {
            be(c, p).data[0] = cut + 1;
            chop(c, p);
            if c.random_float() < 0.25 {
                c.hurt_held(1);
            }
            return DONE;
        }
    }
    if shift(c)
        && cut == 0
        && let Some(s) = be(c, p).items[0].clone()
    {
        c.give(s);
        board_reset(c, p);
        let pitch = 1.2 + c.random_float() * 0.2;
        sound(c, p, "entity.item_frame.remove_item", 1.0, pitch);
        return DONE;
    }
    if knife(h) {
        chop(c, p);
        return DONE;
    }
    PASS
}

/// `playParticlesSound`：两点暴击粒子加木头声。
fn chop(c: &mut BlockCtx, p: IVec3) {
    let at = DVec3::new(0.25 + c.random_float() as f64 / 2.0, 0.25, 0.25 + c.random_float() as f64 / 2.0);
    c.puff("crit", p.as_dvec3() + at, DVec3::ZERO, 2);
    let pitch = 1.5 + c.random_float() * 0.4;
    // 森罗烧烤：切红薯粉第 2 刀是倒水声
    let b = be(c, p);
    let water = b.data[0] == 2 && name_of(b.items[0].clone()) == "kaleidoscope_grilling:sweet_potato_powder";
    sound(c, p, if water { "item.bucket.empty" } else { "block.wood.place" }, 1.0, pitch);
}

/// 从砧板上弹出一样。
pub fn board_pop(c: &mut BlockCtx, p: IVec3, s: Stack) {
    throw(c, p.as_dvec3() + DVec3::new(0.5, 0.25, 0.5), DVec3::ZERO, s);
}

fn board_reset(c: &mut BlockCtx, p: IVec3) {
    let b = be(c, p);
    (b.items[0], b.data[0]) = (None, 0);
    home(c, p).recipe = 0;
}

// ---- 竹筛 ----
// 物品 0..4 四格，data[i] 每格晒了多久；`Home::recipe` 每格两位：0 没好、1 晒好、2 泡好。

pub const TRAY: usize = 4;
const DRIED: u16 = 1;
const SOAKED: u16 = 2;

fn tray_state(c: &mut BlockCtx, p: IVec3, i: usize) -> u16 {
    home(c, p).recipe >> (i * 2) & 3
}

fn tray_set(c: &mut BlockCtx, p: IVec3, i: usize, progress: u16, state: u16) {
    be(c, p).data[i] = progress;
    let h = home(c, p);
    h.recipe = h.recipe & !(3 << (i * 2)) | state << (i * 2);
}

/// `BambooTrayBlock.useItemOn`：点上面，按点的位置分四格；空手拿一个（潜行拿一组），拿着东西往里放。
pub fn use_tray(c: &mut BlockCtx, p: IVec3, id: BlockId, hit: &Hit) -> InteractionResult {
    let h = held(c);
    if hit.face != UP || name_of(h.clone()) == reg().block(id).name {
        return PASS;
    }
    let at = hit.point - p.as_dvec3();
    let i = (at.z >= 0.5) as usize * 2 + (at.x >= 0.5) as usize;
    let have = be(c, p).items[i].clone();
    match (h, have) {
        (None, None) => {}
        (None, Some(s)) => {
            let n = if shift(c) { s.count } else { 1 };
            be(c, p).items[i] = s.with(s.count - n);
            if n == s.count {
                tray_set(c, p, i, 0, 0);
            }
            hand_give(c, s.with(n));
            take_sound(c, p);
        }
        (Some(s), None) => {
            be(c, p).items[i] = Some(s.clone());
            tray_set(c, p, i, 0, 0);
            spend(c, s.count);
            put_sound(c, p);
        }
        (Some(s), Some(t)) if tray_state(c, p, i) == 0 && t.same(&s) => {
            let n = s.count.min(s.max().saturating_sub(t.count));
            if n > 0 {
                be(c, p).items[i] = t.with(t.count + n);
                spend(c, n);
                put_sound(c, p);
            }
        }
        _ => {}
    }
    DONE
}

/// `BambooTrayBlockEntity.serverTick`：每 19 刻，淋雨或滴水石滴水就泡，不下雨又露天就晒。
pub fn tick_tray(c: &mut BlockCtx, p: IVec3) {
    let off = (p.x + p.y + p.z) as i64;
    if (c.game_time() as i64 + off).rem_euclid(19) != 0 {
        return;
    }
    let wet = c.is_raining_at(p + vec(UP)) || c.view().drip_into(p) == Some(false);
    let dry = !c.edits().lv.weather.is_raining() && sunny(&c.view(), p);
    if !wet && !dry {
        return;
    }
    let want = if wet { SOAKED } else { DRIED };
    for i in 0..TRAY {
        let Some(s) = be(c, p).items[i].clone() else { continue };
        let state = tray_state(c, p, i);
        if state == want {
            continue;
        }
        let Some(r) = recipes::tray(s.id, wet) else {
            be(c, p).data[i] = 0;
            continue;
        };
        if state != 0 {
            tray_set(c, p, i, 0, 0);
        }
        let time = r.time.unwrap_or(1800);
        let progress = be(c, p).data[i].saturating_add(19);
        be(c, p).data[i] = progress;
        if progress >= time
            && let Some(o) = r.out()
        {
            let n = (o.count as u32 * s.count as u32).min(o.max() as u32) as u8;
            be(c, p).items[i] = o.with(n);
            tray_set(c, p, i, time, want);
        }
    }
}

/// `hasDryingExposure`：上面看得见天，或者一路往上只有空气、无色玻璃和别的竹筛。
fn sunny(v: &BlockView, p: IVec3) -> bool {
    let up = p + vec(UP);
    v.can_see_sky(up)
        || (up.y..=v.max_y()).all(|y| {
            let s = v.get(IVec3::new(p.x, y, p.z));
            s == AIR || matches!(reg().block(s).name, "glass" | "glass_pane") || kind(s) == K::Tray
        })
}

/// 漏斗：底面只拿晒好、泡好的，别的面只往没好的格子里添。
pub struct TrayHopper {
    pub bottom: bool,
}

impl ItemHandler for TrayHopper {
    fn size(&self, _: &HandlerView) -> usize {
        TRAY
    }

    fn insert(&self, h: &mut HandlerCtx, i: usize, s: &Stack, n: u32) -> u32 {
        let p = h.pos;
        let c = &mut h.level();
        if self.bottom || i >= TRAY || tray_state(c, p, i) != 0 {
            return 0;
        }
        let have = be(c, p).items[i].clone();
        if have.clone().is_some_and(|t| !t.same(s)) {
            return 0;
        }
        let was = have.map_or(0, |t| t.count);
        let n = n.min((s.max() - was.min(s.max())) as u32) as u8;
        if n > 0 {
            be(c, p).items[i] = s.with(was + n);
            if was == 0 {
                tray_set(c, p, i, 0, 0);
            }
        }
        n as u32
    }

    fn extract(&self, h: &mut HandlerCtx, i: usize, s: &Stack, n: u32) -> u32 {
        let p = h.pos;
        let c = &mut h.level();
        if !self.bottom || i >= TRAY || tray_state(c, p, i) == 0 {
            return 0;
        }
        let Some(t) = be(c, p).items[i].clone().filter(|t| t.same(s)) else { return 0 };
        let n = n.min(t.count as u32) as u8;
        be(c, p).items[i] = t.with(t.count - n);
        tray_set(c, p, i, 0, 0);
        n as u32
    }
}

// ---- 果篮 ----

pub const BASKET: usize = 8;

/// `FruitBasketBlock.useItemOn`：潜行拿出第一格，拿着东西就往里塞（能放进容器的才行）。
pub fn use_basket(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    if shift(c) {
        if let Some(s) = be(c, p).items.iter_mut().find_map(Option::take) {
            c.give(s);
            take_sound(c, p);
        }
        return DONE;
    }
    let Some(s) = held(c).filter(|s| s.name() != "kaleidoscope_cookery:transmutation_lunch_bag") else { return PASS };
    if !fits(&s) {
        return DONE;
    }
    let left = fill(&mut be(c, p).items[..BASKET], s.clone());
    if left != s.count {
        c.set_held(s.with(left));
        put_sound(c, p);
    }
    DONE
}

/// 先并进一样的，再放空格；返回剩几个。
pub fn fill(items: &mut [Slot], s: Stack) -> u8 {
    let (max, mut left) = (s.max(), s.count);
    for t in items.iter_mut().flatten().filter(|t| t.same(&s)) {
        let n = left.min(max.saturating_sub(t.count));
        t.count += n;
        left -= n;
    }
    for t in items.iter_mut().filter(|t| t.is_none()) {
        let n = left.min(max);
        *t = s.with(n);
        left -= n;
    }
    left
}

// ---- 厨具架 ----

/// NeoForge `Tags.Items.TOOLS`：剑、斧、镐、锹、锄、刀、矛和几样单独的工具。
fn is_tool(s: &Stack) -> bool {
    let n = s.name();
    ["_sword", "_axe", "_pickaxe", "_shovel", "_hoe", "_knife", "_spear"].iter().any(|t| n.ends_with(t))
        || matches!(n, "shears" | "bow" | "crossbow" | "trident" | "fishing_rod" | "brush" | "mace" | "shield")
        || is(Some(s.clone()), "c:tools")
        || knife(Some(s.clone()))
}

/// `KitchenwareRacksBlock.useItemOn`：按点在左半还是右半，挂一件工具，空手取下来。
pub fn use_racks(c: &mut BlockCtx, p: IVec3, id: BlockId, hit: &Hit) -> InteractionResult {
    // 点的位置相对中心，转到朝向的反面朝南的坐标里看 x
    let d = hit.point - (p.as_dvec3() + 0.5);
    let turn = (yaw(opposite(facing_of(id))) as f64).to_radians();
    let i = if d.x * turn.cos() + d.z * turn.sin() > 0.0 { 0 } else { 1 };
    match (held(c), be(c, p).items[i].clone()) {
        (None, Some(s)) => {
            be(c, p).items[i] = None;
            c.set_held(Some(s));
            take_sound(c, p);
            DONE
        }
        (Some(s), None) if is_tool(&s) => {
            be(c, p).items[i] = s.with(1);
            c.set_held(s.with(s.count - 1));
            put_sound(c, p);
            DONE
        }
        _ => PASS,
    }
}

// ---- 烤肉架 ----
// 上下两半各串一份：物品 0 生的、1 烤好的，data[0] 还剩几刻。

fn other_half(id: BlockId) -> usize {
    if reg().is(id, "half", "lower") { UP } else { DOWN }
}

/// 朝着人看的方向，上面一格也得放得下。
pub fn spit_placement(c: &PlaceCtx, id: BlockId) -> Option<BlockId> {
    let (v, p, up) = (&c.view, c.pos, c.pos + vec(UP));
    let power = v.has_neighbor_signal(p) || v.has_neighbor_signal(up);
    (p.y < v.max_y() && replaceable(v.get(up))).then(|| withb(face(id, c.horizontal_direction()), "powered", power))
}

/// 另一半没了跟着没，朝向和通电跟另一半。
pub fn spit_shape(id: BlockId, d: usize, n: BlockId) -> BlockId {
    if d != other_half(id) {
        id
    } else if same_block(n, id) && reg().get(n, "half") != reg().get(id, "half") {
        withb(face(id, facing_of(n)), "powered", on(n, "powered"))
    } else {
        AIR
    }
}

/// 两半任一半有信号就通电。
pub fn spit_signal(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let power = c.has_neighbor_signal(p) || c.has_neighbor_signal(p + vec(other_half(id)));
    if power != on(id, "powered") {
        c.set(p, withb(id, "powered", power));
    }
}

fn noise(c: &mut BlockCtx, p: IVec3, name: &str) {
    let (v, pitch) = (0.5 + c.random_float(), c.random_float() * 0.7 + 0.6);
    sound(c, p, name, v, pitch);
}

/// `ShawarmaSpitBlock.useItemOn`：一次串最多 8 个，能在营火上烤的才行；拿的时候通着电烫手。
pub fn use_spit(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    if shift(c) {
        return PASS;
    }
    let b = be(c, p);
    let (raw, done, time) = (b.items[0].clone(), b.items[1].clone(), b.data[0]);
    if raw.is_none()
        && done.is_none()
        && let Some(s) = held(c)
        && let Some((out, ticks)) = rules().campfire_cook(s.id)
    {
        let n = s.count.min(8);
        let b = be(c, p);
        (b.items[0], b.items[1], b.data[0]) = (s.with(n), out.with(n), ticks);
        c.set_held(s.with(s.count - n));
        noise(c, p, "entity.item_frame.add_item");
        return DONE;
    }
    let Some(s) = (if time == 0 { done } else { raw }) else { return PASS };
    let b = be(c, p);
    b.items.fill(None);
    b.data[0] = 0;
    if on(id, "powered") {
        scald(c);
    }
    c.give(s);
    noise(c, p, "entity.item_frame.remove_item");
    DONE
}

/// 通着电才转：冒烟噼啪，烤好了嗤一声。
pub fn tick_spit(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let b = be(c, p);
    let (raw, done, time) = (b.items[0].clone(), b.items[1].clone(), b.data[0]);
    if !on(id, "powered") || raw.is_none() && done.is_none() {
        return;
    }
    if c.random_float() < 0.25 {
        steam(c, p.as_dvec3() + 0.5, DVec3::new(0.25, 0.2, 0.25), 1);
    }
    if c.random(20) == 0 {
        noise(c, p, "block.campfire.crackle");
    }
    if raw.is_some() {
        if time > 0 {
            be(c, p).data[0] = time - 1;
        } else {
            noise(c, p, "block.fire.extinguish");
            be(c, p).items[0] = None;
        }
    }
}
