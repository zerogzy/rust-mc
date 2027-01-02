//! 容器和背包的上行包（openspec 变更 net-inventory D4）：`Action` 怎么写成包、收到以后先查什么、怎么办。
//! 照 26.3 `ServerGamePacketListenerImpl`。

use crate::stack;
use crate::sync::entity::{Class, unwire, wire};
use crate::sync::inventory::{Seen, write_menu};
use game::action::{Action, PlayerAct, Pointed};
use game::inventory::Slot;
use game::menu::{ContainerInput as Input, UiAct};
use game::Game;
use game::access::EditWorld;
use game::interact::Event;
use game::Round;
use glam::{DVec3, IVec3};
use protocol::game::block::{ClientboundOpenPage, ClientboundOpenSignEditor, PageKind, ServerboundSignUpdate, SignTextSlot};
use protocol::game::inventory::*;
use protocol::game::misc::ServerboundContainerSlotStateChanged;
use protocol::game::player::*;
use protocol::game::types::{Direction, ItemStack};
use protocol::{AnyPacket, CodecError, Received};
use sim::player::{GameMode, Player};
use sim::uses::Menu;
use std::sync::Arc;
use world::BlockId;
use world::blocks::reg;

/// 照 `ServerPlayer.isWithinBlockInteractionRange` 的余量。
const SLACK: f64 = 1.0;
/// 开着的界面离多远还算开着（`Container.stillValidBlockEntity`、`SignBlockEntity.playerIsTooFarAwayToEdit`）。
const OPEN_SLACK: f64 = 4.0;

/// 收到的一个动作，和点击时他说他那边是第几份内容。
#[derive(Clone, Debug)]
pub struct Upstream {
    pub action: Action,
    pub state_id: Option<i32>,
}

/// 创造模式的玩家凭空放的一叠，还没读：读了就登记名字、组件，登记了不释放，所以轮到他办、是创造模式才读。
pub(crate) struct Creative {
    /// 放进哪一格（负数是丢出去）；None 是鼠标上。
    pub slot: Option<i16>,
    pub item: ItemStack,
}

impl Creative {
    pub fn of(p: &Received) -> Option<Creative> {
        p.get::<ServerboundSetCreativeModeSlot>().map(|p| Creative { slot: Some(p.slot_num), item: p.item_stack.clone() })
    }
}

/// 轮到这个人时办（`handleSetCreativeModeSlot`：不是创造模式的不理）。`may_drop` 问他能不能再丢。物品写得不对是错误，什么模式都断开；
/// 不收的只检查，不登记。
pub(crate) fn creative(c: Creative, may_drop: impl FnOnce() -> bool, game: &mut Game, w: &mut impl EditWorld, page: &mut Option<Page>, seen: &mut Seen) -> Result<(), CodecError> {
    let dropping = c.slot.is_some_and(|n| n < 0) && !c.item.is_empty();
    if game.player.mode != GameMode::Creative || dropping && !may_drop() {
        return stack::check(&c.item);
    }
    let item = stack::read(&c.item)?;
    match c.slot {
        Some(slot_num) => handle(Upstream { action: Action::SetCreativeModeSlot { slot_num, item }, state_id: None }, game, w, seen),
        None => ui(UiAct::CreativeCarried(item), game, w, page, seen),
    }
    Ok(())
}

/// 有对应的包的写成包；没有的（老界面的……）返回 None。
pub fn write(a: &Action, state_id: i32) -> Option<AnyPacket> {
    let item = |s: &Slot| s.as_ref().map_or(ItemStack::EMPTY, stack::write);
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
        Action::Ui(UiAct::Sign { pos, back, lines }) => {
            Arc::new(ServerboundSignUpdate { pos: pos.to_array(), lines: lines.clone(), slot: if *back { SignTextSlot::Back } else { SignTextSlot::Front } })
        }
        _ => return None,
    })
}

