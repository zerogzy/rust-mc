//! 客户端事件总线（openspec 变更 mod-client-events，design.md D2）。
//!
//! 命名和语义照 NeoForge 26.3 `ScreenEvent`、`ClientTickEvent`、`RenderGuiLayerEvent`、`RenderLevelStageEvent`。
//! 模组在 `init` 里 `use modapi::client::event::*;`，然后 `r.on_client::<KeyPressedPre>(Prio::Normal, |ev| …)`。
//! 处理器按优先级、模组列表的先后、注册先后调；取消以后后面的不再调。处理器都不带世界上下文：标题画面也会发。
//!
//! 界面用名字认（[`ScreenInfo::id`]）：菜单页是 `minecraft:menu/<页名>`，容器界面是 `minecraft:container`，模组界面是它自己的 id。
//!
//! 客户端用 [`ClientBus::of`] 取总线，[`ClientBus::has`] 判空以后才建事件，[`ClientBus::fire`] 发。

use super::gui_layer::LayerPre;
use super::key::KeyInput;
use super::screen::{Screen, ScreenCmd, Screens, Widget};
use super::{GuiGraphics, LocalPlayer};
use crate::{Hooks, Prio, Registrar};
use std::any::{Any, TypeId};
use std::collections::HashMap;

/// 一种客户端事件。`Of<'a>` 是带着借用的事件本身，`Self` 只是个名字。
pub trait ClientEvent: Sized + 'static {
    type Of<'a>;
    /// 能取消的返回取消了没有；不能取消的永远是假。
    fn cancelled(_ev: &Self::Of<'_>) -> bool {
        false
    }
}

type Handler<E> = Box<dyn for<'a, 'b> Fn(&'b mut <E as ClientEvent>::Of<'a>) + Send + Sync>;

struct Entry<E: ClientEvent> {
    prio: Prio,
    mod_id: &'static str,
    f: Handler<E>,
}

/// 一个模组登记的设置界面（照 `IConfigScreenFactory`）。
pub struct ConfigScreen {
    pub mod_id: &'static str,
    pub factory: Box<dyn Fn() -> Box<dyn Screen> + Send + Sync>,
}

/// 客户端事件的处理器和设置界面，存在事件总线的扩展槽里。初始化结束后不再变化。
#[derive(Default)]
pub struct ClientBus {
    /// 事件的类型 → `Vec<Entry<E>>`，已经排好先后。
    lists: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
    configs: Vec<ConfigScreen>,
    screens: Screens,
    pub(super) actions: super::actions::ClientActions,
}

/// 处理器 panic 时写一条错误日志（模组 id 和事件名），panic 照常往外传，照 `sim::hooks` 的 `Firing`。
struct Firing {
    mod_id: &'static str,
    event: &'static str,
}

impl Drop for Firing {
    fn drop(&mut self) {
        if std::thread::panicking() {
            world::log::error(format!("模组 {} 处理 {} 时出错", self.mod_id, self.event));
        }
    }
}

impl ClientBus {
    /// 事件总线里的客户端事件；没有模组用过时给一份共用的空的。
    pub fn of(hooks: &Hooks) -> &ClientBus {
        static EMPTY: std::sync::LazyLock<ClientBus> = std::sync::LazyLock::new(ClientBus::default);
        hooks.ext::<ClientBus>().unwrap_or(&EMPTY)
    }

    fn list<E: ClientEvent>(&self) -> &[Entry<E>] {
        self.lists.get(&TypeId::of::<E>()).and_then(|l| l.downcast_ref::<Vec<Entry<E>>>()).map_or(&[], |l| l)
    }

    /// 事件 `E` 有没有处理器。
    pub fn has<E: ClientEvent>(&self) -> bool {
        !self.list::<E>().is_empty()
    }

