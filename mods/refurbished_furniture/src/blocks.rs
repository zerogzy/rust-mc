//! 登记方块和方块实体；右键、每刻、放下去、拆掉时各找谁。


use modapi::dir::*;
use modapi::{
    BlockBehaviour, BlockCtx, BlockDrops, BlockEntityType, BlockId, BlockKey, BlockProps, BlockView, Box6, ComparatorCtx, DVec3, Extra, FluidState, HandlerCtx, HandlerView, Hit, IVec3, Identifier,
    InteractionResult, ItemHandler, OpenerFn, PlaceCtx, Player, Prio, Property, Push, Registrar, Rotation, Slot, SoundType, Spring, Stack, StateView, rules,
};

use crate::home::*;
use crate::menu::Menus;
use crate::net::Page;
use crate::shape::{self, slots};
use crate::table::{Row, TABLE};
use crate::{bench, kitchen, power, tv, water};

type Did = InteractionResult;

/// 蹦床起跳、弹起来冒的粒子。
#[derive(Clone, Copy)]
pub struct Puffs {
    pub jump: Identifier,
    pub land: Identifier,
}

struct Piece {
    row: &'static Row,
    k: K,
    menus: Menus,
    puffs: Puffs,
}

impl Piece {
    /// 坐下：离地多高（十六分之几），脸朝哪。
    fn sit(c: &mut BlockCtx, p: IVec3, y: f64, face: Option<usize>) -> Did {
        c.sit(p.as_dvec3() + DVec3::new(0.5, y / 16.0, 0.5), face.map(yaw));
        Did::Success
    }

    fn open(&self, c: &mut BlockCtx, p: IVec3) -> Did {
        match self.menus.of(self.k) {
            Some(m) => c.open_menu(p, m),
            None => c.open_container(p),
        }
        Did::Success
    }

    fn used(&self, c: &mut BlockCtx, p: IVec3, id: BlockId, hit: Hit, shift: bool) -> Did {
        let front = front(id);
        let look = c.player_look().map_or(0.0, |l| l.0);
        match self.k {
            K::Stool => Self::sit(c, p, 8.0, None),
            K::Sofa => Self::sit(c, p, 10.0, Some(front)),
            K::Chair => {
                let tucked = on(id, "tucked");
                if shift && shape::tuckable(c.get(p + vec(front))) {
                    c.set(p, withb(id, "tucked", !tucked));
                    let pitch = c.edits().soft();
                    c.edits().play(p.as_dvec3() + CENTER, "block.chair.slide", 1.0, pitch);
                    return Did::Success;
                }
                if tucked { Did::Success } else { Self::sit(c, p, 10.0, Some(front)) }
            }
            K::Toilet => match water::use_tank(c, p, id, hit) {
                Did::Pass if hit.point.y - p.y as f64 <= 0.6251 => Self::sit(c, p, 10.0, Some(front)),
                Did::Pass => Did::Success,
                d => d,
            },
            K::Tank => match water::use_tank(c, p, id, hit) {
                Did::Pass => Did::Success,
                d => d,
            },
            K::Drawer | K::Cupboard => {
                let any = self.row.is("CrateBlock") || self.row.is("CoolerBlock");
                if any || hit.face == front { self.open(c, p) } else { Did::Pass }
            }
            K::MailBox => {
                if on(id, "enabled") {
                    c.set(p, withb(id, "enabled", false));
                }
                self.open(c, p)
            }
            K::Workbench | K::Generator | K::Recycle | K::PostBox => self.open(c, p),
            K::Stove | K::Freezer | K::Microwave => {
                if hit.face == front { self.open(c, p) } else { Did::Pass }
            }
            K::Computer if hit.face != front => Did::Pass,
            K::Computer => {
                if on(id, "powered") {
                    self.menus.page(c, Page::Computer, p);
                }
                Did::Success
            }
            K::Dish => kitchen::use_dish(c, p, look),
            K::Jar => kitchen::use_jar(c, p),
            K::Pan => kitchen::use_pan(c, p, hit, look),
            K::Grill => kitchen::use_grill(c, p, hit, look),
            K::Toaster => kitchen::use_toaster(c, p, id, hit, shift),
            K::Board => kitchen::use_board(c, p),
            K::Fan => {
                c.set(p, withb(id, "lit", !on(id, "lit")));
                Did::Success
            }
            K::Switch => {
                let e = c.edits();
                let to = !e.peek(p).is_some_and(|h| h.enabled);
                power::flip(e, p, to);
                Did::Success
            }
            K::Doorbell => {
                if !on(id, "enabled") && c.edits().home(p).powered {
                    c.set(p, withb(id, "enabled", true));
                    c.schedule(p, 20);
                    c.edits().play(p.as_dvec3() + CENTER, "block.doorbell.chime", 1.0, 1.0);
                }
                Did::Success
            }
            K::Tv => {
                if tv::change_channel(c.edits(), p, id) { Did::Success } else { Did::Pass }
            }
            _ => Did::Pass,
        }
    }
}

