//! 登记方块和方块实体；放下去、右键、拆掉、长大时各找谁。

use modapi::building::sim::Aabb;
use modapi::building::sim::behavior::over;
use modapi::building::world::blocks::flag;
use modapi::dir::*;
use modapi::{
    AIR, BlockBehaviour, BlockCtx, BlockDrops, BlockEntityType, BlockId, BlockKey, BlockProps, BlockView, Box6, ComparatorCtx, DVec3, FluidState, Hit, IVec3, InteractionResult, ItemHandler, PlaceCtx, Player, Prio, Registrar,
    Rotation, Slot, StateView, Support, reg,
};
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::hand::*;
use crate::table::{NS, Row, TABLE, own_sound, st};
use crate::{crops, deco, mill, recipe_item, shelf, steamer, stockpot, stove, teapot, trash};

/// 有自己行为的几类方块。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum K {
    /// 整块的（油块、红灯笼），和原版的普通方块一样。
    None,
    Rice,
    Tea,
    /// 番茄、辣椒、生菜：和小麦一样长。
    Crop,
    Pot,
    Stove,
    OilPot,
    Basin,
    /// 摆着的菜：一格、1×2、3×3。
    Bite,
    Bite2,
    Bite9,
    Stockpot,
    Steamer,
    Mill,
    Ristra,
    Stool,
    Bench,
    Chair,
    Table,
    Eight,
    Plate,
    Stack,
    Cup,
    Teacup,
    MilkTea,
    Board,
    Tray,
    Fruit,
    Racks,
    Spit,
    Teapot,
    Trash,
    Banner,
    Recipe,
    Straw,
}

fn kind_of(row: &Row) -> K {
    const CLASSES: [(&str, K); 37] = [
        ("RiceCropBlock", K::Rice),
        ("TeaTreeBlock", K::Tea),
        ("BaseCropBlock", K::Crop),
        ("ChiliCropBlock", K::Crop),
        ("LettuceCropBlock", K::Crop),
        ("PotBlock", K::Pot),
        ("StoveBlock", K::Stove),
        ("OilPotBlock", K::OilPot),
        ("EnamelBasinBlock", K::Basin),
        ("FoodBiteBlock", K::Bite),
        ("FoodBiteOneByTwoBlock", K::Bite2),
        ("FoodBiteThreeByThreeBlock", K::Bite9),
        ("StockpotBlock", K::Stockpot),
        ("SteamerBlock", K::Steamer),
        ("MillstoneBlock", K::Mill),
        ("ChiliRistraBlock", K::Ristra),
        ("StrungMushroomsBlock", K::Ristra),
        ("CookStoolBlock", K::Stool),
        ("LongBenchBlock", K::Bench),
        ("ChairBlock", K::Chair),
        ("TableBlock", K::Table),
        ("EightImmortalsTableBlock", K::Eight),
        ("PlateBlock", K::Plate),
        ("StackableFoodBlock", K::Stack),
        ("EmptyCupBlock", K::Cup),
        ("TeacupBlock", K::Teacup),
        ("ClayPotMilkTeaBlock", K::MilkTea),
        ("ChoppingBoardBlock", K::Board),
        ("BambooTrayBlock", K::Tray),
        ("FruitBasketBlock", K::Fruit),
        ("KitchenwareRacksBlock", K::Racks),
        ("ShawarmaSpitBlock", K::Spit),
        ("TeapotBlock", K::Teapot),
        ("TrashCanBlock", K::Trash),
        ("TeaBannerBlock", K::Banner),
        ("RecipeBlock", K::Recipe),
        ("StrawBlocks", K::Straw),
    ];
    CLASSES.iter().find(|c| row.classes.first().is_some_and(|n| n == c.0)).map_or(K::None, |c| c.1)
}

static BY_NAME: LazyLock<HashMap<&'static str, K>> = LazyLock::new(|| TABLE.blocks.iter().map(|r| (r.name.as_str(), kind_of(r))).collect());