    /// 按先后调 `E` 的处理器，取消以后不再往后调。返回是不是取消了。
    pub fn fire<E: ClientEvent>(&self, ev: &mut E::Of<'_>) -> bool {
        let full = std::any::type_name::<E>();
        let mut at = Firing { mod_id: "", event: full.rsplit("::").next().unwrap_or(full) };
        for e in self.list::<E>() {
            at.mod_id = e.mod_id;
            (e.f)(ev);
            if E::cancelled(ev) {
                return true;
            }
        }
        false
    }

    /// 登记的设置界面，按模组列表的先后。
    pub fn configs(&self) -> &[ConfigScreen] {
        &self.configs
    }

    /// 打开、关闭界面的句柄（客户端从这里取排着队的命令）。
    pub fn screens(&self) -> &Screens {
        &self.screens
    }

    /// 客户端用：模组要当场做的几件小事，取走。
    pub fn take_actions(&self) -> Vec<super::actions::ClientAction> {
        self.actions.take()
    }

    /// 客户端用：取走排着队的界面命令。
    pub fn take_screen_cmds(&self) -> Vec<ScreenCmd> {
        self.screens.take()
    }

    fn add<E: ClientEvent>(&mut self, prio: Prio, mod_id: &'static str, f: Handler<E>) {
        let l = self.lists.entry(TypeId::of::<E>()).or_insert_with(|| Box::new(Vec::<Entry<E>>::new()));
        let l = l.downcast_mut::<Vec<Entry<E>>>().expect("按 TypeId 存的，类型一定对得上");
        // 模组按列表的先后初始化，所以同一优先级里排在已有的后面就是模组的先后、注册的先后
        let at = l.partition_point(|e| e.prio <= prio);
        l.insert(at, Entry { prio, mod_id, f });
    }
}

/// 给 [`Registrar`] 加上订阅客户端事件的方法（`use modapi::client::event::ClientEvents;`）。
pub trait ClientEvents {
    /// 订阅客户端事件 `E`。
    fn on_client<E: ClientEvent>(&mut self, prio: Prio, f: impl for<'a, 'b> Fn(&'b mut E::Of<'a>) + Send + Sync + 'static);
    /// 打开、关闭界面的句柄，留着在任何处理器里用（照 `Minecraft.setScreen`）。
    fn screens(&mut self) -> Screens;
    /// 登记这个模组的设置界面（照 `ModContainer.registerExtensionPoint(IConfigScreenFactory.class, …)`）。
    /// 登记两次时启动失败，报错里含有模组 id。
    fn register_config_screen(&mut self, factory: impl Fn() -> Box<dyn Screen> + Send + Sync + 'static);
}

impl ClientEvents for Registrar<'_> {
    fn on_client<E: ClientEvent>(&mut self, prio: Prio, f: impl for<'a, 'b> Fn(&'b mut E::Of<'a>) + Send + Sync + 'static) {
        let id = self.mod_id();
        self.ext::<ClientBus>().add::<E>(prio, id, Box::new(f));
    }

    fn screens(&mut self) -> Screens {
        self.ext::<ClientBus>().screens.clone()
    }

    fn register_config_screen(&mut self, factory: impl Fn() -> Box<dyn Screen> + Send + Sync + 'static) {
        let mod_id = self.mod_id();
        let bus = self.ext::<ClientBus>();
        if bus.configs.iter().any(|c| c.mod_id == mod_id) {
            self.error(format!("模组 {mod_id}：设置界面已经登记过了"));
            return;
        }
        bus.configs.push(ConfigScreen { mod_id, factory: Box::new(factory) });
    }
}

// ---------------- 事件 ----------------

/// 事件里的界面。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenInfo<'a> {
    pub id: &'a str,
    /// 界面缩放以后的宽高。
    pub width: i32,
    pub height: i32,
}