impl BlockBehaviour for Piece {
    fn use_item_on(&self, c: &mut BlockCtx, _: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        self.used(c, pos, state, hit, player.crouching)
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        shape::placement(c)
    }

    fn set_placed_by(&self, c: &mut BlockCtx, pos: IVec3, state: BlockId) {
        if let Some((q, s)) = shape::rest(state, pos) {
            c.set(q, s);
        }
        // 放下来就起名；门垫画不画看物品上有没有画，在 items.rs
        match self.k {
            K::MailBox => self.menus.page(c, Page::Mailbox, pos),
            K::Doorbell => self.menus.page(c, Page::Doorbell, pos),
            _ => {}
        }
    }

    /// 创造模式拆冰箱的上半截：先悄悄去掉下半截的冷冻室，不然它跟着碎，会掉一台出来。
    fn player_will_destroy(&self, c: &mut BlockCtx, _: BlockId, pos: IVec3, creative: bool) {
        let below = pos + vec(DOWN);
        if creative && self.row.is("FridgeBlock") && !self.row.is("FreezerBlock") && class(c.get(below), "FreezerBlock") {
            c.set(below, modapi::AIR);
        }
    }

    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        shape::updated(&|q| c.get(q), state, pos, dir, neighbor)
    }

    fn on_place(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
        if node(self.k) > 0 && !modapi::reg().same_block(state, old) {
            power::touch(c.edits());
        }
        if self.k == K::Dish {
            c.schedule(pos, 2);
        }
    }

    /// 碟子和沙子一样，底下空了就掉（`PlateBlock` 继承 `FallingBlock`）。
    fn neighbor_changed(&self, c: &mut BlockCtx, _: BlockId, pos: IVec3, _: IVec3) {
        if self.k == K::Dish {
            c.schedule(pos, 2);
        }
    }

    fn tick(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        match self.k {
            K::Doorbell => {
                c.set(pos, withb(state, "enabled", false));
            }
            K::Toilet => water::flushed(c, pos),
            K::Dish => c.fall(pos),
            _ => {}
        }
    }

    fn has_analog_output_signal(&self, _: &StateView) -> bool {
        slots(self.k) > 0 || matches!(self.k, K::Switch | K::Doorbell)
    }

    fn get_analog_output_signal(&self, c: &ComparatorCtx, state: BlockId, pos: IVec3, _: usize) -> u8 {
        match self.k {
            K::Switch => on(state, "enabled") as u8,
            K::Doorbell => 15 * on(state, "enabled") as u8,
            // AbstractContainerMenu.getRedstoneSignalFromContainer；多登记的那几格不算
            k => {
                let n = slots(k);
                let full = |s: &Stack| s.count as f32 / s.max() as f32;
                let list: Vec<&Stack> = c.items(pos).iter().take(n).flatten().collect();
                (list.iter().map(|s| full(s)).sum::<f32>() / n as f32 * 14.0).floor() as u8 + !list.is_empty() as u8
            }
        }
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        shape::boxes(shape::state(self.row, s)[1])
    }

    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        shape::boxes(shape::state(self.row, s)[0])
    }

    fn get_light_emission(&self, s: &StateView) -> Option<u8> {
        Some(shape::state(self.row, s)[2] as u8)
    }

    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        if s.get("waterlogged") == Some("true") { FluidState::Water } else { FluidState::Empty }
    }

    fn is_seat(&self, _: BlockId) -> bool {
        matches!(self.k, K::Stool | K::Sofa | K::Chair | K::Toilet)
    }

    fn jump_factor(&self, state: BlockId) -> Option<Spring> {
        let sound = ("refurbished_furniture:block.trampoline.super_bounce", 1.0, 0.75, 0.1);
        (self.k == K::Trampoline).then(|| Spring { power: shape::spring_jump(state), sideways: 1.0, sound, particle: Some(self.puffs.jump) })
    }

    fn bounce(&self, state: BlockId, fall: f64) -> Option<Spring> {
        let sound = ("refurbished_furniture:block.trampoline.bounce", 1.0, 0.9, 0.2);
        (self.k == K::Trampoline).then(|| Spring { power: shape::spring_bounce(state, fall), sideways: 1.5, sound, particle: Some(self.puffs.land) })
    }

    fn fall_damage(&self, _: BlockId) -> f64 {
        if self.k == K::Trampoline { 0.0 } else { 1.0 }
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turn_state(state, rotation.quarters())
    }
}

