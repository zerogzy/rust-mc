//! 杂草、粪便、饲料槽、摆着的鸡蛋、蜂箱喂食器、地上的桶。鸡笼在 [`crate::cage`]。
// 照抄 Farmers Dislikes（农夫琐事2）cn/eugene/farmersdislikes/block/{WeedBlock,DungBlock,TroughBlock,LaidChickenEggBlock,BeeFeederBlock,PlacedBucketBlock}.java
// 改动：桶里装什么全写在方块状态里，没有方块实体；杂草挖掉不掉经验（引擎的方块还不能掉经验）

use crate::util::*;
use crate::{bucket, feed, tips};
use modapi::command::Text;
use modapi::{
    AIR, BlockBehaviour, BlockCtx, BlockId, BlockProps, BlockView, Box6, Cmd, DVec3, FluidState, Hit, IVec3, InteractionResult, OffsetType, PlaceCtx, Player, Property, Push, Registrar, Slot, SoundType,
    Stack, StateView, Support, reg,
};

const GRASS: SoundType = SoundType { break_sound: "block.grass.break", step: "block.grass.step", place: "block.grass.place", hit: "block.grass.hit", volume: 1.0, pitch: 1.0 };
const GRAVEL: SoundType = SoundType { break_sound: "block.gravel.break", step: "block.gravel.step", place: "block.gravel.place", hit: "block.gravel.hit", volume: 1.0, pitch: 1.0 };

/// 一段孵多久（刻），三段孵出来。
pub const HATCH: u64 = 24000;

fn px(b: [u8; 6]) -> Box6 {
    b.map(|v| v as f32 / 16.0)
}

/// 照 `BaseEntityBlock` 以外的方块：站不住了就拆掉。
fn or_air(ok: bool, state: BlockId) -> BlockId {
    if ok { state } else { AIR }
}

fn shrink(c: &mut BlockCtx) {
    if !c.creative()
        && let Some((_, Some(s))) = c.held()
    {
        c.set_held(s.with(s.count - 1));
    }
}

/// 手里一个换成 `give`（`ItemUtils.createFilledResult`）。创造模式手里的不动。
fn trade(c: &mut BlockCtx, give: Slot) {
    let Some((_, Some(s))) = c.held() else { return };
    let Some(give) = give else { return };
    if c.creative() {
        return;
    }
    match s.with(s.count - 1) {
        None => c.set_held(Some(give)),
        left => {
            c.set_held(left);
            c.give(give);
        }
    }
}

// ---------------- 杂草 ----------------

struct Weed;

/// `VegetationBlock.mayPlaceOn`。
pub fn weed_stands(under: BlockId) -> bool {
    reg().tag(under, "supports_vegetation")
}

impl BlockBehaviour for Weed {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        weed_stands(c.view.get(c.pos - IVec3::Y)).then_some(c.default)
    }

    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, _: usize, _: BlockId) -> BlockId {
        or_air(weed_stands(c.get(pos - IVec3::Y)), state)
    }

    fn shape(&self, _: &StateView) -> Vec<Box6> {
        vec![px([0, 0, 0, 12, 13, 12])]
    }
}

// ---------------- 粪便 ----------------

struct Dung;

pub fn dung_stands(under: BlockId) -> bool {
    reg().state(under).sturdy(UP, Support::Full) || is(under, "farmland")
}

impl BlockBehaviour for Dung {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let here = reg().state(c.view.get(c.pos));
        let wet = here.water() && here.fluid_amount() == 8;
        dung_stands(c.view.get(c.pos - IVec3::Y)).then(|| reg().with_bool(c.default, "waterlogged", wet))
    }

    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, _: usize, _: BlockId) -> BlockId {
        or_air(dung_stands(c.get(pos - IVec3::Y)), state)
    }

    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        if s.bool("waterlogged") { FluidState::Water } else { FluidState::Empty }
    }

    fn shape(&self, _: &StateView) -> Vec<Box6> {
        vec![px([3, 0, 3, 13, 5, 13])]
    }
}