/// 按方块下标。
static KINDS: LazyLock<Vec<K>> = LazyLock::new(|| reg().blocks.iter().map(|b| b.name.strip_prefix(NS).and_then(|n| BY_NAME.get(n).copied()).unwrap_or(K::None)).collect());

pub fn kind(id: BlockId) -> K {
    KINDS[reg().state(id).block as usize]
}

/// 占 3×3 的（石磨、冷切火腿）九格各叫什么。
const NINE: [(i32, i32, &str); 9] = [
    (-1, -1, "left_up"),
    (0, -1, "up"),
    (1, -1, "right_up"),
    (-1, 0, "left_center"),
    (0, 0, "center"),
    (1, 0, "right_center"),
    (-1, 1, "left_down"),
    (0, 1, "down"),
    (1, 1, "right_down"),
];

/// 这一格离正中多远。
pub fn nine(id: BlockId) -> (i32, i32) {
    NINE.iter().find(|n| reg().is(id, "part", n.2)).map_or((0, 0), |n| (n.0, n.1))
}

/// 1×2 的菜，另一半在哪边（`position` 1 是放的那格，0 在它的 `cw`）。
fn bite_side(id: BlockId) -> usize {
    let f = facing_of(id);
    if num(id, "position") == 0 { opposite(cw(f)) } else { cw(f) }
}

/// 引擎当成那种原版方块的：规则由引擎做，这里只改不一样的。
fn engine_class(k: K) -> bool {
    matches!(k, K::None | K::Crop | K::Straw)
}

struct Piece {
    row: &'static Row,
    k: K,
}

/// 贴在墙上、地上、天花板上（`FaceAttachedHorizontalDirectionalBlock`）：挑第一个贴得住的，返回朝的那面和状态。
fn attached(c: &PlaceCtx) -> Option<(usize, BlockId)> {
    let look = c.horizontal_direction();
    c.nearest_looking_directions()
        .into_iter()
        .map(|d| match d {
            UP => (d, face(with(c.default, "face", "ceiling"), look)),
            DOWN => (d, face(with(c.default, "face", "floor"), look)),
            _ => (d, face(with(c.default, "face", "wall"), opposite(d))),
        })
        .find(|&(_, s)| clings(&c.view, s, c.pos))
}

fn clings(v: &BlockView, id: BlockId, p: IVec3) -> bool {
    let d = match reg().get(id, "face") {
        Some("ceiling") => UP,
        Some("floor") => DOWN,
        _ => opposite(facing_of(id)),
    };
    v.is_face_sturdy(p + vec(d), opposite(d), Support::Full)
}

impl BlockBehaviour for Piece {
    fn overrides(&self) -> u32 {
        match self.k {
            K::Crop => over::USE_ITEM_ON,
            K::Straw => over::FALL_ON,
            _ => 0,
        }
    }

