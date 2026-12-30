//! 登记方块和方块实体；放下去、右键、拆掉、长大时各找谁。

use modapi::building::sim::Aabb;
use modapi::building::sim::behavior::{DoorSet, over};
use modapi::dir::*;
use modapi::{
    AIR, Animate, BlockBehaviour, BlockCtx, BlockDrops, BlockEntityType, BlockId, BlockKey, BlockProps, BlockView, Box6, By, Cause, ComparatorCtx, DVec3, DamageType, FluidState, HandlerCtx,
    HandlerView, Hit, IVec3, Identifier, InsideEntity, InteractionResult, ItemHandler, Kind, MobDrops, PlaceCtx, Player, Prio, Registrar, Rotation, Scaling, SignStyle, Slot, Spring, Stack, StateView, Support, Typed, intern_damage_type, reg,
};
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::feasts::{self, Feast};
use crate::hand::*;
use crate::kitchen::{self, Basket, Board, Pot, Skillet, Stove};
use crate::menu::Menus;
use crate::table::{NS, Row, TABLE, base, block_name, st};
use crate::{plants, ropes};

/// 有自己行为的几类方块。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum K {
    /// 整块的（箱子、袋子），和原版的普通方块一样。
    None,
    Stove,
    Pot,
    Skillet,
    Basket,
    Board,
    RiceBale,
    StrawBale,
    Rope,
    Net,
    Fence,
    Gate,
    Cabinet,
    Rug,
    Tatami,
    Mat,
    HalfMat,
    Sign,
    Colony,
    Compost,
    RichSoil,
    Farmland,
    Pie,
    Shrub,
    Wild,
    WildRice,
    /// 卷心菜、洋葱：和小麦一样。
    Crop,
    Budding,
    Tomato,
    Rice,
    Panicles,
    Feast,
}

fn kind_of(row: &Row) -> K {
    // 前面的先认：子类在父类前面
    const CLASSES: [(&str, K); 35] = [
        ("StoveBlock", K::Stove),
        ("CookingPotBlock", K::Pot),
        ("SkilletBlock", K::Skillet),
        ("BasketBlock", K::Basket),
        ("CuttingBoardBlock", K::Board),
        ("RiceBaleBlock", K::RiceBale),
        ("StrawBaleBlock", K::StrawBale),
        ("RopeBlock", K::Rope),
        ("SafetyNetBlock", K::Net),
        ("RopeFenceBlock", K::Fence),
        ("RopeFenceGateBlock", K::Gate),
        ("CabinetBlock", K::Cabinet),
        ("CanvasRugBlock", K::Rug),
        ("TatamiBlock", K::Tatami),
        ("TatamiMatBlock", K::Mat),
        ("TatamiHalfMatBlock", K::HalfMat),
        ("StandingCanvasSignBlock", K::Sign),
        ("WallCanvasSignBlock", K::Sign),
        ("CeilingHangingCanvasSignBlock", K::Sign),
        ("WallHangingCanvasSignBlock", K::Sign),
        ("MushroomColonyBlock", K::Colony),
        ("OrganicCompostBlock", K::Compost),
        ("RichSoilFarmlandBlock", K::Farmland),
        ("RichSoilBlock", K::RichSoil),
        ("PieBlock", K::Pie),
        ("SandyShrubBlock", K::Shrub),
        ("WildCropBlock", K::Wild),
        ("WildRiceBlock", K::WildRice),
        ("CabbageBlock", K::Crop),
        ("OnionBlock", K::Crop),
        ("BuddingTomatoBlock", K::Budding),
        ("TomatoBlock", K::Tomato),
        ("RiceBlock", K::Rice),
        ("RicePaniclesBlock", K::Panicles),
        ("FeastBlock", K::Feast),
    ];
    CLASSES.iter().find(|c| row.is(c.0)).map_or(K::None, |c| c.1)
}

static BY_NAME: LazyLock<HashMap<&'static str, K>> = LazyLock::new(|| TABLE.blocks.iter().map(|r| (r.name.as_str(), kind_of(r))).collect());

/// 按方块下标。
static KINDS: LazyLock<Vec<K>> = LazyLock::new(|| reg().blocks.iter().map(|b| b.name.strip_prefix(NS).and_then(|n| BY_NAME.get(n).copied()).unwrap_or(K::None)).collect());