/// 能取消的事件：`cancel()`、`is_cancelled()` 两个方法，和事件种类。
macro_rules! cancellable {
    ($name:ident, $of:ident) => {
        impl $of<'_> {
            /// 取消（照 `ICancellableEvent.setCanceled(true)`）。
            pub fn cancel(&mut self) {
                self.cancelled = true;
            }
            pub fn is_cancelled(&self) -> bool {
                self.cancelled
            }
        }
        pub struct $name;
        impl ClientEvent for $name {
            type Of<'a> = $of<'a>;
            fn cancelled(ev: &$of<'_>) -> bool {
                ev.cancelled
            }
        }
    };
}


/// 要打开一个界面（照 `ScreenEvent.Opening`）。
pub struct Opening<'a> {
    /// 现在的界面，没有是 `None`。
    pub current: Option<&'a str>,
    /// 要打开的界面。
    pub new: &'a str,
    replace: Option<Box<dyn Screen>>,
    cancelled: bool,
}

impl<'a> Opening<'a> {
    pub fn new(current: Option<&'a str>, new: &'a str) -> Self {
        Self { current, new, replace: None, cancelled: false }
    }
    /// 换成打开这个模组界面（照 `setNewScreen`）。
    pub fn set_new_screen(&mut self, s: Box<dyn Screen>) {
        self.replace = Some(s);
    }
    /// 客户端用：换成了什么。
    pub fn take_replacement(&mut self) -> Option<Box<dyn Screen>> {
        self.replace.take()
    }
}
cancellable!(ScreenOpening, Opening);

/// 一个界面要关了（照 `ScreenEvent.Closing`）。
pub struct Closing<'a> {
    pub screen: &'a str,
}
pub struct ScreenClosing;
impl ClientEvent for ScreenClosing {
    type Of<'a> = Closing<'a>;
}

/// 界面初始化之前（照 `ScreenEvent.Init.Pre`）。取消时模组界面的 `init` 不调；内置界面照常显示。
pub struct InitPre<'a> {
    pub screen: ScreenInfo<'a>,
    cancelled: bool,
}
impl<'a> InitPre<'a> {
    pub fn new(screen: ScreenInfo<'a>) -> Self {
        Self { screen, cancelled: false }
    }
}
cancellable!(ScreenInitPre, InitPre);

/// 界面初始化之后（照 `ScreenEvent.Init.Post`）。
pub struct InitPost<'a> {
    pub screen: ScreenInfo<'a>,
    /// 客户端用；处理器用 [`add`](Self::add)。
    pub widgets: &'a mut Vec<Widget>,
}
impl InitPost<'_> {
    /// 往这个界面上加一个控件（照 `addListener`）。
    pub fn add(&mut self, w: Widget) {
        self.widgets.push(w);
    }
}
pub struct ScreenInitPost;
impl ClientEvent for ScreenInitPost {
    type Of<'a> = InitPost<'a>;
}

/// 画界面之前、之后（照 `ScreenEvent.Render.Pre`、`Post`）。只有之前的能取消。
pub struct ScreenRender<'a> {
    pub screen: ScreenInfo<'a>,
    pub g: &'a mut dyn GuiGraphics,
    pub mouse_x: i32,
    pub mouse_y: i32,
    pub partial_tick: f32,
    cancelled: bool,
}
impl<'a> ScreenRender<'a> {
    pub fn new(screen: ScreenInfo<'a>, g: &'a mut dyn GuiGraphics, mouse_x: i32, mouse_y: i32, partial_tick: f32) -> Self {
        Self { screen, g, mouse_x, mouse_y, partial_tick, cancelled: false }
    }
}
cancellable!(ScreenRenderPre, ScreenRender);
pub struct ScreenRenderPost;
impl ClientEvent for ScreenRenderPost {
    type Of<'a> = ScreenRender<'a>;
}

