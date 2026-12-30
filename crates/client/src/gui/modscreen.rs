//! 容器界面的鼠标事件和容器界面接口（openspec 变更 mod-client-ui，design.md D5）。
//!
//! - [`ModScreen`]：[`modapi::client::ContainerScreen`] 的客户端实现，包着 `Screen` 和发动作的口子。
//! - [`dispatch`]：鼠标的按下、松开、移动、滚轮先给模组（照 NeoForge `ScreenEvent.MouseButtonPressed.Pre`、`Released.Pre`、
//!   `MouseDragged.Pre`、`MouseScrolled.Post`），再给界面。不依赖窗口，`main.rs` 和测试都调它。

use super::Gui;
use super::screen::{Screen, SlotRef};
use ::game::menu::Port;
use modapi::Stack;
use modapi::client::{ClientContent, ContainerRender, ContainerScreen, CraftingResults, GuiGraphics, MouseButtonEvent, MouseScrollEvent};

/// 包着这一下要用的界面和发动作的口子。
pub struct ModScreen<'a, 'b> {
    pub sc: &'a mut Screen,
    pub port: &'a mut Port<'b>,
}

impl ContainerScreen for ModScreen<'_, '_> {
    fn slot_count(&self) -> usize {
        self.sc.slot_count()
    }

    fn slot_under_mouse(&self, x: f64, y: f64) -> Option<usize> {
        self.sc.slot_under(x as f32, y as f32)
    }

    fn slot_y(&self, slot: usize) -> i32 {
        self.sc.slot_y(slot) as i32
    }

    fn stack(&self, slot: usize) -> Option<Stack> {
        self.sc.slot_stack(self.port.inv(), slot)
    }

    fn carried(&self) -> Option<Stack> {
        self.port.inv().carried.clone()
    }

    fn max_stack_size(&self, slot: usize, stack: &Stack) -> i32 {
        self.sc.slot_max(slot, stack) as i32
    }

    fn may_place(&self, slot: usize, stack: &Stack) -> bool {
        self.sc.slot_may_place(slot, stack.id)
    }

    /// `slot.container instanceof Inventory`：物品栏、盔甲、副手。
    fn is_player_inventory(&self, slot: usize) -> bool {
        matches!(self.sc.slot_ref(slot), Some(SlotRef::Inv(_) | SlotRef::Armor(_) | SlotRef::Offhand))
    }

    /// 只出不进的结果格（`ResultSlot` 这类）。
    fn is_crafting_output(&self, slot: usize) -> bool {
        matches!(self.sc.slot_ref(slot), Some(SlotRef::Result))
    }

    /// 创造模式的物品网格、摧毁格（和只看不能拿的格子，见 `Screen::slot_ignored`）。
    fn is_ignored(&self, slot: usize) -> bool {
        self.sc.slot_ignored(slot)
    }

    fn click_slot(&mut self, slot: usize, button: i32, shift: bool) {
        if let Ok(b) = u8::try_from(button) {
            self.sc.click_slot(self.port, slot, b, shift);
        }
    }

    fn disable_rmb_dragging(&mut self) {
        self.sc.disable_rmb_drag();
    }

    fn crafting_results(&self) -> Option<CraftingResults> {
        self.sc.crafting_results()
    }

    fn select_crafting_result(&mut self, i: usize) {
        self.sc.select_crafting_result(self.port, i);
    }

    fn play_down_sound(&mut self) {
        self.sc.play_down_sound();
    }
}

/// 容器界面画完以后让模组接着画（openspec 变更 polymorph-mod，design.md D2）。
pub fn render(content: &ClientContent, sc: &Screen, g: &mut dyn GuiGraphics, (mx, my): (f32, f32)) {
    if content.has_container_render() {
        content.fire_container_render(g, &ContainerRender { mouse_x: mx as i32, mouse_y: my as i32, crafting: sc.crafting_results() });
    }
}

/// 一次鼠标输入；键是界面里的编号（0 左、1 右、2 中）。
#[derive(Clone, Copy, Debug)]
pub enum MouseIn {
    Down(u8),
    Up(u8),
    Move,
    /// 滚动量，往上滚是正的。
    Wheel(f32),
}

/// 界面里的键编号换成 26.3 `MouseButtonInfo` 的（1 左、2 中、3 右）。
fn event_button(b: u8) -> i32 {
    match b {
        0 => modapi::client::MOUSE_LEFT,
        1 => modapi::client::MOUSE_RIGHT,
        2 => modapi::client::MOUSE_MIDDLE,
        n => n as i32 + 1,
    }
}

/// 容器界面开着时的一次鼠标输入：按下、松开、按着键移动先发给模组，没取消才交给界面；滚轮先给界面，界面没用掉才发给模组。
/// 拖动事件的键是最早按下、还没松开的那个（照 `MouseHandler` 的 `activeButton`，记在 `g.mod_mouse_held`）。
#[allow(clippy::too_many_arguments)]
pub fn dispatch(content: &ClientContent, sc: &mut Screen, g: &mut Gui, port: &mut Port, mx: f32, my: f32, shift: bool, input: MouseIn) {
    let mods = content.has_mouse_handlers();
    let (x, y) = (mx as f64, my as f64);
    match input {
        MouseIn::Down(b) => {
            if g.mod_mouse_held.is_none() {
                g.mod_mouse_held = Some(b);
            }
            if mods && content.fire_mouse_pressed(&mut MouseButtonEvent::new(x, y, event_button(b), shift), &mut ModScreen { sc, port }) {
                return;
            }
            sc.mouse_down(g, port, mx, my, b, shift);
        }
        MouseIn::Up(b) => {
            if g.mod_mouse_held == Some(b) {
                g.mod_mouse_held = None;
            }
            if mods && content.fire_mouse_released(&mut MouseButtonEvent::new(x, y, event_button(b), shift), &mut ModScreen { sc, port }) {
                return;
            }
            sc.mouse_up(g, port, mx, my, b, shift);
        }
        MouseIn::Move => {
            if let Some(b) = g.mod_mouse_held.filter(|_| mods)
                && content.fire_mouse_dragged(&mut MouseButtonEvent::new(x, y, event_button(b), shift), &mut ModScreen { sc, port })
            {
                return;
            }
            sc.mouse_move(port, mx, my, shift);
        }
        MouseIn::Wheel(dy) => {
            g.wheel_used = sc.wheel(mx, my, dy);
            if !g.wheel_used && mods {
                content.fire_mouse_scrolled(&mut MouseScrollEvent { x, y, scroll_y: dy as f64, shift }, &mut ModScreen { sc, port });
            }
        }
    }
}