// ---------------- 饲料槽 ----------------

struct Trough;

/// 隔几刻找一次漏斗。
const HOPPER: u64 = 8;

/// 这格槽该跟哪边连。
fn connection(get: &dyn Fn(IVec3) -> BlockId, id: BlockId, p: IVec3) -> BlockId {
    let side = vec(cw(facing(id)));
    let c = if feed::joins(get(p + side), id) {
        "right"
    } else if feed::joins(get(p - side), id) {
        "left"
    } else {
        "single"
    };
    reg().with(id, "connection", c)
}

impl BlockBehaviour for Trough {
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, _: &Player, _: Hit) -> InteractionResult {
        let Some(f) = stack.and_then(|s| feed::feed(s.name())) else { return InteractionResult::TryEmptyHand };
        let Some((q, new)) = feed::fill(&|q| c.get(q), pos, state, f) else { return InteractionResult::Pass };
        c.set(q, new);
        c.sound_at(q.as_dvec3() + 0.5, "block.composter.fill_success", 0.7, 1.0);
        shrink(c);
        InteractionResult::Success
    }

    /// 只能两格连一条，插在两条中间、接到已经成对的上面都不行。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let id = reg().with(c.default, "facing", dir_name(c.horizontal_direction()));
        let side = vec(cw(facing(id)));
        let [a, b] = [c.pos + side, c.pos - side].map(|q| Some(c.view.get(q)).filter(|&n| feed::joins(n, id)));
        if a.is_some() && b.is_some() || a.or(b).is_some_and(|n| !reg().is(n, "connection", "single")) {
            return None;
        }
        Some(connection(&|q| c.view.get(q), id, c.pos))
    }

    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, _: BlockId) -> BlockId {
        if dir == UP || dir == DOWN { state } else { connection(&|q| c.get(q), state, pos) }
    }

    fn on_place(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
        if !reg().same_block(state, old) {
            c.schedule(pos, HOPPER);
        }
    }

    /// 上面、四周的漏斗里有合适的就拿一份。
    fn tick(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        c.schedule(pos, HOPPER);
        for d in [UP, N, S, W, E] {
            let h = pos + vec(d);
            if !is(c.get(h), "hopper") {
                continue;
            }
            for i in 0..c.items(h).len() {
                let Some(s) = c.items(h)[i].clone() else { continue };
                let Some((q, new)) = feed::feed(s.name()).and_then(|f| feed::fill(&|q| c.get(q), pos, state, f)) else { continue };
                c.set_item(h, i, s.with(s.count - 1));
                c.set(q, new);
                c.sound_at(q.as_dvec3() + 0.5, "block.composter.fill_success", 0.7, 1.0);
                return;
            }
        }
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        vec![px(if matches!(s.get("facing"), Some("north" | "south")) { [1, 0, 4, 15, 4, 12] } else { [4, 0, 1, 12, 4, 15] })]
    }
}

// ---------------- 摆着的鸡蛋 ----------------

pub const EGG: &str = "farmers_dislikes:laid_chicken_egg";

struct Egg;

/// 碎一个蛋。
pub fn crush(c: &mut BlockCtx, p: IVec3) {
    let id = c.get(p);
    if !is(id, EGG) {
        return;
    }
    let (n, pitch) = (num(id, "eggs"), 0.9 + c.random_float() * 0.2);
    c.sound_at(p.as_dvec3() + 0.5, "entity.turtle.egg_break", 0.7, pitch);
    c.broke(p, id);
    c.set(p, if n > 1 { set_num(id, "eggs", n - 1) } else { AIR });
}