pub fn kind(id: BlockId) -> K {
    KINDS[reg().state(id).block as usize]
}

/// 引擎当成那种原版方块的：规则由引擎做，这里只改不一样的。
fn engine_class(k: K) -> bool {
    matches!(k, K::None | K::Crop | K::Gate | K::Farmland | K::StrawBale | K::Sign)
}

struct Piece {
    row: &'static Row,
    k: K,
    menus: Menus,
}

fn boxes(i: u16) -> Vec<Box6> {
    TABLE.shapes[i as usize].clone()
}

fn sturdy_below(v: &BlockView, p: IVec3, how: Support) -> bool {
    v.is_face_sturdy(p + vec(DOWN), UP, how)
}

/// StoveBlock.stepOn：点着的灶面烫脚。
fn burn() -> Cause {
    let ty = DamageType {
        id: "farmersdelight:stove_burn".into(),
        message_id: "farmersdelight.stove".into(),
        exhaustion: 0.1,
        scaling: Scaling::ByMob,
        sound: "entity.player.hurt_on_fire",
        intentional: false,
        tags: vec!["is_fire", "no_knockback", "burn_from_stepping", "panic_environmental_causes"],
    };
    Cause::Typed(Typed { ty: intern_damage_type(ty), by: By::Nobody })
}

/// 从 `fall` 格高落到底时往下的速度（每刻 v = (v + 0.08) × 0.98）。
fn landing(fall: f64) -> f64 {
    let (mut v, mut y) = (0.0, 0.0);
    while y < fall && v < 3.9 {
        v = (v + 0.08) * 0.98;
        y += v;
    }
    v
}

/// 告示牌默认是白字的几种帆布。
const DARK: [&str; 7] = ["gray", "purple", "blue", "brown", "green", "red", "black"];

impl BlockBehaviour for Piece {
    fn overrides(&self) -> u32 {
        match self.k {
            K::Farmland => over::PLACEMENT | over::RANDOM_TICK | over::TICK | over::UPDATE_SHAPE | over::NEIGHBOR_CHANGED | over::FALL_ON | over::CAN_SURVIVE,
            _ => 0,
        }
    }

    fn door_set(&self) -> Option<DoorSet> {
        (self.k == K::Gate).then_some(DoorSet { open: "farmersdelight:block.rope_fence_gate.open", close: "farmersdelight:block.rope_fence_gate.close", by_hand: true })
    }

    fn sign_style(&self) -> Option<SignStyle> {
        if self.k != K::Sign {
            return None;
        }
        let n = self.row.name.as_str();
        let dye = ["_wall_hanging_canvas_sign", "_hanging_canvas_sign", "_canvas_wall_sign", "_canvas_sign"].iter().find_map(|e| n.strip_suffix(e));
        let art = dye.map_or_else(|| format!("{NS}canvas"), |d| format!("{NS}{d}_canvas"));
        let first = if dye.is_some_and(|d| DARK.contains(&d)) { 0 } else { 15 };
        let back = if n.contains("hanging") { first } else { 15 };
        Some(SignStyle { background: Identifier::parse(&art).expect("自己的名字"), dim: 0.6, hanging_scale: 0.0125, drop: 1.0, color: [first, back] })
    }

    fn use_item_on(&self, c: &mut BlockCtx, _: Slot, id: BlockId, p: IVec3, _: &Player, _: Hit) -> InteractionResult {
        match self.k {
            K::Stove => kitchen::use_stove(c, p, id),
            K::Pot => kitchen::use_pot(c, p, id, &self.menus),
            K::Skillet => kitchen::use_skillet(c, p, id),
            K::Board => kitchen::use_board(c, p, id),
            K::Rope => ropes::use_rope(c, p),
            K::Colony => plants::cut_colony(c, p, id),
            K::Tomato => plants::pick_tomatoes(c, p, id),
            K::Pie => feasts::use_pie(c, p, id),
            K::Feast => feasts::take_serving(c, p, id, &Feast { serving: feasts::serving, leftovers: self.row.name != "stuffed_pumpkin_block" }),
            K::RichSoil => plants::till(c, p),
            _ => InteractionResult::TryEmptyHand,
        }
    }