/// 不是这一类的包返回 None。带物品的在 [`Creative`]。
pub fn read(p: &Received) -> Option<Upstream> {
    let plain = |action| Some(Upstream { action, state_id: None });
    if let Some(p) = p.get::<ServerboundContainerClick>() {
        crate::stack::check(&p.carried_item).ok()?;
        for (_, item) in &p.changed_slots {
            crate::stack::check(item).ok()?;
        }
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
        return Some(Upstream { action, state_id: Some(p.state_id) });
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
    if let Some(p) = p.get::<ServerboundSignUpdate>() {
        return plain(Action::Ui(UiAct::Sign { pos: IVec3::from_array(p.pos), back: p.slot == SignTextSlot::Back, lines: p.lines.clone() }));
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
/// 返回谁打开了什么，按先后：不是容器的由 `Server::open_pages` 告诉客户端。
pub fn opened(game: &mut Game, w: &mut impl EditWorld, round: &Round) -> Vec<(u32, Menu)> {
    let mut all = Vec::new();
    for (id, t) in &round.people {
        for e in &t.events {
            let menu = match e {
                Event::Open(menu) => menu,
                // 沉浸工程的工具箱：拿在手上开，没有方块
                Event::Toolbox(slot) => {
                    game.as_player(*id, |g| {
                        leave(g, w);
                        g.open_toolbox(*slot, w);
                    });
                    continue;
                }
                _ => continue,
            };
            all.push((*id, *menu));
            let p = menu.pos();
            let state = if matches!(menu, Menu::Entity(..)) { world::AIR } else { w.block(p.x, p.y, p.z) };
            if write_menu(menu, state, &[]).is_some() {
                game.as_player(*id, |g| {
                    leave(g, w);
                    g.open_menu(*menu, state, w);
                });
            }
        }
    }
    all
}

/// 替他打开的、不是容器的界面（openspec 变更 net-screens D1）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub menu: Menu,
    /// 打开时那一格是哪种方块。
    block: &'static str,
}

impl Page {
    /// 打开它的包；容器和还没有包的（精妙背包）返回 None。`at` = 那一格是什么方块。
    pub fn open(menu: Menu, at: impl Fn(IVec3) -> BlockId) -> Option<(Page, AnyPacket)> {
        let pos = menu.pos().to_array();
        let page = |page| -> AnyPacket { Arc::new(ClientboundOpenPage { pos, page }) };
        let packet = match menu {
            Menu::Sign(_, back) => Arc::new(ClientboundOpenSignEditor { pos, slot: if back { SignTextSlot::Back } else { SignTextSlot::Front } }),
            Menu::Config(_) => page(PageKind::Config),
            _ => return None,
        };
        let block = reg().block(at(menu.pos())).name;
        Some((Page { menu, block }, packet))
    }

    /// 还开着：没死，没走远，那一格还是那种方块。
    pub fn valid(&self, p: &Player, at: impl Fn(IVec3) -> BlockId) -> bool {
        let pos = self.menu.pos();
        p.alive() && near_block(p, pos, OPEN_SLACK) && reg().block(at(pos)).name == self.block
    }
}

/// 界面的动作（openspec 变更 net-screens D3），轮到这个人时办。不合规矩的不理：界面刚被关掉时，晚到的一下是正常的。
pub fn ui(mut act: UiAct, game: &mut Game, w: &mut impl EditWorld, page: &mut Option<Page>, seen: &mut Seen) {
    seen.touch();
    // 开着物品栏换成旁观时，画面换成生存的那种，这边也要跟着换：再换到生存时画面不会再说一次
    let turned = matches!(act, UiAct::View { .. });
    if game.player.mode == GameMode::Spectator && !turned || !game.player.alive() {
        return;
    }
    let at = |p: IVec3| w.block(p.x, p.y, p.z);
    let now = page.filter(|q| q.valid(&game.player, at));
    let page_at = |p: IVec3| now.is_some_and(|q| q.menu.pos() == p);
    let open_at = |p: IVec3| page_at(p) || game.menu.menu.is_some_and(|m| m.pos() == p) && near_block(&game.player, p, OPEN_SLACK);
    let ok = match &act {
        // 方块对不对得上、编号越没越界由 `Game` 查（`game::ui::fits`）
        UiAct::Home(d) => d.pos().is_some_and(open_at),
        UiAct::Sign { pos, back, .. } => {
            now.is_some_and(|q| q.menu == Menu::Sign(*pos, *back)) && !game.lv.entities.get(pos).and_then(|b| b.sign.as_ref()).is_some_and(|s| s.waxed)
        }
        // 只动自己身上的，和模式有关的 `Game` 自己查
        UiAct::ClosePage
        | UiAct::Projector { .. }
        | UiAct::PutBack
        | UiAct::CreativeCarried(_)
        | UiAct::CreativeClear
        | UiAct::View { .. }
        | UiAct::Hidden(_)
        | UiAct::Choose(_) => true,
        // 从背包往炉子里放，和配方书摆放一样先看 `stillValid`
        UiAct::Fuel { .. } => game.menu_fits(w),
    };
    if !ok {
        return;
    }
    match &mut act {
        UiAct::Sign { lines, .. } => {
            lines.iter_mut().for_each(|l| *l = strip(l));
            // 写完一次就不再是他在写（`SignBlockEntity.updateSignText`）
            *page = None;
        }
        UiAct::ClosePage => return *page = None,
        _ => {}
    }
    game.act(Action::Ui(act), w);
}

/// 打开别的之前，把开着的容器照正常的关法关掉，不然那个箱子一直算有人在看。
fn leave(game: &mut Game, w: &mut impl EditWorld) {
    if game.menu.id != 0 {
        game.close_container(w);
    }
}

/// 去掉格式符号（`ChatFormatting.stripFormatting`）。
fn strip(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s.chars().peekable();
    while let Some(c) = rest.next() {
        if c == '§' && rest.next_if(|c| matches!(c.to_ascii_lowercase(), '0'..='9' | 'a'..='f' | 'k'..='o' | 'r')).is_some() {
            continue;
        }
        out.push(c);
    }
    out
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
            // `stillValid`：方块这一刻里已经没了、人走远了，界面要到这一刻末尾才关
            if !game.menu_fits(w) {
                return;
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
            if game.player.mode == GameMode::Creative && slot_num < 46 && item.clone().is_none_or(|s| s.count <= s.max()) {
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
        // 这三个原版也先看 `stillValid`
        Action::ContainerButtonClick { .. } | Action::PlaceRecipe { .. } | Action::RenameItem { .. } if !game.menu_fits(w) => {}
        a => {
            game.act(a, w);
        }
    }
}

/// 眼睛到这个盒子够不够得着。
fn near(game: &Game, min: DVec3, max: DVec3) -> bool {
    within(&game.player, min, max, SLACK)
}

fn near_block(p: &Player, at: IVec3, slack: f64) -> bool {
    within(p, at.as_dvec3(), at.as_dvec3() + 1.0, slack)
}

fn within(p: &Player, min: DVec3, max: DVec3, slack: f64) -> bool {
    let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
    eye.distance(eye.clamp(min, max)) <= game::interact::reach(p) + slack
}