    fn use_item_on(&self, c: &mut BlockCtx, _: Slot, id: BlockId, p: IVec3, _: &Player, hit: Hit) -> InteractionResult {
        match self.k {
            K::Rice | K::Tea | K::Crop => crops::harvest(c, p, id),
            K::Stove => stove::use_stove(c, p, id),
            K::OilPot => stove::use_oil_pot(c, p),
            K::Basin => stove::use_basin(c, p, id),
            K::Bite | K::Bite2 | K::Bite9 => stove::bite(c, p, id),
            K::Pot => stove::use_pot(c, p, id),
            K::Stockpot => stockpot::use_stockpot(c, p, id),
            K::Steamer => steamer::use_steamer(c, p, id),
            K::Mill => mill::use_mill(c, p, id),
            K::Ristra => crops::pick_ristra(c, p, id),
            K::Stool | K::Bench => deco::use_stool(c, p, id),
            K::Chair => deco::use_chair(c, p, id),
            K::Table => deco::use_table(c, p, id),
            K::Plate => deco::use_plate(c, p, id),
            K::Stack => deco::use_stack(c, p, id),
            K::Cup => deco::use_cup(c, p, id),
            K::Teacup => deco::use_teacup(c, p, id),
            K::MilkTea => deco::use_milk_tea(c, p, id),
            K::Board => shelf::use_board(c, p),
            K::Tray => shelf::use_tray(c, p, id, &hit),
            K::Fruit => shelf::use_basket(c, p),
            K::Racks => shelf::use_racks(c, p, id, &hit),
            K::Spit => shelf::use_spit(c, p, id),
            K::Teapot => teapot::use_teapot(c, p),
            K::Trash => trash::use_trash(c, p),
            K::Banner => trash::use_banner(c, p),
            K::Recipe => recipe_item::take_down(c, p),
            K::None | K::Eight | K::Straw => InteractionResult::TryEmptyHand,
        }
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let (id, p, look, v) = (c.default, c.pos, c.horizontal_direction(), &c.view);
        let front = opposite(look);
        let here = v.get(p);
        let id = match self.k {
            K::Pot => withb(face(id, front), "has_base", !floor(v, p)),
            // 从下面点上去且上面能挂：挂链子；不然下面不实心就带锅架
            K::Stockpot if c.clicked_face() == DOWN && hook(v, p) => withb(face(id, front), "has_chains", true),
            K::Stockpot => withb(face(id, front), "has_base", !floor(v, p)),
            // 叠在半个上面就成整个
            K::Steamer if kind(here) == K::Steamer => return Some(withb(withb(here, "half", false), "has_base", steamer::has_base(v, p))),
            K::Steamer => withb(face(id, front), "has_base", steamer::has_base(v, p)),
            K::Stove | K::Bite | K::OilPot | K::Stool | K::Chair | K::Board | K::Fruit | K::Racks | K::Trash | K::Plate | K::Cup | K::Teacup | K::MilkTea => face(id, front),
            K::Bite2 if !replaceable(v.get(p + vec(cw(front)))) => return None,
            K::Bite2 => with(face(id, front), "position", "1"),
            K::Bite9 | K::Mill if !NINE.iter().all(|n| (n.0, n.1) == (0, 0) || replaceable(v.get(p + IVec3::new(n.0, 0, n.1)))) => return None,
            K::Bite9 | K::Mill => with(face(id, front), "part", "center"),
            K::Rice => return crops::rice_placement(c),
            K::Teapot => teapot::placement(c, face(id, front)),
            K::Tray => withb(id, "stand", kind(v.get(p + vec(DOWN))) == K::Tray),
            K::Spit => shelf::spit_placement(c, id)?,
            K::Bench => deco::bench_placement(c, id),
            K::Table => deco::table_links(v, p, id, axis(look) != axis(E)),
            K::Eight => deco::eight_placement(c, id)?,
            K::Recipe => attached(c)?.1,
            // 第一个贴得住的是天花板就放不下
            K::Banner => attached(c).filter(|x| x.0 != UP)?.1,
            K::None | K::Tea | K::Crop | K::Basin | K::Ristra | K::Stack | K::Straw => id,
        };
        Some(if reg().get(id, "waterlogged").is_some() { withb(id, "waterlogged", reg().state(here).water()) } else { id })
    }

    /// 占好几格的把别的格补上。
    fn set_placed_by(&self, c: &mut BlockCtx, p: IVec3, id: BlockId) {
        match self.k {
            K::Rice => return crops::rice_placed(c, p, id),
            K::Eight => return deco::eight_placed(c, p, id),
            K::Bite2 => {
                c.set(p + vec(cw(facing_of(id))), with(id, "position", "0"));
                return;
            }
            K::Bite9 | K::Mill => {
                for (x, z, part) in NINE.iter().filter(|n| n.2 != "center") {
                    c.set(p + IVec3::new(*x, 0, *z), with(id, "part", part));
                }
                return;
            }
            K::Spit => {
                c.set(p + vec(UP), withb(with(id, "half", "upper"), "waterlogged", reg().state(c.get(p + vec(UP))).water()));
                return;
            }
            _ => {}
        }
    }

