//! 容器和背包的上行包（openspec 变更 net-inventory D4）：`Action` 怎么写成包、收到以后先查什么、怎么办。
//! 照 26.3 `ServerGamePacketListenerImpl`。

use crate::stack;
use crate::sync::entity::{Class, unwire, wire};
use crate::sync::inventory::{Seen, write_menu};
use game::action::{Action, PlayerAct, Pointed};
use game::inventory::Slot;
use game::menu::ContainerInput as Input;
use game::Game;
use game::access::EditWorld;
use game::interact::Event;
use game::step::Round;
use glam::{DVec3, IVec3};
use protocol::game::inventory::*;
use protocol::game::misc::ServerboundContainerSlotStateChanged;
use protocol::game::player::*;
use protocol::game::types::{Direction, ItemStack};
use protocol::{AnyPacket, CodecError, Received};
use sim::level::Level;
use sim::player::GameMode;
use std::sync::Arc;

/// 照 `ServerPlayer.isWithinBlockInteractionRange` 的余量。
const SLACK: f64 = 1.0;

/// 收到的一个动作，和点击时他说他那边是第几份内容。
#[derive(Clone, Debug)]
pub struct Upstream {
    pub action: Action,
    pub state_id: Option<i32>,
}

/// 有对应的包的写成包；没有的（老界面的、枪的……）返回 None。
pub fn write(a: &Action, state_id: i32, lv: &Level) -> Option<AnyPacket> {
    let item = |s: &Slot| s.map_or(ItemStack::EMPTY, |s| stack::write(&s, lv));
    let act = |action| -> AnyPacket { Arc::new(ServerboundPlayerAction { action, pos: [0; 3], direction: Direction::Down, sequence: 0 }) };
    Some(match a {
        Action::ContainerClick { container_id, slot_num, button_num, input } => Arc::new(ServerboundContainerClick {
            container_id: *container_id,
            state_id,
            slot_num: *slot_num,
            button_num: *button_num,
            container_input: match input {
                Input::Pickup => ContainerInput::Pickup,
                Input::QuickMove => ContainerInput::QuickMove,
                Input::Swap => ContainerInput::Swap,
                Input::Clone => ContainerInput::Clone,
                Input::Throw => ContainerInput::Throw,
                Input::QuickCraft => ContainerInput::QuickCraft,
                Input::PickupAll => ContainerInput::PickupAll,
            },
            // 客户端不预测：由 `prediction` 填
            changed_slots: Vec::new(),
            carried_item: ItemStack::EMPTY,
        }),
        Action::ContainerClose { container_id } => Arc::new(ServerboundContainerClose { container_id: *container_id }),
        Action::ContainerButtonClick { container_id, button_id } => Arc::new(ServerboundContainerButtonClick { container_id: *container_id, button_id: *button_id }),
        Action::PlaceRecipe { container_id, recipe, use_max_items } => Arc::new(ServerboundPlaceRecipe { container_id: *container_id, recipe: *recipe as i32, use_max_items: *use_max_items }),
        Action::RenameItem { name } => Arc::new(ServerboundRenameItem { name: name.clone() }),
        Action::ContainerSlotStateChanged { slot_id, container_id, new_state } => Arc::new(ServerboundContainerSlotStateChanged { slot_id: *slot_id, container_id: *container_id, new_state: *new_state }),
        Action::SetCreativeModeSlot { slot_num, item: s } => Arc::new(ServerboundSetCreativeModeSlot { slot_num: *slot_num, item_stack: item(s) }),
        Action::SetCarriedItem { slot } => Arc::new(ServerboundSetCarriedItem { slot: *slot }),
        Action::PickItemFromBlock { pos } => Arc::new(ServerboundPickItemFromBlock { pos: pos.to_array(), include_data: false }),
        Action::PickItemFromEntity { entity: Pointed::Mob(id) } => Arc::new(ServerboundPickItemFromEntity { id: wire(Class::Mob, *id), include_data: false }),
        Action::PlayerAction { action: PlayerAct::DropItem, .. } => act(PlayerActionAction::DropItem),
        Action::PlayerAction { action: PlayerAct::DropAllItems, .. } => act(PlayerActionAction::DropAllItems),
        Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, .. } => act(PlayerActionAction::SwapItemWithOffhand),
        _ => return None,
    })
}