/// 往 `p` 摆一个蛋：返回摆完是什么；摆不下是 None。
pub fn lay(get: &dyn Fn(IVec3) -> BlockId, p: IVec3) -> Option<BlockId> {
    let id = get(p);
    if is(id, EGG) {
        return (num(id, "eggs") < 4).then(|| set_num(id, "eggs", num(id, "eggs") + 1));
    }
    (free(id) && center_up(get(p - IVec3::Y))).then(|| base(EGG))
}

impl BlockBehaviour for Egg {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        center_up(c.view.get(c.pos - IVec3::Y)).then_some(c.default)
    }

    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, _: usize, _: BlockId) -> BlockId {
        or_air(center_up(c.get(pos - IVec3::Y)), state)
    }

    fn on_place(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
        if !reg().same_block(state, old) {
            c.schedule(pos, HATCH);
        }
    }

    /// 一段孵完了：只有放在干草块上才孵。
    fn tick(&self, c: &mut BlockCtx, id: BlockId, p: IVec3) {
        if !is(c.get(p - IVec3::Y), "hay_block") {
            return c.schedule(p, 1200);
        }
        let (n, pitch, at) = (num(id, "hatch"), 0.95 + c.random_float() * 0.1, p.as_dvec3());
        if n < 2 {
            c.sound_at(at + 0.5, "entity.turtle.egg_crack", 0.65, pitch);
            c.set(p, set_num(id, "hatch", n + 1));
            return c.schedule(p, HATCH);
        }
        c.sound_at(at + 0.5, "entity.turtle.egg_hatch", 0.8, pitch);
        c.set(p, AIR);
        for k in 0..num(id, "eggs") {
            c.cmd(crate::animals::chick(at + DVec3::new(0.3 + k as f64 * 0.2, 0.0, 0.3)));
        }
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        vec![px(if s.int("eggs") == 1 { [3, 0, 3, 12, 7, 12] } else { [0, 0, 0, 14, 7, 14] })]
    }
}

// ---------------- 蜂箱喂食器 ----------------

pub const FEEDER: &str = "farmers_dislikes:bee_feeder";

struct Feeder;

impl BlockBehaviour for Feeder {
    fn on_place(&self, c: &mut BlockCtx, _: BlockId, p: IVec3, _: BlockId) {
        crate::animals::feeder_placed(c, p);
    }

    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, _: &Player, _: Hit) -> InteractionResult {
        let Some(s) = stack else { return InteractionResult::TryEmptyHand };
        if s.name() != "farmers_dislikes:sugar_syrup" {
            return InteractionResult::Pass;
        }
        let n = num(state, "fill");
        if n >= 3 {
            c.cmd(tips::say("farmers_dislikes.msg.bee_feeder_full", &[]));
        } else {
            c.set(pos, set_num(state, "fill", n + 1));
            trade(c, one("glass_bottle"));
            c.sound_at(pos.as_dvec3() + 0.5, "item.bottle.empty", 0.7, 1.0);
        }
        InteractionResult::Success
    }

    fn use_without_item(&self, c: &mut BlockCtx, state: BlockId, _: IVec3, _: &Player, _: Hit) -> InteractionResult {
        if c.held().is_some_and(|h| h.1.is_some()) {
            return InteractionResult::Pass;
        }
        c.cmd(tips::say("farmers_dislikes.msg.bee_feeder.fill", &[&num(state, "fill").to_string(), "3"]));
        InteractionResult::Success
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        center_up(c.view.get(c.pos - IVec3::Y)).then_some(c.default)
    }

    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, _: usize, _: BlockId) -> BlockId {
        or_air(center_up(c.get(pos - IVec3::Y)), state)
    }

    fn shape(&self, _: &StateView) -> Vec<Box6> {
        vec![px([1, 0, 2, 15, 10, 14])]
    }
}

// ---------------- 地上的桶 ----------------

struct Placed;

fn turn(c: &mut BlockCtx, p: IVec3, what: &str, n: u32, give: &str, sound: &str) -> InteractionResult {
    turn_to(c, p, what, n, one(give), sound)
}