    fn use_without_item(&self, c: &mut BlockCtx, _: BlockId, p: IVec3, _: &Player, _: Hit) -> InteractionResult {
        if !matches!(self.k, K::Basket | K::Cabinet) {
            return InteractionResult::Pass;
        }
        c.open_container(p);
        InteractionResult::Success
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let (id, p, look, v) = (c.default, c.pos, c.horizontal_direction(), &c.view);
        let front = opposite(look);
        let below = v.get(p + vec(DOWN));
        let id = match self.k {
            K::Stove => withb(face(id, front), "lit", true),
            K::Pot => with(face(id, front), "support", if c.clicked_face() == DOWN { "handle" } else { kitchen::pot_support(below) }),
            K::Skillet => withb(face(id, look), "support", kitchen::tray(below)),
            K::Basket => face(id, opposite(c.nearest_looking_direction())),
            K::Board | K::Cabinet | K::Feast | K::HalfMat => face(id, front),
            K::Pie => face(id, look),
            K::RiceBale => face(id, c.clicked_face()),
            K::Rope => ropes::rope_state(v, id, p, horizontal(c.clicked_face())),
            K::Fence => ropes::fence_state(v, id, p),
            K::Tatami => ropes::tatami_placement(c),
            K::Mat => {
                let q = p + vec(look);
                if !reg().state(v.get(q)).flag(modapi::building::world::blocks::flag::REPLACEABLE) || v.get(q + vec(DOWN)) == AIR {
                    return None;
                }
                face(id, look)
            }
            // MushroomColonyItem：放下就是长满的
            K::Colony => set_num(id, "age", 3),
            K::Rice if !plants::source(v.get(p)) => return None,
            K::WildRice if !plants::source(v.get(p)) || p.y >= v.max_y() || v.get(p + vec(UP)) != AIR => return None,
            K::Farmland if !plants::farmland_stays(v, p) => return Some(base("rich_soil")),
            K::Farmland => return Some(id),
            _ => id,
        };
        Some(if reg().get(id, "waterlogged").is_some() { withb(id, "waterlogged", plants::source(v.get(p))) } else { id })
    }

    fn set_placed_by(&self, c: &mut BlockCtx, p: IVec3, id: BlockId) {
        match self.k {
            K::Tatami => {
                ropes::tatami_placed(c, p, id);
            }
            K::Mat => {
                c.set(p + vec(facing_of(id)), with(id, "part", "head"));
            }
            K::WildRice => {
                c.set(p + vec(UP), withb(with(id, "half", "upper"), "waterlogged", false));
            }
            _ => {}
        }
    }

    fn can_survive(&self, v: &BlockView, id: BlockId, p: IVec3) -> bool {
        match self.k {
            K::Budding => plants::budding_stays(v, p),
            K::Tomato => plants::tomato_stays(v, p),
            K::Rice => plants::rice_stays(v, p),
            K::Panicles => plants::panicles_stay(v, p),
            K::Colony => plants::colony_stays(v, p),
            K::Wild => plants::wild_stays(v, p),
            K::Shrub => plants::shrub_stays(v, p),
            K::WildRice => plants::wild_rice_stays(v, id, p),
            K::Pie | K::Feast => sturdy_below(v, p, Support::Rigid),
            K::Board => sturdy_below(v, p, Support::Rigid) || sturdy_below(v, p, Support::Center),
            K::Rug | K::Mat | K::HalfMat => v.get(p + vec(DOWN)) != AIR,
            K::Farmland => plants::farmland_stays(v, p),
            _ => true,
        }
    }

    fn update_shape(&self, v: &BlockView, id: BlockId, p: IVec3, d: usize, n: BlockId) -> BlockId {
        match self.k {
            K::Farmland => id,
            K::Rice if d == UP => withb(id, "supporting", block_name(n) == Some("rice_panicles")),
            K::Rope => ropes::rope_shape(id, d, n),
            K::Fence => ropes::fence_shape(v, id, p, d),
            K::Pot if !horizontal(d) && !reg().is(id, "support", "handle") => with(id, "support", kitchen::pot_support(v.get(p + vec(DOWN)))),
            K::Skillet if !horizontal(d) => withb(id, "support", kitchen::tray(v.get(p + vec(DOWN)))),
            K::Tatami => ropes::tatami_shape(id, d, n),
            K::WildRice => plants::wild_rice_shape(v, id, p, d, n),
            K::Mat if d == ropes::mat_other(id) && !ropes::is_mat_half(n, id) => AIR,
            // 番茄等一刻再掉，好把绳子留下（`tick`）
            K::Tomato => id,
            _ if d == DOWN && !self.can_survive(v, id, p) => AIR,
            _ => id,
        }
    }