/// 界面里的按键（照 `ScreenEvent.KeyPressed`、`KeyReleased`）。长按重复也发，照原版。
pub struct ScreenKey<'a> {
    pub screen: ScreenInfo<'a>,
    pub key: KeyInput,
    /// 剪贴板里的字，只在按 Ctrl+V 时有。
    pub clipboard: Option<&'a str>,
    cancelled: bool,
}
impl<'a> ScreenKey<'a> {
    pub fn new(screen: ScreenInfo<'a>, key: KeyInput) -> Self {
        Self { screen, key, clipboard: None, cancelled: false }
    }
}
cancellable!(KeyPressedPre, ScreenKey);
macro_rules! same_payload {
    ($($(#[$m:meta])* $name:ident: $of:ident, $cancel:literal;)*) => {$(
        $(#[$m])*
        pub struct $name;
        impl ClientEvent for $name {
            type Of<'a> = $of<'a>;
            fn cancelled(ev: &$of<'_>) -> bool {
                $cancel && ev.cancelled
            }
        }
    )*};
}
same_payload! {
    /// 界面没用掉这次按键时才发；取消 = 当成用掉了。
    KeyPressedPost: ScreenKey, true;
    KeyReleasedPre: ScreenKey, true;
    /// 界面没用掉这次松开时才发。
    KeyReleasedPost: ScreenKey, true;
    /// 界面没用掉这个字符时才发。
    CharTypedPost: ScreenChar, false;
    MouseReleasedPre: ScreenMouse, true;
    MousePressedPost: ScreenMouse, false;
    MouseReleasedPost: ScreenMouse, false;
    MouseDraggedPost: ScreenDrag, false;
    /// 界面没用掉这次滚动时才发。
    MouseScrolledPost: ScreenScroll, false;
}

/// 界面里打出的一个字符（照 `ScreenEvent.CharacterTyped`）。
pub struct ScreenChar<'a> {
    pub screen: ScreenInfo<'a>,
    pub ch: char,
    cancelled: bool,
}
impl<'a> ScreenChar<'a> {
    pub fn new(screen: ScreenInfo<'a>, ch: char) -> Self {
        Self { screen, ch, cancelled: false }
    }
}
cancellable!(CharTypedPre, ScreenChar);

/// 界面里鼠标按下、松开（照 `ScreenEvent.MouseButtonPressed`、`MouseButtonReleased`）。
pub struct ScreenMouse<'a> {
    pub screen: ScreenInfo<'a>,
    pub x: f64,
    pub y: f64,
    /// 照 26.3 `MouseButtonInfo`：1 左、2 中、3 右。
    pub button: i32,
    pub shift: bool,
    /// 之后的事件：界面用掉没有（照 `wasClickHandled`、`wasReleaseHandled`）。之前的事件里是假。
    pub handled: bool,
    cancelled: bool,
}
impl<'a> ScreenMouse<'a> {
    pub fn new(screen: ScreenInfo<'a>, x: f64, y: f64, button: i32, shift: bool, handled: bool) -> Self {
        Self { screen, x, y, button, shift, handled, cancelled: false }
    }
}
cancellable!(MousePressedPre, ScreenMouse);

/// 界面里按着鼠标键移动（照 `ScreenEvent.MouseDragged`）。
pub struct ScreenDrag<'a> {
    pub screen: ScreenInfo<'a>,
    pub x: f64,
    pub y: f64,
    pub button: i32,
    /// 上次以来的位移。
    pub dx: f64,
    pub dy: f64,
    cancelled: bool,
}
impl<'a> ScreenDrag<'a> {
    pub fn new(screen: ScreenInfo<'a>, (x, y): (f64, f64), button: i32, (dx, dy): (f64, f64)) -> Self {
        Self { screen, x, y, button, dx, dy, cancelled: false }
    }
}
cancellable!(MouseDraggedPre, ScreenDrag);

/// 界面里的滚轮（照 `ScreenEvent.MouseScrolled`）。
pub struct ScreenScroll<'a> {
    pub screen: ScreenInfo<'a>,
    pub x: f64,
    pub y: f64,
    /// 往上滚是正的。
    pub scroll_y: f64,
    cancelled: bool,
}
impl<'a> ScreenScroll<'a> {
    pub fn new(screen: ScreenInfo<'a>, x: f64, y: f64, scroll_y: f64) -> Self {
        Self { screen, x, y, scroll_y, cancelled: false }
    }
}
cancellable!(MouseScrolledPre, ScreenScroll);