    /// 蒸笼上能再叠一个。
    fn can_be_replaced(&self, id: BlockId, item: BlockId, _: bool) -> Option<bool> {
        (self.k == K::Steamer && on(id, "half") && reg().item_id(id) == Some(item)).then_some(true)
    }

    fn can_survive(&self, v: &BlockView, id: BlockId, p: IVec3) -> bool {
        match self.k {
            K::Rice => crops::rice_stays(v, id, p),
            K::Tea => crops::tea_stays(v, p),
            K::Ristra => crops::ristra_stays(v, id, p),
            K::Recipe | K::Banner => clings(v, id, p),
            _ => true,
        }
    }

    fn update_shape(&self, v: &BlockView, id: BlockId, p: IVec3, d: usize, n: BlockId) -> BlockId {
        match self.k {
            // 上面进水就灭
            K::Stove if d == UP && on(id, "lit") && reg().state(n).water() => withb(id, "lit", false),
            // 另一半没了就跟着没，被吃了几口跟着抄
            K::Bite2 if d == bite_side(id) => {
                let half = same_block(n, id) && facing_of(n) == facing_of(id) && num(n, "position") != num(id, "position");
                if half { set_num(id, "bites", num(n, "bites")) } else { AIR }
            }
            K::Bite9 | K::Mill => {
                let (x, z) = nine(id);
                let q = IVec3::new(x, 0, z) + vec(d);
                if q.y == 0 && q.x.abs() <= 1 && q.z.abs() <= 1 && !same_block(n, id) { AIR } else { id }
            }
            K::Stockpot if d == DOWN && !on(id, "has_chains") || self.k == K::Stockpot && d == UP && !on(id, "has_base") => {
                withb(withb(id, "has_chains", hook(v, p)), "has_base", !floor(v, p))
            }
            K::Pot if d == DOWN => withb(id, "has_base", !floor(v, p)),
            // 底下变了重看锅架；上面又摞了一个就没盖子
            K::Steamer if d == DOWN => withb(id, "has_base", steamer::has_base(v, p)),
            K::Steamer if d == UP && kind(n) == K::Steamer => withb(id, "has_lid", false),
            K::Ristra if !crops::ristra_stays(v, id, p) => AIR,
            K::Ristra if d == DOWN => withb(id, "is_head", !same_block(n, id)),
            K::Tray if d == DOWN => withb(id, "stand", kind(n) == K::Tray),
            K::Teapot => teapot::shape(v, id, p, d),
            K::Spit => shelf::spit_shape(id, d, n),
            K::Bench if horizontal(d) && (axis(d) == axis(E)) == reg().is(id, "axis", "x") => deco::bench_links(v, p, id),
            K::Table if horizontal(d) => deco::table_links(v, p, id, axis(d) == axis(E)),
            K::Eight => deco::eight_shape(id, d, n),
            K::Rice | K::Tea | K::Recipe | K::Banner if !self.can_survive(v, id, p) => AIR,
            _ => id,
        }
    }

    fn on_place(&self, c: &mut BlockCtx, _: BlockId, p: IVec3, _: BlockId) {
        if self.k == K::Steamer {
            c.schedule(p, 2);
        }
    }

    fn neighbor_changed(&self, c: &mut BlockCtx, id: BlockId, p: IVec3, _: IVec3) {
        match self.k {
            K::Steamer => c.schedule(p, 2),
            K::Spit => shelf::spit_signal(c, p, id),
            K::Trash => trash::signal(c, p, id),
            _ => {}
        }
    }