/// 不是这一类的包返回 None；物品写得不对是错误，断开。
pub fn read(p: &Received) -> Option<Result<Upstream, CodecError>> {
    let plain = |action| Some(Ok(Upstream { action, state_id: None }));
    if let Some(p) = p.get::<ServerboundContainerClick>() {
        let input = match p.container_input {
            ContainerInput::Pickup => Input::Pickup,
            ContainerInput::QuickMove => Input::QuickMove,
            ContainerInput::Swap => Input::Swap,
            ContainerInput::Clone => Input::Clone,
            ContainerInput::Throw => Input::Throw,
            ContainerInput::QuickCraft => Input::QuickCraft,
            ContainerInput::PickupAll => Input::PickupAll,
        };
        let action = Action::ContainerClick { container_id: p.container_id, slot_num: p.slot_num, button_num: p.button_num, input };
        return Some(Ok(Upstream { action, state_id: Some(p.state_id) }));
    }
    if let Some(p) = p.get::<ServerboundContainerClose>() {
        return plain(Action::ContainerClose { container_id: p.container_id });
    }
    if let Some(p) = p.get::<ServerboundContainerButtonClick>() {
        return plain(Action::ContainerButtonClick { container_id: p.container_id, button_id: p.button_id });
    }
    if let Some(p) = p.get::<ServerboundPlaceRecipe>() {
        return plain(Action::PlaceRecipe { container_id: p.container_id, recipe: p.recipe as u32, use_max_items: p.use_max_items });
    }
    if let Some(p) = p.get::<ServerboundRenameItem>() {
        return plain(Action::RenameItem { name: p.name.clone() });
    }
    if let Some(p) = p.get::<ServerboundContainerSlotStateChanged>() {
        return plain(Action::ContainerSlotStateChanged { slot_id: p.slot_id, container_id: p.container_id, new_state: p.new_state });
    }
    if let Some(p) = p.get::<ServerboundSetCreativeModeSlot>() {
        return Some(stack::read(&p.item_stack).map(|r| Upstream { action: Action::SetCreativeModeSlot { slot_num: p.slot_num, item: r.stack }, state_id: None }));
    }
    if let Some(p) = p.get::<ServerboundSetCarriedItem>() {
        return plain(Action::SetCarriedItem { slot: p.slot });
    }
    if let Some(p) = p.get::<ServerboundPickItemFromBlock>() {
        return plain(Action::PickItemFromBlock { pos: IVec3::from_array(p.pos) });
    }
    if let Some(p) = p.get::<ServerboundPickItemFromEntity>() {
        // 别的种类归 `play`
        let (Class::Mob, id) = unwire(p.id) else { return None };
        return plain(Action::PickItemFromEntity { entity: Pointed::Mob(id) });
    }
    let action = match p.get::<ServerboundPlayerAction>()?.action {
        PlayerActionAction::DropItem => PlayerAct::DropItem,
        PlayerActionAction::DropAllItems => PlayerAct::DropAllItems,
        PlayerActionAction::SwapItemWithOffhand => PlayerAct::SwapItemWithOffhand,
        // 挖方块的归 `prediction-blocks`
        _ => return None,
    };
    plain(Action::PlayerAction { action, pos: IVec3::ZERO, direction: IVec3::ZERO })
}

/// 这一刻里右键点开的容器（`ServerPlayer.openMenu`）。单人由界面自己听 [`Event::Open`]，专用服务器上没有界面，走完一刻调它。
/// 告示牌、电脑这些不是容器的还没有包，不理。
pub fn opened(game: &mut Game, w: &mut impl EditWorld, round: &Round) {
    for (id, t) in &round.people {
        for e in &t.events {
            let Event::Open(menu) = e else { continue };
            let p = menu.pos();
            let state = w.block(p.x, p.y, p.z);
            if write_menu(menu, state, &[]).is_some() {
                game.as_player(*id, |g| {
                    // 先关掉开着的，不然那个箱子一直算有人在看
                    if g.menu.id != 0 {
                        g.close_container(w);
                    }
                    g.open_menu(*menu, state, w);
                });
            }
        }
    }
}

/// 轮到这个人（`Game::as_player`）时办。不合规矩的照原版不理。
pub fn handle(up: Upstream, game: &mut Game, w: &mut impl EditWorld, seen: &mut Seen) {
    seen.touch();
    let watching = game.player.mode == GameMode::Spectator;
    let idle = watching || !game.player.alive();
    match up.action {
        Action::ContainerClick { container_id, slot_num, .. } => {
            if container_id != game.menu.id {
                return;
            }
            if idle {
                return seen.resend();
            }
            // `isValidSlotIndex`：-1 和界面外面也算
            if !matches!(slot_num, -1 | game::menu::OUTSIDE) && usize::try_from(slot_num).map_or(true, |n| n >= game.menu.slots.len()) {
                return;
            }
            // 他那边不是最近的一份：照样结算，然后整份重发
            if up.state_id != Some(seen.state_id()) {
                seen.resend();
            }
            game.act(up.action, w);
        }
        // 照原版不看编号，关掉开着的
        Action::ContainerClose { .. } => {
            let container_id = game.menu.id;
            game.act(Action::ContainerClose { container_id }, w);
            seen.closed();
        }
        Action::SetCreativeModeSlot { slot_num, item } => {
            if game.player.mode == GameMode::Creative && slot_num < 46 && item.is_none_or(|s| s.count <= s.max()) {
                game.act(Action::SetCreativeModeSlot { slot_num, item }, w);
            }
        }
        Action::SetCarriedItem { slot } => {
            if (0..9).contains(&slot) {
                seen.selected(slot as usize);
                game.act(up.action, w);
            }
        }
        Action::PickItemFromBlock { pos } => {
            if !watching && near(game, pos.as_dvec3(), pos.as_dvec3() + 1.0) {
                game.act(up.action, w);
            }
        }
        Action::PickItemFromEntity { entity: Pointed::Mob(id) } => {
            let there = game.mobs.list.iter().find(|m| m.id == id).map(|m| m.pos);
            if !watching && there.is_some_and(|p| near(game, p - 0.5, p + 0.5)) {
                game.act(up.action, w);
            }
        }
        _ if idle => {}
        a => {
            game.act(a, w);
        }
    }
}

/// 眼睛到这个盒子够不够得着。
fn near(game: &Game, min: DVec3, max: DVec3) -> bool {
    let p = &game.player;
    let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
    eye.distance(eye.clamp(min, max)) <= game::interact::reach(p) + SLACK
}