// ---------------- 登记 ----------------

/// 声音照哪种原版方块。
fn sound(like: &str) -> SoundType {
    macro_rules! of {
        ($n:literal) => {
            SoundType {
                break_sound: concat!("block.", $n, ".break"),
                step: concat!("block.", $n, ".step"),
                place: concat!("block.", $n, ".place"),
                hit: concat!("block.", $n, ".hit"),
                volume: 1.0,
                pitch: 1.0,
            }
        };
    }
    match like {
        "oak_planks" => SoundType::WOOD,
        "cherry_planks" => SoundType::CHERRY_WOOD,
        "powered_rail" => SoundType::METAL,
        "glass" => SoundType::GLASS,
        "lantern" => of!("lantern"),
        "azalea_leaves" => of!("azalea_leaves"),
        "moss_block" => of!("moss"),
        "lodestone" => of!("lodestone"),
        "decorated_pot" => of!("decorated_pot"),
        _ => SoundType::STONE,
    }
}

fn props(row: &'static Row) -> BlockProps {
    let mut p = BlockProps::of().strength(row.hardness, row.resistance).sound(sound(&row.sound)).map_color(row.color).instrument(&row.instrument).no_occlusion();
    for (name, values) in &row.props {
        let values: Vec<&'static str> = values.iter().map(String::as_str).collect();
        p = p.prop(Property::of(name, &values));
    }
    if row.tool {
        p = p.requires_correct_tool_for_drops();
    }
    if row.lava {
        p = p.ignited_by_lava();
    }
    if row.entity {
        p = p.push_reaction(Push::Block);
    }
    if row.is("LatticeFenceGateBlock") {
        p = p.engine_class("FenceGateBlock>HorizontalDirectionalBlock>Block>BlockBehaviour");
    }
    p
}

/// 登记全部方块：(名字, 键)。
pub fn register(r: &mut Registrar, menus: Menus, puffs: Puffs) -> Vec<(&'static str, BlockKey)> {
    let list: Vec<_> = TABLE.blocks.iter().map(|row| (row.name.as_str(), r.block(&row.name, props(row), Piece { row, k: kind_of(row), menus: menus.clone(), puffs }))).collect();
    entities(r, &list);
    // 画过的门垫掉下来还带着画
    r.on::<BlockDrops>(Prio::Normal, |ev, _| {
        let Some(h) = ev.block_entity.get::<Home>().filter(|h| bench::painted(&h.image)) else { return };
        for s in ev.drops.iter_mut().filter(|s| is_own(s, "door_mat")) {
            *s = bench::mat(&h.image).and_then(|m| m.with(s.count)).unwrap_or(s.clone());
        }
    });
    list
}

/// 打开、关上家具的门：声音、样子。
fn door(c: &mut BlockCtx, p: IVec3, open: bool) {
    let id = c.get(p);
    let word = if open { "open" } else { "close" };
    let e = c.edits();
    let at = p.as_dvec3() + CENTER + vec(front(id)).as_dvec3() * 0.5;
    const NAMES: [(&str, &str); 8] = [
        ("KitchenDrawerBlock", "kitchen_drawer"),
        ("DrawerBlock", "drawer"),
        ("CoolerBlock", "cooler"),
        ("FreezerBlock", "freezer"),
        ("FridgeBlock", "fridge"),
        ("StorageCabinetBlock", "cabinet"),
        ("MicrowaveBlock", "microwave"),
        ("StoveBlock", "stove"),
    ];
    if class(id, "CrateBlock") {
        let pitch = 0.7 + 0.1 * e.float();
        e.lv.sound(p, format!("block.barrel.{word}"), 0.5, pitch);
    } else if let Some(n) = NAMES.iter().find(|n| class(id, n.0)) {
        let pitch = e.soft();
        e.play(at, &format!("block.{}.{word}", n.1), 1.0, pitch);
    }
    if modapi::reg().get(id, "open").is_some() {
        e.set(p, withb(id, "open", open));
    }
}