    fn tick(&self, c: &mut BlockCtx, _: BlockId, p: IVec3) {
        if self.k == K::Steamer {
            steamer::tick_fall(c, p);
        }
    }

    fn random_tick(&self, c: &mut BlockCtx, id: BlockId, p: IVec3) {
        match self.k {
            K::Rice => crops::rice_grows(c, p, id),
            K::Tea => crops::tea_grows(c, p, id),
            K::Stove => stove::rain_on_stove(c, p, id),
            K::Teapot => teapot::random_tick(c, p),
            _ => {}
        }
    }

    fn is_valid_bonemeal_target(&self, _: &BlockView, _: IVec3, id: BlockId) -> bool {
        matches!(self.k, K::Rice | K::Tea) && crops::wants_bonemeal(id)
    }

    fn perform_bonemeal(&self, c: &mut BlockCtx, p: IVec3, id: BlockId) {
        crops::bonemeal(c, p, id);
    }

    /// 创造模式拆占好几格的：别的格不掉东西。
    fn player_will_destroy(&self, c: &mut BlockCtx, id: BlockId, p: IVec3, creative: bool) {
        if !creative {
            return;
        }
        let owner = match self.k {
            K::Bite2 if num(id, "position") == 0 => p + vec(bite_side(id)),
            K::Bite9 | K::Mill if !reg().is(id, "part", "center") => mill::center(p, id),
            K::Spit if reg().is(id, "half", "upper") => p + vec(DOWN),
            K::Rice if num(id, "location") != 0 => p - IVec3::Y * num(id, "location") as i32,
            _ => return,
        };
        if same_block(c.get(owner), id) {
            c.destroy_block(owner, false);
        }
    }

    fn fall_on(&self, c: &mut BlockCtx, id: BlockId, p: IVec3, distance: f64) {
        match self.k {
            K::Trash => trash::fall_in(c, p, id, distance),
            // 草垛：摔得高就有机会散开
            K::Straw => {
                sound(c, p, "block.grass.fall", 1.0, 1.0);
                if distance >= 3.0 && (c.random_float() as f64) < distance / 30.0 {
                    c.destroy_block(p, false);
                    for s in [st("rice_panicle", 5), st("rice", 4)].into_iter().flatten() {
                        c.drop(p, s);
                    }
                    c.puff("campfire", p.as_dvec3() + 0.5, DVec3::new(0.5, 0.5, 0.5), 10);
                }
            }
            _ => {}
        }
    }

    fn fall_damage(&self, _: BlockId) -> f64 {
        match self.k {
            K::Trash => 0.0,
            K::Straw => 0.2,
            _ => 1.0,
        }
    }

    fn is_seat(&self, _: BlockId) -> bool {
        matches!(self.k, K::Stool | K::Bench | K::Chair | K::Trash)
    }

    fn has_analog_output_signal(&self, _: &StateView) -> bool {
        matches!(self.k, K::Bite | K::Bite2 | K::Bite9 | K::OilPot | K::Basin | K::Trash)
    }

    fn get_analog_output_signal(&self, c: &ComparatorCtx, id: BlockId, p: IVec3, _: usize) -> u8 {
        // 有就至少 1
        let part = |n: u32, max: f64| (n as f64 / max * 14.0) as u8 + (n > 0) as u8;
        match self.k {
            K::Bite | K::Bite2 | K::Bite9 => (3u32.saturating_sub(num(id, "bites")) * 5) as u8,
            K::Basin => part(num(id, "oil_count"), 32.0),
            K::OilPot => part(c.numbers(p)[0] as u32, 256.0),
            _ => c.signal_from_container(p),
        }
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        TABLE.shapes[self.row.state(s)[1] as usize].clone()
    }

    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        TABLE.shapes[self.row.state(s)[0] as usize].clone()
    }

    fn get_light_emission(&self, s: &StateView) -> Option<u8> {
        Some(self.row.state(s)[2] as u8)
    }

    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        if s.get("waterlogged") == Some("true") { FluidState::Water } else { FluidState::Empty }
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turn_state(state, rotation.quarters())
    }
}