fn turn_to(c: &mut BlockCtx, p: IVec3, what: &str, n: u32, give: Slot, sound: &str) -> InteractionResult {
    c.set(p, bucket::placed_id(what, n));
    trade(c, give);
    c.sound_at(p.as_dvec3() + 0.5, sound, 0.7, 1.0);
    InteractionResult::Success
}

fn status(c: &mut BlockCtx, what: &str, n: u32) -> InteractionResult {
    let name = one(bucket::name(what, n)).map_or(Text::literal(""), Text::ItemName);
    c.cmd(tips::say_with("farmers_dislikes.msg.placed_bucket.status", vec![name, Text::literal(n.to_string()), Text::literal("3")]));
    InteractionResult::Success
}

impl BlockBehaviour for Placed {
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, p: IVec3, _: &Player, _: Hit) -> InteractionResult {
        let (Some(s), Some((what, n))) = (stack, bucket::placed(state)) else { return InteractionResult::TryEmptyHand };
        let room = |c: &str| n < 3 && (n == 0 || what == c);
        match (s.name(), what) {
            ("glass_bottle", "milk") => turn(c, p, "milk", n - 1, "farmers_dislikes:milk_bottle", "item.bottle.fill"),
            ("glass_bottle", "water") => turn_to(c, p, "water", n - 1, modapi::water_bottle(), "item.bottle.fill"),
            _ if modapi::is_water_bottle(&s) && room("water") => turn(c, p, "water", n + 1, "glass_bottle", "item.bottle.empty"),
            ("farmers_dislikes:milk_bottle", _) if room("milk") => turn(c, p, "milk", n + 1, "glass_bottle", "item.bottle.empty"),
            (name, _) => match bucket::contents(name) {
                Some((x, k)) if (k == 0) != (n == 0) => turn(c, p, x, k, bucket::name(what, n), "item.bucket.fill"),
                _ => status(c, what, n),
            },
        }
    }

    fn use_without_item(&self, c: &mut BlockCtx, state: BlockId, p: IVec3, player: &Player, _: Hit) -> InteractionResult {
        let Some((what, n)) = bucket::placed(state) else { return InteractionResult::Pass };
        if !player.crouching || c.held().is_some_and(|h| h.1.is_some()) {
            return status(c, what, n);
        }
        c.set(p, AIR);
        if let Some(s) = one(bucket::name(what, n)) {
            c.give(s);
        }
        c.sound_at(p.as_dvec3() + 0.5, "block.lantern.break", 0.5, 1.3);
        InteractionResult::Success
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        center_up(c.view.get(c.pos - IVec3::Y)).then_some(c.default)
    }

    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, _: usize, _: BlockId) -> BlockId {
        or_air(center_up(c.get(pos - IVec3::Y)), state)
    }

    fn shape(&self, _: &StateView) -> Vec<Box6> {
        vec![px([5, 0, 5, 11, 4, 11]), px([4, 4, 4, 12, 8, 12])]
    }
}

// ---------------- 登记 ----------------

/// 潜行右键把手里的蛋、桶放到地上：放在哪格、变成什么、声音。
pub fn set_down(get: &dyn Fn(IVec3) -> BlockId, name: &str, pos: IVec3, face: usize) -> Option<(IVec3, BlockId, &'static str, [f32; 2])> {
    if name == "egg" {
        let here = get(pos);
        let at = if is(here, EGG) && num(here, "eggs") < 4 || free(here) { pos } else { pos + vec(face) };
        return lay(get, at).map(|id| (at, id, "entity.turtle.egg_break", [0.55, 1.25]));
    }
    let (what, n) = bucket::contents(name).filter(|_| face == UP)?;
    let at = if free(get(pos)) { pos } else { pos + IVec3::Y };
    (free(get(at)) && center_up(get(at - IVec3::Y))).then(|| (at, bucket::placed_id(what, n), "block.lantern.place", [0.7, 1.3]))
}