    fn neighbor_changed(&self, c: &mut BlockCtx, id: BlockId, p: IVec3, _: IVec3) {
        match self.k {
            K::Farmland | K::Tomato if !c.view().can_survive(id, p) => c.schedule(p, 1),
            K::Basket => {
                let enabled = !c.has_neighbor_signal(p);
                if enabled != on(id, "enabled") {
                    c.set(p, withb(id, "enabled", enabled));
                }
            }
            _ => {}
        }
    }

    fn tick(&self, c: &mut BlockCtx, id: BlockId, p: IVec3) {
        match self.k {
            K::Farmland if !c.view().can_survive(id, p) => {
                c.set(p, base("rich_soil"));
            }
            K::Tomato => plants::tomato_falls(c, p, id),
            _ => {}
        }
    }

    fn player_will_destroy(&self, c: &mut BlockCtx, id: BlockId, p: IVec3, creative: bool) {
        // 创造模式拆一半：另一半不掉东西
        let other = match self.k {
            K::Mat if creative && reg().is(id, "part", "foot") => p + vec(facing_of(id)),
            K::WildRice if creative && half(id, "upper") => p + vec(DOWN),
            _ => return,
        };
        if reg().same_block(c.get(other), id) {
            c.destroy_block(other, false);
        }
    }

    /// HangingTomatoBlock：拆掉绳子上的番茄，绳子还在。
    fn affect_neighbors_after_removal(&self, c: &mut BlockCtx, id: BlockId, p: IVec3) {
        if self.k == K::Tomato && self.row.name == "tomatoes_on_rope" && c.get(p) == AIR {
            let rope = plants::rope(&c.view(), p);
            c.set(p, rope);
        }
        let _ = id;
    }

    fn fall_on(&self, _: &mut BlockCtx, _: BlockId, _: IVec3, _: f64) {}

    fn step_on(&self, e: &mut dyn InsideEntity, id: BlockId, p: IVec3) {
        if self.k != K::Stove || !on(id, "lit") || e.is_stepping_carefully() {
            return;
        }
        let top = p.as_dvec3() + DVec3::Y;
        let hot = Aabb::new(top + DVec3::new(3.0 / 16.0, 0.0, 3.0 / 16.0), top + DVec3::new(13.0 / 16.0, 1.0 / 16.0, 13.0 / 16.0));
        if e.bounding_box().intersects(&hot) {
            e.hurt(burn(), 1.0);
        }
    }

    /// SafetyNetBlock：往上弹回六成。
    fn bounce(&self, _: BlockId, fall: f64) -> Option<Spring> {
        (self.k == K::Net).then(|| Spring { power: landing(fall) * 0.6, sideways: 1.0, sound: ("block.wool.step", 0.0, 1.0, 0.0), particle: None })
    }

    fn fall_damage(&self, _: BlockId) -> f64 {
        match self.k {
            K::Net => 0.0,
            K::StrawBale => 0.2,
            _ => 1.0,
        }
    }

    fn animate_tick(&self, a: &mut Animate, id: BlockId, p: IVec3) {
        let vanilla = |n: &str| Identifier::parse(n).expect("写死的名字");
        match self.k {
            K::Stove if on(id, "lit") => {
                let at = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                if a.random_float() < 0.1 {
                    a.play_local_sound(vanilla("farmersdelight:block.stove.crackle"), at, 1.0, 1.0);
                }
                let f = vec(facing_of(id)).as_dvec3();
                let side = a.random_float() as f64 * 0.6 - 0.3;
                let o = f * 0.52 + DVec3::new(f.z.abs(), 0.0, f.x.abs()) * side + DVec3::Y * (a.random_float() as f64 * 6.0 / 16.0);
                for n in ["minecraft:smoke", "minecraft:flame"] {
                    a.add_particle(vanilla(n), at + o, DVec3::ZERO);
                }
            }
            K::Compost if a.random_float() < 0.1 => {
                let at = DVec3::new(a.random_float() as f64, 1.1, a.random_float() as f64);
                a.add_particle(vanilla("minecraft:mycelium"), p.as_dvec3() + at, DVec3::ZERO);
            }
            _ => {}
        }
    }