fn props(row: &'static Row, k: K) -> BlockProps {
    let p = row.block_props(own_sound);
    if engine_class(k) { p.engine_class(row.chain()) } else { p.extends(row.chain()) }
}

/// 放下去时，把物品带着的东西装进方块实体。
pub fn fill(c: &mut BlockCtx, p: IVec3, s: &modapi::Stack) {
    match kind(c.get(p)) {
        K::OilPot => stove::oil_pot_placed(c, p, s),
        K::Steamer => steamer::placed_with(c, p, s),
        K::Teapot => teapot::placed_with(c, p, s),
        K::Banner => trash::banner_placed(c, p, s),
        K::Recipe => recipe_item::placed(c, p, s),
        K::Fruit => {
            let items = unpack(s, shelf::BASKET);
            be(c, p).items[..shelf::BASKET].clone_from_slice(&items);
        }
        _ => {}
    }
}

/// 掉的东西跟着状态和里面装的走（各自的 `getDrops`）。
fn drops(ev: &mut BlockDrops, items: &[Slot], data: &[u16; 4]) {
    let id = ev.state;
    let own = |ev: &mut BlockDrops, f: &dyn Fn(modapi::Stack) -> modapi::Stack| {
        let name = reg().block(id).name;
        ev.drops.iter_mut().filter(|s| s.name() == name).for_each(|s| *s = f(s.clone()));
    };
    match kind(id) {
        K::Bite2 if num(id, "position") == 0 => ev.drops.clear(),
        K::Bite9 if !reg().is(id, "part", "center") => ev.drops.clear(),
        K::Mill => ev.drops = if reg().is(id, "part", "center") { st("millstone", 1).into_iter().collect() } else { Vec::new() },
        K::Spit if reg().is(id, "half", "upper") => ev.drops.clear(),
        K::Rice if num(id, "location") != 0 => ev.drops.clear(),
        K::Teapot => ev.drops = teapot::drops(items, data),
        K::Banner => ev.drops = trash::banner_drop(data).into_iter().collect(),
        K::Steamer => ev.drops = steamer::drops(id, items),
        K::Recipe => ev.drops = items.first().cloned().flatten().into_iter().collect(),
        K::Fruit => own(ev, &|s| pack(s, &items[..shelf::BASKET.min(items.len())])),
        K::OilPot => own(ev, &|s| stove::oil_pot(s, data[0], data[1] as u8)),
        K::Plate | K::Stack | K::Cup | K::Teacup => ev.drops = deco::drops(id),
        _ => {}
    }
}

/// 拆掉时哪些东西不撒出来：有的跟着掉的方块走，有的就是没了。
fn before_removal(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let b = be(c, p);
    let (state, chopped) = (b.data[0], b.data[0] != 0);
    let keep = |i: usize| match kind(id) {
        // 汤锅掉锅盖，料只在还没炖的时候掉
        K::Stockpot => i == 10 || i < 9 && state == 1,
        // 切过的不还
        K::Board => !chopped,
        _ => false,
    };
    match kind(id) {
        // 没烤好掉生的，烤好了掉熟的
        K::Spit => {
            if b.items[0].is_some() {
                b.items[1] = None;
            }
        }
        K::Stockpot | K::Board | K::Pot | K::Teapot | K::Steamer | K::Fruit | K::Recipe => b.items.iter_mut().enumerate().filter(|(i, _)| !keep(*i)).for_each(|(_, s)| *s = None),
        _ => {}
    }
}

fn tray_side(_: BlockId, side: Option<usize>) -> Option<&'static dyn ItemHandler> {
    Some(if side? == DOWN { &shelf::TrayHopper { bottom: true } } else { &shelf::TrayHopper { bottom: false } })
}