/// 客户端每刻的开头和末尾（照 `ClientTickEvent.Pre`、`Post`）。标题画面和暂停时也发，每秒 20 次。
#[derive(Default)]
pub struct TickInfo<'a> {
    /// 在不在世界里。
    pub in_world: bool,
    /// 世界是不是暂停着。
    pub paused: bool,
    /// 在世界里时的玩家数据。
    pub player: Option<&'a dyn LocalPlayer>,
    /// 世界走着时的世界。
    pub level: Option<&'a mut dyn LevelAccess>,
    /// 攻击键、使用键真按着没有（照 `options.keyAttack.isDown()`），被取消的那一下也算。
    pub keys_down: [bool; 2],
}

/// 每刻事件里看世界（effortless-mod design.md D3）。
pub trait LevelAccess {
    /// 拿一份能读方块、能试着放的世界，连同玩家和物品栏的一份拷贝。试着放的不写回世界，发出的声音、粒子也丢掉。
    fn rehearse(&mut self, f: &mut dyn FnMut(&mut sim::place::Edits, &sim::player::Player, &crate::PlayerItems));
}
pub struct ClientTickPre;
impl ClientEvent for ClientTickPre {
    type Of<'a> = TickInfo<'a>;
}
pub struct ClientTickPost;
impl ClientEvent for ClientTickPost {
    type Of<'a> = TickInfo<'a>;
}

/// 画一个 HUD 层之前（照 `RenderGuiLayerEvent.Pre`）；取消就不画这一层，也不发之后的。
pub struct GuiLayerPre;
impl ClientEvent for GuiLayerPre {
    type Of<'a> = LayerPre<'a>;
    fn cancelled(ev: &LayerPre<'_>) -> bool {
        ev.is_cancelled()
    }
}
/// 画完一个 HUD 层（照 `RenderGuiLayerEvent.Post`）。
pub struct GuiLayerPost;
impl ClientEvent for GuiLayerPost {
    type Of<'a> = LayerPre<'a>;
}

/// 截图自测要摆的一个视图（`--ui-test <模组 id>:<什么>`，openspec 变更 effortless-mod）：进了世界以后触发一次，模组自己打开界面、摆好状态。
pub struct UiTestView<'a> {
    pub mod_id: &'a str,
    /// 冒号后面那段。
    pub what: &'a str,
    pub player: &'a dyn super::LocalPlayer,
}

/// 订阅用的名字：`r.on_client::<UiTest>(…)`。
pub struct UiTest;
impl ClientEvent for UiTest {
    type Of<'a> = UiTestView<'a>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Env, ModDef, build};
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEEN: AtomicU32 = AtomicU32::new(0);

    fn init(r: &mut Registrar) {
        r.on_client::<ClientTickPre>(Prio::Late, |_| {
            SEEN.fetch_add(1, Ordering::Relaxed);
        });
    }

    #[test]
    fn empty_bus_does_nothing() {
        let h = build(&[], &Env::default()).unwrap();
        let bus = ClientBus::of(&h);
        assert!(!bus.has::<ClientTickPre>() && bus.configs().is_empty());
        assert!(!bus.fire::<KeyPressedPre>(&mut ScreenKey::new(ScreenInfo { id: "a:b", width: 1, height: 1 }, KeyInput::default())));
    }

    #[test]
    fn events_do_not_mix() {
        let m = ModDef { id: "rmc_bus_unit", deps: &[], init };
        let h = build(&[&m], &Env::default()).unwrap();
        let bus = ClientBus::of(&h);
        assert!(bus.has::<ClientTickPre>() && !bus.has::<ClientTickPost>());
        bus.fire::<ClientTickPre>(&mut TickInfo::default());
        bus.fire::<ClientTickPost>(&mut TickInfo::default());
        assert_eq!(SEEN.load(Ordering::Relaxed), 1);
    }
}