const OPENED: OpenerFn = |c, p| door(c, p, true);
const CLOSED: OpenerFn = |c, p| door(c, p, false);

fn tick(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let e = c.edits();
    match kind(id) {
        K::Generator => power::tick_generator(e, p, id),
        k @ (K::Freezer | K::Microwave) => kitchen::tick_processor(e, p, k),
        K::Recycle => kitchen::tick_recycle(e, p),
        K::Stove => kitchen::tick_stove(e, p, id),
        K::Grill => kitchen::tick_grill(e, p),
        K::Toaster => kitchen::tick_toaster(e, p, id),
        K::Tv => tv::tick_tv(e, p, id),
        K::Fan => tv::tick_fan(e, p, id),
        K::MailBox => bench::tick_mail(e, p, id),
        _ => {}
    }
}

/// 方块实体类型：(类型名, 类, 标题的后一半)。先写的先认。
#[rustfmt::skip]
const ENTITIES: [(&str, &str, &str); 31] = [
    ("kitchen_drawer", "KitchenDrawerBlock", "kitchen_drawer"), ("drawer", "DrawerBlock", "drawer"), ("cooler", "CoolerBlock", "cooler"), ("crate", "CrateBlock", "crate"),
    ("storage_cabinet", "StorageCabinetBlock", "storage_cabinet"), ("freezer", "FreezerBlock", "freezer"), ("fridge", "FridgeBlock", "fridge"), ("mail_box", "MailboxBlock", "mailbox"),
    ("post_box", "PostBoxBlock", "post_box"), ("plate", "PlateBlock", ""), ("storage_jar", "StorageJarBlock", ""), ("ceiling_fan", "CeilingFanBlock", ""), ("lamp", "LampBlock", ""),
    ("ceiling_light", "CeilingLightBlock", ""), ("range_hood", "RangeHoodBlock", ""), ("lightswitch", "LightswitchBlock", ""), ("doorbell", "DoorbellBlock", ""), ("door_mat", "DoorMatBlock", ""),
    ("electricity_generator", "ElectricityGeneratorBlock", "electricity_generator"), ("workbench", "WorkbenchBlock", "workbench"), ("stove", "StoveBlock", "stove"),
    ("microwave", "MicrowaveBlock", "microwave"), ("toaster", "ToasterBlock", ""), ("frying_pan", "FryingPanBlock", ""), ("grill", "GrillBlock", ""), ("cutting_board", "CuttingBoardBlock", ""),
    ("recycle_bin", "RecycleBinBlock", "recycle_bin"), ("television", "TelevisionBlock", ""), ("computer", "ComputerBlock", ""), ("toilet", "ToiletBlock", ""), ("sink", "", ""),
];

fn title(name: &str) -> &'static str {
    let t = format!("container.refurbished_furniture.{name}");
    // 登记时每种一次
    if name.is_empty() { "" } else { Box::leak(t.into_boxed_str()) }
}