/// 登记全部方块：(名字, 键)。
pub fn register(r: &mut Registrar) -> Vec<(&'static str, BlockKey)> {
    let list: Vec<_> = TABLE
        .blocks
        .iter()
        .map(|row| {
            let k = kind_of(row);
            (row.name.as_str(), k, r.block(&row.name, props(row, k), Piece { row, k }))
        })
        .collect();
    let of = |k: K| list.iter().filter(|b| b.1 == k).map(|b| b.2).collect::<Vec<_>>();
    // 原模组只有油壶、茶壶、石磨、竹筛接漏斗，别的都不接
    let kitchen = |k: K, slots: u8| BlockEntityType::new(of(k), slots, "").not_container().synced().pre_remove_side_effects(before_removal);
    r.block_entity("pot", kitchen(K::Pot, 18).data::<Home>().ticker(stove::tick_pot));
    r.block_entity("stockpot", kitchen(K::Stockpot, 18).data::<Home>().ticker(stockpot::tick));
    r.block_entity("steamer", kitchen(K::Steamer, 9).data::<Home>().ticker(steamer::tick));
    r.block_entity("millstone", kitchen(K::Mill, 9).data::<Home>().ticker(mill::tick));
    r.block_entity("oil_pot", kitchen(K::OilPot, 9));
    r.block_entity("chair", kitchen(K::Chair, 9));
    r.block_entity("table", kitchen(K::Table, 9));
    r.block_entity("chopping_board", kitchen(K::Board, 9));
    r.block_entity("bamboo_tray", kitchen(K::Tray, 9).ticker(|c, p, _| shelf::tick_tray(c, p)));
    r.block_entity("fruit_basket", kitchen(K::Fruit, 9));
    r.block_entity("kitchenware_racks", kitchen(K::Racks, 9));
    r.block_entity("shawarma_spit", kitchen(K::Spit, 9).ticker(shelf::tick_spit));
    r.block_entity("teapot", kitchen(K::Teapot, 9).ticker(|c, p, _| teapot::tick(c, p)));
    r.block_entity("trash_can", kitchen(K::Trash, 9));
    r.block_entity("tea_banner", kitchen(K::Banner, 9));
    r.block_entity("recipe_block", kitchen(K::Recipe, 9));
    // 只为了画，照方块状态画，没有放东西
    r.block_entity("cold_cut_ham_slices", BlockEntityType::new(of(K::Bite9), 9, "").not_container().synced());

    r.item_handler_block_entity("kaleidoscope_cookery:teapot", |_, _| Some(&teapot::Hopper));
    r.item_handler_block_entity("kaleidoscope_cookery:millstone", |_, side| (side == Some(UP)).then_some(&mill::Hopper as &dyn ItemHandler));
    r.item_handler_block_entity("kaleidoscope_cookery:bamboo_tray", tray_side);
    r.item_handler_block_entity("kaleidoscope_cookery:oil_pot", |_, _| Some(&stove::OilHopper));

    r.on::<BlockDrops>(Prio::First, |ev, ctx| {
        if kind(ev.state) == K::None {
            return;
        }
        let (items, data) = ctx.block_entity(ev.pos).map_or((Vec::new(), [0; 4]), |b| (b.items.clone(), b.data));
        drops(ev, &items, &data);
    });
    r.on_level_tick(trash::swallow);
    mill::register(r);
    list.into_iter().map(|(n, _, b)| (n, b)).collect()
}

/// 这一格能不能让掉落物进来（垃圾桶口、茶壶上方）。
pub fn mouth(p: IVec3) -> Aabb {
    let q = p.as_dvec3();
    Aabb::new(q, q + DVec3::ONE)
}

/// 能被挤掉的（掉下来的东西、摆两格的菜）。
pub fn soft(id: BlockId) -> bool {
    id == AIR || reg().state(id).flag(flag::REPLACEABLE)
}