    fn animates(&self) -> bool {
        matches!(self.k, K::Stove | K::Compost)
    }

    fn is_valid_bonemeal_target(&self, v: &BlockView, p: IVec3, id: BlockId) -> bool {
        match self.k {
            K::Budding | K::Wild | K::Shrub | K::WildRice => true,
            K::Tomato => plants::tomato_can_grow(&|q| v.get(q), p, id),
            K::Rice => plants::rice_can_grow(v, p),
            K::Panicles | K::Colony => num(id, "age") < 3,
            _ => false,
        }
    }

    fn perform_bonemeal(&self, c: &mut BlockCtx, p: IVec3, id: BlockId) {
        let e = c.edits();
        match self.k {
            K::Budding => plants::budding_meal(e, p, id),
            K::Tomato => plants::tomato_meal(e, p, id),
            K::Rice => plants::rice_meal(e, p, id),
            K::Panicles => plants::panicles_meal(e, p, id),
            K::Colony => plants::colony_meal(e, p, id),
            K::Wild => plants::wild_meal(e, p, id),
            K::WildRice => plants::wild_rice_meal(e, p),
            _ => plants::shrub_meal(e, p, id),
        }
    }

    fn random_tick(&self, c: &mut BlockCtx, id: BlockId, p: IVec3) {
        match self.k {
            K::RichSoil => return plants::rich_soil_tick(c, p),
            K::Farmland => return plants::farmland_tick(c, p, id),
            _ => {}
        }
        let e = c.edits();
        match self.k {
            K::Budding => plants::budding_tick(e, p, id),
            K::Tomato => plants::tomato_tick(e, p, id),
            K::Rice => plants::rice_tick(e, p, id),
            K::Panicles => plants::panicles_tick(e, p, id),
            K::Colony => plants::colony_tick(e, p, id),
            K::Compost => plants::compost_tick(e, p, id),
            _ => {}
        }
    }

    fn has_analog_output_signal(&self, _: &StateView) -> bool {
        matches!(self.k, K::Pot | K::Basket | K::Cabinet | K::Board | K::Compost | K::Pie | K::Feast)
    }

    fn get_analog_output_signal(&self, c: &ComparatorCtx, id: BlockId, p: IVec3, _: usize) -> u8 {
        match self.k {
            K::Compost => 8 - num(id, "composting") as u8,
            K::Pie => 4 - num(id, "bites") as u8,
            K::Feast => num(id, "servings") as u8,
            K::Board => if c.items(p).first().is_some_and(|s| s.is_some()) { 15 } else { 0 },
            _ => c.signal_from_container(p),
        }
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        boxes(self.row.state(s)[1])
    }

    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        boxes(self.row.state(s)[0])
    }

    fn get_light_emission(&self, s: &StateView) -> Option<u8> {
        Some(self.row.state(s)[2] as u8)
    }

    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        if self.k == K::Rice || s.get("waterlogged") == Some("true") { FluidState::Water } else { FluidState::Empty }
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turn_state(state, rotation.quarters())
    }
}

fn props(row: &'static Row, k: K) -> BlockProps {
    let p = row.block_props();
    let p = match k {
        K::Farmland => p.random_ticks(),
        K::RiceBale | K::StrawBale => p.flammable(60, 20),
        K::Wild | K::WildRice | K::Shrub => p.flammable(60, 100),
        _ => p,
    };
    if engine_class(k) { p.engine_class(row.chain()) } else { p.extends(row.chain()) }
}

/// 厨锅给漏斗和管道的那几格：上面放原料，侧面放碗、拿做好的。
struct PotSide {
    top: bool,
}

impl PotSide {
    fn takes(&self, i: usize) -> bool {
        if self.top { i < 6 } else { i == 7 }
    }