fn entities(r: &mut Registrar, list: &[(&'static str, BlockKey)]) {
    let of = |row: &Row| ENTITIES.iter().position(|e| if e.1.is_empty() { kind_of(row) == K::Tank } else { row.is(e.1) });
    for (i, &(name, _, t)) in ENTITIES.iter().enumerate() {
        let rows: Vec<(&Row, BlockKey)> = TABLE.blocks.iter().zip(list).filter(|(row, _)| row.entity && of(row) == Some(i)).map(|(row, b)| (row, b.1)).collect();
        let Some(k) = rows.first().map(|r| kind_of(r.0)) else { continue };
        let n = slots(k);
        let mut ty = BlockEntityType::new(rows.iter().map(|r| r.1).collect(), n.max(1).next_multiple_of(9) as u8, title(t)).pre_remove_side_effects(|c, p, id| bench::removed(c.edits(), p, id));
        // 只有门的那几种没有自己的数据
        if !matches!(k, K::Drawer | K::Cupboard) {
            ty = match (node(k), k) {
                (_, K::MailBox) => ty.data_from(|| Extra::new(fresh(K::MailBox))),
                (SOURCE, _) => ty.data_from(|| Extra::new(fresh(K::Generator))),
                (SWITCH, _) => ty.data_from(|| Extra::new(fresh(K::Switch))),
                (0, _) => ty.data::<Home>(),
                _ => ty.data_from(|| Extra::new(fresh(K::Light))),
            };
            // 看得见里面东西的
            ty = if matches!(k, K::Dish | K::Jar | K::Toaster | K::Pan | K::Grill | K::Board) { ty.synced() } else { ty.synced_data() };
        }
        if !matches!(k, K::Drawer | K::Cupboard | K::MailBox) {
            ty = ty.not_container();
        }
        if n > 0 && rows.iter().any(|r| r.0.props.iter().any(|p| p.0 == "open")) {
            ty = ty.opened(OPENED).closed(CLOSED);
        }
        if !t.is_empty() || k == K::Doorbell {
            ty = ty.copies_name();
        }
        if matches!(k, K::Generator | K::Freezer | K::Microwave | K::Recycle | K::Stove | K::Grill | K::Toaster | K::Tv | K::Fan | K::MailBox) {
            ty = ty.ticker(tick);
        }
        r.block_entity(name, ty);
        r.item_handler_block_entity(&format!("{NS}{name}"), shelf);
    }
}

/// 漏斗够得到的几格。
struct Shelf {
    k: K,
    from: usize,
    n: usize,
}

impl ItemHandler for Shelf {
    fn size(&self, _: &HandlerView) -> usize {
        self.n
    }

    fn get(&self, c: &HandlerView, index: usize) -> Slot {
        c.items().get(self.from + index).cloned().flatten().filter(|_| index < self.n)
    }

    fn capacity(&self, _: &HandlerView, _: usize, stack: Option<&Stack>) -> u32 {
        if self.k == K::Jar { 1 } else { stack.map_or(64, |s| s.max() as u32) }
    }

    fn is_valid(&self, c: &HandlerView, _: usize, stack: &Stack) -> bool {
        match self.k {
            K::Jar => c.items().first().is_none_or(|f| f.clone().is_none_or(|f| f.same(stack))),
            k => may_place(k, self.from, stack),
        }
    }

    fn insert(&self, c: &mut HandlerCtx, index: usize, stack: &Stack, amount: u32) -> u32 {
        let v = c.view();
        if index >= self.n || !self.is_valid(&v, index, stack) {
            return 0;
        }
        let cur = self.get(&v, index);
        if cur.clone().is_some_and(|s| !s.same(stack)) {
            return 0;
        }
        let have = cur.map_or(0, |s| s.count as u32);
        let n = amount.min(self.capacity(&v, index, Some(stack)).saturating_sub(have));
        let pos = c.pos;
        if n == 0 || !c.level().set_item(pos, self.from + index, stack.with((have + n) as u8)) {
            return 0;
        }
        n
    }

    fn extract(&self, c: &mut HandlerCtx, index: usize, stack: &Stack, amount: u32) -> u32 {
        let Some(cur) = self.get(&c.view(), index).filter(|s| s.same(stack)) else { return 0 };
        let n = amount.min(cur.count as u32);
        let pos = c.pos;
        if n == 0 || !c.level().set_item(pos, self.from + index, cur.with(cur.count - n as u8)) {
            return 0;
        }
        n
    }
}

/// 第 `i` 格收不收（`Slot.mayPlace`）。
pub fn may_place(k: K, i: usize, s: &Stack) -> bool {
    match k {
        K::Generator => rules().fuel(s.id) > 0,
        K::Freezer | K::Microwave => i == 0,
        K::Stove => i < 3,
        K::PostBox => !is_own(s, "package"),
        _ => true,
    }
}

fn shelf(state: BlockId, side: Option<usize>) -> Option<&'static dyn ItemHandler> {
    let below = side == Some(DOWN);
    Some(match kind(state) {
        K::Freezer if below => &Shelf { k: K::Freezer, from: 1, n: 1 },
        K::Freezer => &Shelf { k: K::Freezer, from: 0, n: 1 },
        K::Microwave if below => &Shelf { k: K::Microwave, from: 1, n: 1 },
        K::Microwave => &Shelf { k: K::Microwave, from: 0, n: 1 },
        K::Stove if below => &Shelf { k: K::Stove, from: 3, n: 3 },
        K::Stove => &Shelf { k: K::Stove, from: 0, n: 3 },
        K::PostBox if !below => &Shelf { k: K::PostBox, from: 0, n: 6 },
        K::Generator => &Shelf { k: K::Generator, from: 0, n: 1 },
        K::Recycle => &Shelf { k: K::Recycle, from: 0, n: 3 },
        K::Workbench => &Shelf { k: K::Workbench, from: 0, n: 12 },
        K::Jar => &Shelf { k: K::Jar, from: 0, n: 18 },
        _ => return None,
    })
}
