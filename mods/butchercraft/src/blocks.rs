//! 登记方块和方块实体；放下去、右键、拆掉时各找谁。

use modapi::dir::*;
use modapi::{
    AIR, BlockBehaviour, BlockCtx, BlockEntityType, BlockId, BlockKey, BlockProps, BlockView, Box6, FluidState, Hit, IVec3, InteractionResult, PlaceCtx, Player, Property, Push, Registrar, Rotation, Slot, SoundType,
    StateView, reg,
};
use std::sync::LazyLock;

use crate::grinder::{self, Mill};
use crate::station::{self, Station};
use crate::table::{NS, Row, TABLE};

/// 有自己行为的几类方块。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum K {
    None,
    Hook,
    /// 屠宰台。
    Table,
    Grinder,
    Hide,
    Taxidermy,
    Head,
}

fn kind_of(row: &Row) -> K {
    const CLASSES: [(&str, K); 7] = [
        ("MeatHookBlock", K::Hook),
        ("ButcherBlockBlock", K::Table),
        ("GrinderBlock", K::Grinder),
        ("HideBlock", K::Hide),
        ("TaxidermyBlock", K::Taxidermy),
        ("AnimalHeadBlock", K::Head),
        ("AnimalWallHeadBlock", K::Head),
    ];
    CLASSES.iter().find(|c| row.is(c.0)).map_or(K::None, |c| c.1)
}

/// 按方块下标。
static KINDS: LazyLock<Vec<K>> = LazyLock::new(|| {
    let find = |name: &str| TABLE.blocks.iter().find(|r| Some(r.name.as_str()) == name.strip_prefix(NS));
    reg().blocks.iter().map(|b| find(b.name).map_or(K::None, kind_of)).collect()
});

pub fn kind(id: BlockId) -> K {
    KINDS[reg().state(id).block as usize]
}

struct Piece {
    row: &'static Row,
    k: K,
}

impl Piece {
    fn state(&self, s: &StateView) -> [u16; 4] {
        let i = self.row.props.iter().fold(0, |i, (name, values)| i * values.len() + s.get(name).and_then(|v| values.iter().position(|x| x == v)).unwrap_or(0));
        self.row.states[if self.row.states.len() == 1 { 0 } else { i }]
    }
}

fn boxes(i: u16) -> Vec<Box6> {
    TABLE.shapes[i as usize].clone()
}

impl BlockBehaviour for Piece {
    fn use_item_on(&self, c: &mut BlockCtx, _: Slot, state: BlockId, pos: IVec3, player: &Player, _: Hit) -> InteractionResult {
        match self.k {
            K::Hook | K::Table => station::used(c, pos, state, player.crouching),
            K::Grinder => grinder::used(c, pos, state, player.crouching),
            _ => InteractionResult::TryEmptyHand,
        }
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let look = from_yaw(c.yaw);
        let id = match self.k {
            // 屠宰台朝着玩家看的方向，不是反过来
            K::Table => look,
            K::Grinder => ccw(look),
            K::Hook | K::Taxidermy => opposite(look),
            // canSurvive：底下不是空气
            K::Hide if c.view.get(c.pos + vec(DOWN)) == AIR => return None,
            K::Hide => opposite(look),
            K::Head | K::None => return Some(c.default),
        };
        let id = reg().with(c.default, "facing", DIR_NAMES[id]);
        let wet = reg().state(c.view.get(c.pos)).fluid == FluidState::Water.bits();
        Some(if reg().get(id, "waterlogged").is_some() { reg().with(id, "waterlogged", if wet { "true" } else { "false" }) } else { id })
    }

    fn update_shape(&self, _: &BlockView, state: BlockId, _: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        if self.k == K::Hide && dir == DOWN && neighbor == AIR { AIR } else { state }
    }

    fn neighbor_changed(&self, c: &mut BlockCtx, _: BlockId, pos: IVec3, _: IVec3) {
        if matches!(self.k, K::Hook | K::Table) {
            station::neighbor(c, pos);
        }
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        boxes(self.state(s)[1])
    }

    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        boxes(self.state(s)[0])
    }

    fn get_light_emission(&self, s: &StateView) -> Option<u8> {
        Some(self.state(s)[2] as u8)
    }

    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        if s.get("waterlogged") == Some("true") { FluidState::Water } else { FluidState::Empty }
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turn_state(state, rotation.quarters())
    }
}

fn props(row: &'static Row) -> BlockProps {
    let slime = SoundType { break_sound: "block.slime_block.break", step: "block.slime_block.step", place: "block.slime_block.place", hit: "block.slime_block.hit", volume: 1.0, pitch: 1.0 };
    let sound = match row.sound.as_str() {
        "slime_block" => slime,
        "white_wool" => SoundType::WOOL,
        "oak_planks" => SoundType::WOOD,
        _ => SoundType::STONE,
    };
    let mut p = BlockProps::of().strength(row.hardness, row.resistance).sound(sound).map_color(row.color).instrument(&row.instrument);
    for (name, values) in &row.props {
        let values: Vec<&'static str> = values.iter().map(String::as_str).collect();
        p = p.prop(Property::of(name, &values));
    }
    if row.states[0][3] == 0 {
        p = p.no_occlusion();
    }
    if row.tool {
        p = p.requires_correct_tool_for_drops();
    }
    if row.lava {
        p = p.ignited_by_lava();
    }
    if row.fire {
        p = p.flammable(5, 20);
    }
    // 楼梯、门、柱子、头颅这些就是原版的类：怎么放、怎么接、怎么开都照引擎里那个类
    if !matches!(row.vanilla[0].as_str(), "Block" | "HorizontalDirectionalBlock") {
        p = p.engine_class(Box::leak(row.vanilla.join(">").into_boxed_str()));
    }
    if matches!(kind_of(row), K::Hook | K::Table | K::Grinder) {
        p = p.push_reaction(Push::Block);
    }
    p
}

/// 登记全部方块：(名字, 键)。
pub fn register(r: &mut Registrar) -> Vec<(&'static str, BlockKey)> {
    let list: Vec<_> = TABLE.blocks.iter().map(|row| (row.name.as_str(), kind_of(row), r.block(&row.name, props(row), Piece { row, k: kind_of(row) }))).collect();
    let of = |k: K| list.iter().filter(|b| b.1 == k).map(|b| b.2).collect::<Vec<_>>();
    let ty = |k: K| BlockEntityType::new(of(k), 9, "").not_container().synced();
    r.block_entity("meat_hook", ty(K::Hook).data::<Station>().pre_remove_side_effects(station::removed));
    r.block_entity("butcher_block", ty(K::Table).data::<Station>().pre_remove_side_effects(station::removed));
    r.block_entity("grinder", ty(K::Grinder).data::<Mill>());
    // 只为了画出来
    r.block_entity("animal_head", ty(K::Head));
    list.into_iter().map(|(n, _, b)| (n, b)).collect()
}