    fn gives(&self, i: usize) -> bool {
        if self.top { i < 6 } else { i == 8 }
    }
}

impl ItemHandler for PotSide {
    fn size(&self, _: &HandlerView) -> usize {
        9
    }

    fn get(&self, c: &HandlerView, i: usize) -> Slot {
        c.items().get(i).cloned().flatten()
    }

    fn capacity(&self, _: &HandlerView, _: usize, stack: Option<&Stack>) -> u32 {
        stack.map_or(64, |s| s.max() as u32)
    }

    fn is_valid(&self, _: &HandlerView, i: usize, _: &Stack) -> bool {
        self.takes(i)
    }

    fn insert(&self, c: &mut HandlerCtx, i: usize, stack: &Stack, amount: u32) -> u32 {
        let cur = self.get(&c.view(), i);
        if !self.takes(i) || cur.clone().is_some_and(|s| !s.same(stack)) {
            return 0;
        }
        let have = cur.map_or(0, |s| s.count as u32);
        let n = amount.min((stack.max() as u32).saturating_sub(have));
        let pos = c.pos;
        if n == 0 || !c.level().set_item(pos, i, stack.with((have + n) as u8)) { 0 } else { n }
    }

    fn extract(&self, c: &mut HandlerCtx, i: usize, stack: &Stack, amount: u32) -> u32 {
        let Some(cur) = self.get(&c.view(), i).filter(|s| self.gives(i) && s.same(stack)) else { return 0 };
        let n = amount.min(cur.count as u32);
        let pos = c.pos;
        if n == 0 || !c.level().set_item(pos, i, cur.with(cur.count - n as u8)) { 0 } else { n }
    }
}

fn pot_side(_: BlockId, side: Option<usize>) -> Option<&'static dyn ItemHandler> {
    Some(if side.is_none_or(|d| d == UP) { &PotSide { top: true } } else { &PotSide { top: false } })
}

/// 橱柜门开、关：正面响一声。
fn swing(c: &mut BlockCtx, p: IVec3, open: bool) {
    let id = c.get(p);
    if kind(id) != K::Cabinet {
        return;
    }
    let at = p.as_dvec3() + 0.5 + vec(facing_of(id)).as_dvec3() * 0.5;
    let pitch = c.random_float() * 0.1 + 0.9;
    c.sound_at(at, if open { "farmersdelight:block.cabinet.open" } else { "farmersdelight:block.cabinet.close" }, 0.5, pitch);
    c.set(p, withb(id, "open", open));
}

/// 登记全部方块：(名字, 键)。
pub fn register(r: &mut Registrar, menus: Menus) -> Vec<(&'static str, BlockKey)> {
    let list: Vec<_> = TABLE
        .blocks
        .iter()
        .map(|row| {
            let k = kind_of(row);
            (row.name.as_str(), k, r.block(&row.name, props(row, k), Piece { row, k, menus }))
        })
        .collect();
    let of = |k: K| list.iter().filter(|b| b.1 == k).map(|b| b.2).collect::<Vec<_>>();
    r.block_entity("stove", BlockEntityType::new(of(K::Stove), 9, "").not_container().synced().data::<Stove>().ticker(kitchen::tick_stove));
    r.block_entity(
        "cooking_pot",
        BlockEntityType::new(of(K::Pot), 9, "container.farmersdelight.cooking_pot").not_container().copies_name().synced().data::<Pot>().ticker(kitchen::tick_pot),
    );
    r.item_handler_block_entity(&format!("{NS}cooking_pot"), pot_side);
    r.block_entity("skillet", BlockEntityType::new(of(K::Skillet), 9, "").not_container().synced().data::<Skillet>().ticker(kitchen::tick_skillet));
    r.block_entity("cutting_board", BlockEntityType::new(of(K::Board), 9, "").not_container().synced().data::<Board>());
    r.item_handler_block_entity(&format!("{NS}cutting_board"), |_, _| Some(&OnBoard));
    r.block_entity("basket", BlockEntityType::new(of(K::Basket), 27, "container.farmersdelight.basket").copies_name().data::<Basket>().ticker(kitchen::tick_basket));
    r.block_entity(
        "cabinet",
        BlockEntityType::new(of(K::Cabinet), 27, "container.farmersdelight.cabinet").copies_name().opened(|c, p| swing(c, p, true)).closed(|c, p| swing(c, p, false)),
    );

    r.on::<BlockDrops>(Prio::First, |ev, ctx| extra_drops(ev, &mut || ctx.random() as f64));
    r.on::<MobDrops>(Prio::First, |ev, ctx| scavenge(ev, &mut || ctx.random() as f64));
    list.into_iter().map(|(n, _, b)| (n, b)).collect()
}