pub fn register(r: &mut Registrar, all: &mut Vec<BlockId>) {
    let weed = || BlockProps::of().sound(GRASS).map_color(7).replaceable().no_collision().push_reaction(Push::Pop).ignited_by_lava().offset_type(OffsetType::Xyz).flammable(60, 100).grass_tint();
    r.block("short_weeds", weed(), Weed);
    r.block("fern_weeds", weed(), Weed);

    let dung = BlockProps::of()
        .prop(Property::bool("waterlogged"))
        .prop(Property::bool("natural"))
        .default_value("waterlogged", "false")
        .default_value("natural", "false")
        .strength(0.1, 0.1)
        .sound(GRAVEL)
        .map_color(26)
        .no_collision()
        .push_reaction(Push::Pop)
        .offset_type(OffsetType::Xyz);
    let dung = r.block("dung_block", dung, Dung);
    all.push(r.block_item(dung, modapi::ItemProps::of()).item);

    let trough = BlockProps::of()
        .prop(Property::of("facing", &["north", "south", "west", "east"]))
        .prop(Property::int("level", 0, 4))
        .prop(Property::of("feed_type", &["empty", "hay", "pig", "chicken"]))
        .prop(Property::of("connection", &["single", "left", "right"]))
        .strength(1.5, 1.5)
        .sound(SoundType::WOOD)
        .map_color(26)
        .no_occlusion()
        .ignited_by_lava();
    let trough = r.block("trough", trough, Trough);
    all.push(r.block_item_with(trough, modapi::ItemProps::of(), crate::items::Hint(&["trough.feed_types", "trough.automatic", "trough.connection"])).item);

    let egg = BlockProps::of()
        .prop(Property::int("hatch", 0, 2))
        .prop(Property::int("eggs", 1, 4))
        .strength(0.1, 0.1)
        .sound(SoundType::WOOL)
        .map_color(36)
        .no_occlusion()
        .push_reaction(Push::Pop)
        .offset_type(OffsetType::Xz);
    r.block("laid_chicken_egg", egg, Egg);

    let feeder = BlockProps::of().prop(Property::int("fill", 0, 3)).strength(0.5, 0.5).sound(SoundType::WOOD).map_color(13).no_occlusion().ignited_by_lava();
    let feeder = r.block("bee_feeder", feeder, Feeder);
    all.push(r.block_item_with(feeder, modapi::ItemProps::of(), crate::items::Hint(&["bee_feeder.support", "bee_feeder.feed"])).item);

    let placed = BlockProps::of()
        .prop(Property::of("content", &["empty", "milk", "water", "lava", "powder_snow"]))
        .prop(Property::int("level", 0, 3))
        .strength(0.3, 0.3)
        .sound(SoundType::METAL)
        .map_color(6)
        .no_collision()
        .push_reaction(Push::Block);
    r.block("placed_bucket", placed, Placed);

    // 桶敲掉时连里面的一起掉；一格几个蛋的一次只敲掉一个
    r.on::<modapi::BlockDrops>(modapi::Prio::Normal, |ev, _| {
        if let Some((what, n)) = bucket::placed(ev.state) {
            ev.drops = one(bucket::name(what, n)).into_iter().collect();
        }
    });
    r.on::<modapi::BreakBlock>(modapi::Prio::Late, |ev, ctx| {
        let n = num(ev.state, "eggs");
        if !is(ev.state, EGG) || n < 2 || ev.cancel {
            return;
        }
        ev.cancel = true;
        let (p, id, drop) = (ev.pos, ev.state, !ev.actor.creative());
        ctx.cmd(Cmd::edit(move |cx| {
            let mut c = cx.level();
            c.broke(p, id);
            c.set(p, set_num(id, "eggs", n - 1));
            if let Some(s) = Stack::named("egg", 1).filter(|_| drop) {
                c.drop(p, s);
            }
        }));
    });
}