/// 砧板：漏斗能往上放一叠、拿走。
struct OnBoard;

impl ItemHandler for OnBoard {
    fn size(&self, _: &HandlerView) -> usize {
        1
    }

    fn get(&self, c: &HandlerView, i: usize) -> Slot {
        c.items().get(i).cloned().flatten().filter(|_| i == 0)
    }

    fn capacity(&self, _: &HandlerView, _: usize, stack: Option<&Stack>) -> u32 {
        stack.map_or(64, |s| s.max() as u32)
    }

    fn is_valid(&self, _: &HandlerView, i: usize, _: &Stack) -> bool {
        i == 0
    }

    fn insert(&self, c: &mut HandlerCtx, i: usize, stack: &Stack, amount: u32) -> u32 {
        let cur = self.get(&c.view(), i);
        if i != 0 || cur.clone().is_some_and(|s| !s.same(stack)) {
            return 0;
        }
        let have = cur.map_or(0, |s| s.count as u32);
        let n = amount.min((stack.max() as u32).saturating_sub(have));
        let pos = c.pos;
        if n == 0 || !c.level().set_item(pos, i, stack.with((have + n) as u8)) { 0 } else { n }
    }

    fn extract(&self, c: &mut HandlerCtx, i: usize, stack: &Stack, amount: u32) -> u32 {
        let Some(cur) = self.get(&c.view(), i).filter(|s| s.same(stack)) else { return 0 };
        let n = amount.min(cur.count as u32);
        let pos = c.pos;
        if n == 0 || !c.level().set_item(pos, i, cur.with(cur.count - n as u8)) { 0 } else { n }
    }
}

/// 拿刀宰的（loot_modifiers/scavenging_*）：牛多一块皮、鸡多一根毛、猪一半机会掉火腿。别的几种（兔子、马、蜘蛛……）游戏里还没有。
fn scavenge(ev: &mut MobDrops, random: &mut dyn FnMut() -> f64) {
    if !knife(ev.near.filter(|_| ev.by_player).and_then(|w| Stack::named(w.held?, 1))) {
        return;
    }
    ev.drops.extend(match ev.kind {
        Kind::Cow => Stack::named("leather", 1),
        Kind::Chicken => Stack::named("feather", 1),
        Kind::Pig if random() < 0.5 => st("ham", 1),
        _ => None,
    });
}

/// 掉落修改（loot_modifiers）：刀割草、熟小麦、熟稻穗、沙地灌木出稻草；刀拆蛋糕、派按剩下的掉切块；平底锅还是那一口。
fn extra_drops(ev: &mut BlockDrops, random: &mut dyn FnMut() -> f64) {
    let id = ev.state;
    if kind(id) == K::Skillet {
        let worn = ev.block_entity.get::<Skillet>().map_or(0, |s| s.damage);
        ev.drops.iter_mut().filter(|s| s.name() == "farmersdelight:skillet").for_each(|s| s.damage = worn);
        return;
    }
    if !knife(ev.actor.and_then(|a| a.held.clone())) {
        return;
    }
    let straw = match reg().block(id).name {
        "short_grass" | "tall_grass" => random() < 0.2,
        "farmersdelight:sandy_shrub" => random() < 0.3,
        "wheat" => num(id, "age") == 7,
        "farmersdelight:rice_panicles" => num(id, "age") == 3,
        "cake" => {
            ev.drops.extend(st("cake_slice", 7 - num(id, "bites") as u8));
            false
        }
        _ if kind(id) == K::Pie => {
            ev.drops.extend(feasts::slice(id).and_then(|s| s.with(4 - num(id, "bites") as u8)));
            false
        }
        _ => false,
    };
    if straw {
        ev.drops.extend(st("straw", 1));
    }
}
