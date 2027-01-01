//! 模组的客户端扩展点（openspec 变更 mod-client-ui，design.md D1～D8）。
//!
//! 这里只有类型、trait 和纯逻辑（层的插入顺序、重名检查、按顺序调处理器），不碰窗口和显卡；
//! 客户端（`crates/client`）实现画图接口、玩家数据、容器界面这几个 trait，并在该触发的地方调 [`ClientContent`] 的 `fire_*`。
//!
//! 模组在 `init` 里 `use modapi::client::ClientRegistrar;`，然后在 [`Registrar`] 上调 `register_*`、`on_*`。
//! 注册的内容存在事件总线的扩展槽里（[`Registrar::ext`]），建好以后客户端用 [`ClientContent::of`] 取。
//!
//! | 方法 | 照的原件 |
//! |---|---|
//! | [`ClientRegistrar::register_key_mapping`] | NeoForge `RegisterKeyMappingsEvent.register` |
//! | [`ClientRegistrar::register_layer_above`]、[`ClientRegistrar::register_layer_below`] | NeoForge `RegisterGuiLayersEvent.registerAbove`、`registerBelow` |
//! | [`ClientRegistrar::on_mouse_pressed`]、`on_mouse_released`、`on_mouse_dragged` | NeoForge `ScreenEvent.MouseButtonPressed.Pre`、`MouseButtonReleased.Pre`、`MouseDragged.Pre` |
//! | [`ClientRegistrar::on_mouse_scrolled`] | NeoForge `ScreenEvent.MouseScrolled.Post` |
//! | [`ClientRegistrar::on_gather_tooltip`] | NeoForge `RenderTooltipEvent.GatherComponents` |
//! | [`ClientRegistrar::on_client_tick`] | NeoForge `ClientTickEvent.Post` |
//!
//! 处理器都是 `Fn + Send + Sync + 'static`；模组自己的状态放 `Arc<Mutex<…>>`，在 `init` 里建、被几个闭包共用。
//! 同一种处理器按模组列表的顺序调，同一个模组里按注册先后调。

use crate::{Effect, Hooks, Registrar, Stack};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use key::{KeyConflictContext, KeyInput, KeyModifier};

// ---------------- 按键（design.md D3） ----------------

/// 模组的按键（照 26.3 `KeyMapping`）。克隆出来的是同一个按键的句柄：
/// 注册时把它交给 [`ClientRegistrar::register_key_mapping`]，留着返回的句柄在客户端每刻里调 [`consume_click`](Self::consume_click)、[`is_down`](Self::is_down)。
#[derive(Clone)]
pub struct KeyMapping(Arc<KeyInner>);

struct KeyInner {
    name: String,
    default_key: i32,
    category: String,
    clicks: AtomicU32,
    down: AtomicBool,
    /// 默认的鼠标键（mod-client-events）：1 左、2 中、3 右，0 是没有。
    default_mouse: i32,
    default_modifier: KeyModifier,
    context: KeyConflictContext,
    /// 现在绑着的键码和修饰键；鼠标键和不绑都是 `KEY_UNBOUND`。
    bound: std::sync::Mutex<(i32, KeyModifier)>,
    /// 什么都没绑（绑着鼠标键时 `bound` 也是 `KEY_UNBOUND`，靠它分开）。
    unbound: AtomicBool,
}

/// 不绑的键码（照 26.3 `InputConstants.UNKNOWN`）。
pub const KEY_UNBOUND: i32 = -1;

impl KeyMapping {
    /// `name` 是语言键（`key.<模组>.<名字>`）；`default_key` 是 26.3 `InputConstants` 的键码（USB HID 用法码：W 26、E 8、K 14、左 Shift 225），
    /// [`KEY_UNBOUND`] 是不绑；`category` 是分类的 id（照 `KeyMapping.Category`，例如 `mymod:main`）。
    pub fn new(name: &str, default_key: i32, category: &str) -> Self {
        Self::build(name, default_key, 0, category, KeyModifier::None, KeyConflictContext::Universal)
    }

    /// 默认是鼠标键的按键（照 `InputConstants.Type.MOUSE`）：`button` 是 1 左、2 中、3 右、4 和 5 侧键。
    pub fn mouse(name: &str, button: i32, category: &str) -> Self {
        Self::build(name, KEY_UNBOUND, button, category, KeyModifier::None, KeyConflictContext::Universal)
    }

    /// 默认带的修饰键。注册以前调。
    pub fn modifier(self, m: KeyModifier) -> Self {
        let k = &self.0;
        Self::build(&k.name, k.default_key, k.default_mouse, &k.category, m, k.context)
    }

    /// 冲突上下文，不写是到处。注册以前调。
    pub fn context(self, c: KeyConflictContext) -> Self {
        let k = &self.0;
        Self::build(&k.name, k.default_key, k.default_mouse, &k.category, k.default_modifier, c)
    }

    fn build(name: &str, default_key: i32, default_mouse: i32, category: &str, default_modifier: KeyModifier, context: KeyConflictContext) -> Self {
        Self(Arc::new(KeyInner {
            name: name.to_owned(),
            default_key,
            category: category.to_owned(),
            clicks: AtomicU32::new(0),
            down: AtomicBool::new(false),
            default_mouse,
            default_modifier,
            context,
            bound: std::sync::Mutex::new((default_key, default_modifier)),
            unbound: AtomicBool::new(default_key == KEY_UNBOUND && default_mouse == 0),
        }))
    }

    /// 默认的鼠标键（1 左、2 中、3 右、4 和 5 侧键）；默认不是鼠标键时是 `None`。
    pub fn default_mouse(&self) -> Option<i32> {
        (self.0.default_mouse > 0).then_some(self.0.default_mouse)
    }

    /// 默认带的修饰键（照 `getDefaultKeyModifier`）。
    pub fn default_modifier(&self) -> KeyModifier {
        self.0.default_modifier
    }

    /// 照 `getKeyConflictContext`。
    pub fn conflict_context(&self) -> KeyConflictContext {
        self.0.context
    }

    /// 客户端用：玩家改绑以后告诉按键现在绑着什么；鼠标键和不绑给 [`KEY_UNBOUND`]，不绑时 `unbound` 是真。
    pub fn set_bound(&self, key: i32, m: KeyModifier, unbound: bool) {
        *self.0.bound.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = (key, m);
        self.0.unbound.store(unbound, Ordering::Relaxed);
    }

    /// 现在绑着的键码；鼠标键和不绑是 [`KEY_UNBOUND`]。
    pub fn bound_key(&self) -> i32 {
        self.0.bound.lock().unwrap_or_else(std::sync::PoisonError::into_inner).0
    }

    /// 玩家把它解绑了（照 `KeyMapping.isUnbound`）。
    pub fn is_unbound(&self) -> bool {
        self.0.unbound.load(Ordering::Relaxed)
    }

    /// 界面里的这次按键是不是这个按键（照 `isActiveAndMatches`）：键和修饰键都对，而且不是只在游戏里用的。
    pub fn matches(&self, k: &KeyInput) -> bool {
        let (key, m) = *self.0.bound.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        key != KEY_UNBOUND && key == k.key && self.0.context.is_active(true) && self.0.context.accepts(m, k.mods)
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    pub fn default_key(&self) -> i32 {
        self.0.default_key
    }

    pub fn category(&self) -> &str {
        &self.0.category
    }

    /// 分类标题的语言键：`key.category.<命名空间>.<路径>`（照 `Identifier.toLanguageKey("key.category")`）。
    pub fn category_title_key(&self) -> String {
        // Identifier.parse：没写命名空间的是 minecraft
        let (ns, path) = self.0.category.split_once(':').unwrap_or(("minecraft", &self.0.category));
        format!("key.category.{ns}.{}", path.replace('/', "."))
    }

    /// 有记着的点击就返回真并减一，没有就返回假（照 `KeyMapping.consumeClick`）。
    pub fn consume_click(&self) -> bool {
        self.0.clicks.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1)).is_ok()
    }

    /// 绑定的键现在是不是按着（照 `KeyMapping.isDown`）。
    pub fn is_down(&self) -> bool {
        self.0.down.load(Ordering::Acquire)
    }

    /// 客户端用：绑定的键按下了一次（照 `KeyMapping.click` 加 `setDown(true)`）。
    pub fn press(&self) {
        self.0.clicks.fetch_add(1, Ordering::AcqRel);
        self.0.down.store(true, Ordering::Release);
    }

    /// 客户端用：绑定的键松开了，或者打开了界面（照 `setDown(false)`、`releaseAll`）。
    pub fn release(&self) {
        self.0.down.store(false, Ordering::Release);
    }

    /// 两个句柄是不是同一个按键。
    pub fn same(&self, o: &KeyMapping) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

// ---------------- 画图接口（design.md D2） ----------------

/// 层和提示框组件画图用的接口（名字照 26.3 `GuiGraphicsExtractor` 的方法）。
///
/// 坐标是界面缩放以后的像素；颜色是 ARGB（照原版 `ARGB`），透明度乘进去，不透明的白色是 `0xFFFF_FFFF`。
/// 名字都是完整 id：贴图 `ns:path` 对应 jar 里的 `assets/<ns>/<path>`（例如 `appleskin:textures/icons.png`）；
/// 精灵 `ns:path` 对应 `assets/<ns>/textures/gui/sprites/<path>.png`（例如 `minecraft:hud/food_full`）。
/// 找不到的贴图不画，同一个名字只警告一次。
pub trait GuiGraphics {
    /// 界面缩放以后的宽。
    fn gui_width(&self) -> i32;
    /// 界面缩放以后的高。
    fn gui_height(&self) -> i32;
    /// 贴图文件的一块：画在 (x, y)、大小 width×height，取贴图里从 (u, v) 起同样大小的一块，贴图总大小 texture_width×texture_height
    /// （照 `blit(RenderPipeline, Identifier, int, int, float, float, int, int, int, int, int)`）。
    #[allow(clippy::too_many_arguments)]
    fn blit(&mut self, texture: &str, x: i32, y: i32, u: f32, v: f32, width: i32, height: i32, texture_width: i32, texture_height: i32, color: u32);
    /// GUI 精灵整张拉伸画在 (x, y)、大小 width×height（照 `blitSprite`）。
    fn blit_sprite(&mut self, sprite: &str, x: i32, y: i32, width: i32, height: i32, color: u32);
    /// 一段文字，左上角在 (x, y)（照 `text`）。
    fn text(&mut self, s: &str, x: i32, y: i32, color: u32, shadow: bool);
    /// 文字的宽（照 `Font.width`）。要可变借用：客户端第一次量一个字时要把字形放进图集。
    fn text_width(&mut self, s: &str) -> i32;
    /// 色块，从 (x0, y0) 到 (x1, y1)（照 `fill`）。
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32);
    /// 一叠物品的图标，16×16，带个数、耐久条这些（照 `renderItem` 加 `renderItemDecorations`）。默认不画。
    fn item(&mut self, _stack: &Stack, _x: i32, _y: i32) {}
    /// 一叠物品的提示框，鼠标在 (x, y)（照 `renderTooltip(Font, ItemStack, int, int)`）。默认不画。
    fn item_tooltip(&mut self, _stack: &Stack, _x: i32, _y: i32) {}
    /// 几行字的提示框，鼠标在 (x, y)，每行 (字, 颜色)（照 `setComponentTooltipForNextFrame`）。默认不画。
    fn tooltip(&mut self, _lines: &[(String, u32)], _x: i32, _y: i32) {}
    /// 一叠物品提示框里的几行，第一行是名字；`§o` 开头的是斜体（照 `Screen.getTooltipFromItem`）。默认只有名字。
    fn tooltip_lines(&mut self, stack: &Stack) -> Vec<(String, u32)> {
        vec![(self.item_name(stack), 0xFFFF_FFFF)]
    }
    /// 当前世界的配方。
    fn world_recipes(&self) -> crate::WorldRules {
        Default::default()
    }
    /// 服务端发来的附魔（照 `ClientLevel.registryAccess` 里的附魔注册表）。默认没有。
    fn enchantments(&self) -> std::sync::Arc<sim::enchantment::Enchantments> {
        Default::default()
    }
    /// 一件物品的立体样子，画在 `[x, y, 边长, 边长]` 里，物品本身 `size` 像素大，先绕 y 再绕 x 转 `rot`（[绕 x, 绕 y]，度）
    /// （照 `submitPictureInPictureRenderState`）。`id` 是这个控件的名字：一个名字只留一张图。默认不画。
    fn item_preview(&mut self, _id: &str, _stack: &Stack, _rect: [i32; 3], _size: f32, _rot: [f32; 2]) {}
    /// 精灵按九宫格画：四边 `border` 像素不拉伸（照 `blitNineSlicedSprite`，边框宽原版写在 `.mcmeta` 里）。默认整张拉伸。
    #[allow(clippy::too_many_arguments)]
    fn blit_nine_sliced(&mut self, sprite: &str, x: i32, y: i32, width: i32, height: i32, _border: f32, color: u32) {
        self.blit_sprite(sprite, x, y, width, height, color);
    }
    /// 这个按键现在绑着的键显示的名字（照 `KeyMapping.getTranslatedKeyMessage`）。默认是按键的语言键。
    fn key_name(&mut self, key: &KeyMapping) -> String {
        key.name().to_owned()
    }
    /// 物品现在的语言里的名字（照 `ItemStack.getHoverName`）。默认是它的 id。
    fn item_name(&mut self, stack: &Stack) -> String {
        stack.name().to_owned()
    }
    /// 界面缩放：一个界面像素是几个屏幕像素（照 `Window.getGuiScale`）。
    fn gui_scale(&self) -> f32 {
        1.0
    }
    /// 记下现在的变换（照 `pose().pushMatrix()`）；之后的画图都带着变换，[`pop_pose`](Self::pop_pose) 回到记下的。
    fn push_pose(&mut self) {}
    /// 照 `pose().popMatrix()`。
    fn pop_pose(&mut self) {}
    /// 往后画的都挪 (x, y)（照 `pose().translate(float, float)`）。
    fn pose_translate(&mut self, _x: f32, _y: f32) {}
    /// 往后画的都放大（照 `pose().scale(float, float)`）。
    fn pose_scale(&mut self, _x: f32, _y: f32) {}
    /// 往后画的都顺时针转（弧度，照 `pose().rotate(float)`）。转过的不受裁剪框管。
    fn pose_rotate(&mut self, _angle: f32) {}
    /// 只画框里的（照 `enableScissor`），一层一层套，和外面的取交集。
    fn enable_scissor(&mut self, _x0: i32, _y0: i32, _x1: i32, _y1: i32) {}
    /// 照 `disableScissor`。
    fn disable_scissor(&mut self) {}
    /// 画地图图块第 `layer` 层的一块：`r` 是画在哪（界面像素 x0 y0 x1 y1），`uv` 是取图块的哪块（像素 x0 y0 x1 y1）。
    /// 图块由 [`frame::RenderFrame::map_tiles`] 传上去。默认不画。
    fn blit_map_tile(&mut self, _layer: u32, _r: [f32; 4], _uv: [f32; 4], _color: u32) {}
    /// 一张地图物品（`id` 是它的编号）和上面玩家的箭头，边长 `size`（照 `map(MapRenderState)`）。默认不画。
    fn map(&mut self, _id: u32, _map: &dyn MapData, _x: i32, _y: i32, _size: i32) {}
    /// 界面里的一张地图：画面和展示框里也画的标记（旗帜、目标点，没有玩家的箭头）、标记的名字，从 (0, 0) 起 128×128
    /// （照 `GuiGraphicsExtractor.map`）；位置和大小用 [`push_pose`](Self::push_pose) 那一套。默认不画。
    fn framed_map(&mut self, _id: u32, _map: &dyn MapData) {}
    /// 翻译键 → 现在的语言里的字，`args` 依次填进 `%s`（照 `Component.translatable`）。没有这个键时返回键。
    fn translate(&mut self, key: &str, args: &[&str]) -> String {
        let _ = args;
        key.to_owned()
    }
    /// 往后画的都乘上这个不透明度（照 `RenderSystem.setShaderColor` 的 alpha），返回原来的，画完设回去。默认不管。
    fn set_alpha(&mut self, _alpha: f32) -> f32 {
        1.0
    }
    /// 一个单色的四边形，四个角依次给（照往 `GuiGraphics` 的缓冲里直接写四个顶点）。默认不画。
    fn fill_quad(&mut self, _corners: [(f32, f32); 4], _color: u32) {}
    /// 上下渐变的色块，从 (x0, y0) 到 (x1, y1)（照 `fillGradient`）。默认画成上面那种颜色。
    fn fill_gradient(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, top: u32, _bottom: u32) {
        self.fill(x0, y0, x1, y1, top);
    }
    /// 按宽折行（照 `Font.split`）。默认不折。
    fn split(&mut self, s: &str, _width: i32) -> Vec<String> {
        vec![s.to_owned()]
    }
}

/// 把 0..1 的不透明度乘进白色（照 `ARGB.white(float)`）。
pub fn white(alpha: f32) -> u32 {
    // ARGB.as8BitChannel：Mth.floor(value * 255)
    let a = (alpha.clamp(0.0, 1.0) * 255.0).floor() as u32;
    a << 24 | 0x00FF_FFFF
}

// ---------------- 玩家数据（design.md D8） ----------------

/// 只读的本地玩家数据（方法名照原版 `Player`、`FoodData`）。
pub trait LocalPlayer {
    /// `FoodData.getFoodLevel`。
    fn food_level(&self) -> i32;
    /// `FoodData.getSaturationLevel`。
    fn saturation(&self) -> f32;
    /// `FoodData.getExhaustionLevel`。
    fn exhaustion(&self) -> f32;
    fn health(&self) -> f32;
    fn max_health(&self) -> f32;
    fn absorption(&self) -> f32;
    fn main_hand(&self) -> Option<Stack>;
    fn off_hand(&self) -> Option<Stack>;
    /// 会不会受伤（照 `gameMode.canHurtPlayer`）：生存是真，创造、旁观是假。
    fn can_hurt(&self) -> bool;
    fn has_effect(&self, e: Effect) -> bool;
    /// 照 `Player.canEat(boolean)`。
    fn can_eat(&self, always: bool) -> bool;
    /// 世界难度是和平。
    fn peaceful(&self) -> bool;
    /// 游戏规则 `naturalRegeneration`。
    fn natural_regeneration(&self) -> bool;
    /// 玩家身上的数据附件（mod-client-render D6），模组用自己的附件键读。默认是空的（假玩家用）。
    fn attachments(&self) -> &crate::Attachments {
        render::no_attachments()
    }
    /// 按着潜行（照 `LocalPlayer.isShiftKeyDown`）。
    fn is_shift_key_down(&self) -> bool {
        false
    }
    /// 玩家身上的扩展（`Registrar::player_extension`），模组转成自己的类型读。默认没有（假玩家用）。
    fn extension(&self) -> Option<&dyn crate::player::PlayerExt> {
        None
    }
    /// 模组给玩家加的格子（`Registrar::player_slots`）。默认没有（假玩家用）。
    fn extra_slots(&self) -> Option<&crate::ExtraSlots> {
        None
    }
    /// 在哪、朝哪（`position`、`getYRot`）。默认是原点（假玩家用）。
    fn position(&self) -> (crate::DVec3, f32) {
        Default::default()
    }
    /// 主手是左手（`Player.getMainArm`）。默认是右手（假玩家用）。
    fn left_handed(&self) -> bool {
        false
    }
    /// 四个盔甲格：0 脚、1 腿、2 胸、3 头（`getItemBySlot`）。默认是空的（假玩家用）。
    fn armor(&self) -> [Option<Stack>; 4] {
        [const { None }; 4]
    }
    /// 正举着望远镜（`isScoping`）。
    fn is_scoping(&self) -> bool {
        false
    }
    /// 正按住用着模组的东西（`ItemUse::start_using`）：是不是副手、用了几刻。别人的只知道是哪只手，刻数是 0。
    fn using_item(&self) -> Option<(bool, u32)> {
        None
    }
    /// 是不是坐在这台机器前的人（照 `isLocalPlayer`）；画联机的别人时是假。
    fn is_local(&self) -> bool {
        true
    }
    /// 旁观者模式（`isSpectator`）。
    fn is_spectator(&self) -> bool {
        false
    }
    /// 世界的情况：不在世界里、调用的地方拿不到时是 `None`。
    fn level(&self) -> Option<&dyn ClientLevel> {
        None
    }
}

/// 只读的客户端世界（方法名照原版 `ClientLevel`）。
pub trait ClientLevel {
    /// 世界的时刻，第 0 刻是早上 6 点（`getDayTime`）。
    fn day_time(&self) -> f64;
    /// 世界一共走了多少刻（`getGameTime`），不跟着 `/time` 变。默认是 0（假世界用）。
    fn game_time(&self) -> u64 {
        0
    }
    /// 世界出生点（`getSharedSpawnPos`）。
    fn shared_spawn_pos(&self) -> crate::DVec3;
    /// 一张地图物品的图（`MapItem.getSavedData`）；`id` 是 [`Stack::tag`](crate::Stack)。
    fn map_data(&self, id: u32) -> Option<&dyn MapData>;
}

/// 服务端发来的一张地图物品的图（照 `MapItemSavedData` 客户端那份）。交给 [`GuiGraphics::map`]、
/// [`GuiGraphics::framed_map`] 画。
pub trait MapData: Send + Sync {
    /// 128×128，一个字节一个像素。
    fn pixels(&self) -> &[u8];
    /// 改过几次。
    fn version(&self) -> u32;
    /// 一个像素是 2 的几次方格，0～4。
    fn scale(&self) -> u8;
    /// 锁住了，不再画。
    fn locked(&self) -> bool;
    fn decorations(&self) -> Vec<MapDecoration>;
    /// 第几个标记的名字（起过名的旗帜）。
    fn decoration_name(&self, _index: usize) -> Option<String> {
        None
    }
}

/// 地图上的一个标记（照 `MapDecoration`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapDecoration {
    /// 种类的编号。
    pub ty: u32,
    /// -128～127 对应地图的一边到另一边。
    pub x: i8,
    pub y: i8,
    /// 朝向，0～15，一格 22.5 度。
    pub rot: u8,
}

pub mod render;

// ---------------- HUD 层（design.md D4） ----------------

/// 原版血条层的 id（照 NeoForge `VanillaGuiLayers.PLAYER_HEALTH`）。
pub const PLAYER_HEALTH: &str = "minecraft:player_health";
/// 原版饥饿条层的 id（照 NeoForge `VanillaGuiLayers.FOOD_LEVEL`）。
pub const FOOD_LEVEL: &str = "minecraft:food_level";

/// 每帧画层时给层的东西。
pub struct LayerCtx<'a> {
    /// 这一帧的部分刻（0..1）。
    pub partial_tick: f32,
    /// 界面的刻数（照 `Gui.getGuiTicks`）。
    pub gui_ticks: u32,
    pub player: &'a dyn LocalPlayer,
    /// 左边一摞状态条现在的高度（照 NeoForge `Hud.leftHeight`，每帧从 39 开始）；层可以改，后面的层拿到改过的。
    pub left_height: i32,
    /// 右边的（照 `Hud.rightHeight`）。
    pub right_height: i32,
}

/// 一个 HUD 层（照 NeoForge `GuiLayer.render`）。
pub type Layer = Box<dyn for<'a> Fn(&mut dyn GuiGraphics, &mut LayerCtx<'a>) + Send + Sync>;

/// 层的顺序表里的一项：原版层的 `layer` 是 `None`，由客户端自己画。
pub struct LayerEntry {
    pub id: String,
    pub layer: Option<Layer>,
}

// ---------------- 容器界面的鼠标事件（design.md D5） ----------------

/// 鼠标键的编号（照 26.3 `MouseButtonInfo`）：1 左、2 中、3 右。
pub const MOUSE_LEFT: i32 = 1;
pub const MOUSE_MIDDLE: i32 = 2;
pub const MOUSE_RIGHT: i32 = 3;

/// 按下、松开、拖动事件（照 NeoForge `ScreenEvent.MouseButtonPressed.Pre`、`MouseButtonReleased.Pre`、`MouseDragged.Pre`）。
/// 位置是界面缩放以后的像素。
pub struct MouseButtonEvent {
    pub x: f64,
    pub y: f64,
    /// 照 26.3 `MouseButtonInfo`：1 左、2 中、3 右。
    pub button: i32,
    pub shift: bool,
    cancelled: bool,
}

impl MouseButtonEvent {
    pub fn new(x: f64, y: f64, button: i32, shift: bool) -> Self {
        Self { x, y, button, shift, cancelled: false }
    }

    /// 取消：界面不再处理这一下，后面的处理器也不再调（照 `ICancellableEvent.setCanceled(true)`）。
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

/// 滚轮事件（照 NeoForge `ScreenEvent.MouseScrolled.Post`），界面自己没用掉这次滚动时才触发，不能取消。
pub struct MouseScrollEvent {
    pub x: f64,
    pub y: f64,
    /// 滚动量，往上滚是正的。
    pub scroll_y: f64,
    pub shift: bool,
}

/// 容器界面（照 26.3 `AbstractContainerScreen`、`AbstractContainerMenu`、`Slot`；方法是 Mouse Tweaks 的 `IGuiScreenHandler` 用到的那些）。
/// 格子按界面里的编号（`menu.slots` 的下标）。
pub trait ContainerScreen {
    /// 格子总数。
    fn slot_count(&self) -> usize;
    /// 位置 (x, y) 下面是哪一格；不在格子上是 `None`。
    fn slot_under_mouse(&self, x: f64, y: f64) -> Option<usize>;
    /// 这一格的纵坐标（照 `Slot.y`，越往下越大）。只用来比上下。
    fn slot_y(&self, slot: usize) -> i32;
    /// 一格里的物品。
    fn stack(&self, slot: usize) -> Option<Stack>;
    /// 手上拿着的物品（照 `menu.getCarried`）。
    fn carried(&self) -> Option<Stack>;
    /// 这一格最多能放几个这种物品（照 `Slot.getMaxStackSize(ItemStack)`）。
    fn max_stack_size(&self, slot: usize, stack: &Stack) -> i32;
    /// 这种物品能不能放进这一格（照 `Slot.mayPlace`）。
    fn may_place(&self, slot: usize, stack: &Stack) -> bool;
    /// 是不是玩家物品栏的格子（`slot.container instanceof Inventory`）。
    fn is_player_inventory(&self, slot: usize) -> bool;
    /// 是不是只出不进的结果格（工作台、熔炉的结果格这类）。
    fn is_crafting_output(&self, slot: usize) -> bool;
    /// 是不是模组不该碰的格子（创造模式的物品网格、摧毁格）。
    fn is_ignored(&self, slot: usize) -> bool;
    /// 点一格，结果和玩家用鼠标点这一格一样（照 `slotClicked(slot, index, button, PICKUP 或 QUICK_MOVE)`）。
    /// `button` 照 `AbstractContainerMenu.clicked` 的 `buttonNum`：0 左键、1 右键；`shift` 为真时是 Shift 点（QUICK_MOVE）。
    fn click_slot(&mut self, slot: usize, button: i32, shift: bool);
    /// 取消这一次右键拖的"松手才平分"（照 Mouse Tweaks `IGuiScreenHandler.disableRMBDraggingFunctionality`）。
    fn disable_rmb_dragging(&mut self);
    /// 合成格现在能合出什么（openspec 变更 polymorph-mod，design.md D2）；不是工作台、生存物品栏时是 `None`。
    fn crafting_results(&self) -> Option<CraftingResults> {
        None
    }
    /// 选 [`CraftingResults::list`] 里的第 `i` 样，结果格变成它；没有这一样时什么也不做。
    fn select_crafting_result(&mut self, _i: usize) {}
    /// 按钮按下的声音（照 `AbstractWidget.playDownSound`）。
    fn play_down_sound(&mut self) {}
}

/// 合成格现在能合出的东西（本项目自己的口子；1.2.0 的多态合成用 Mixin 和自己的网络包拿）。
#[derive(Clone, Debug, PartialEq)]
pub struct CraftingResults {
    /// 结果格左上角在屏幕上的位置（`leftPos + slot.x`、`topPos + slot.y`）。
    pub x: i32,
    pub y: i32,
    /// 能合出来的几样，不重样；摆的东西合不出时是空的。
    pub list: Vec<Stack>,
    /// 现在结果格里的是第几样。
    pub selected: Option<usize>,
}

/// 容器界面这一帧画完了（照 NeoForge `ScreenEvent.Render.Post`，界面是 `AbstractContainerScreen` 时）。
pub struct ContainerRender {
    pub mouse_x: i32,
    pub mouse_y: i32,
    /// 同 [`ContainerScreen::crafting_results`]。
    pub crafting: Option<CraftingResults>,
}

/// 容器界面画完以后的处理器。
pub type ContainerRenderHandler = Box<dyn Fn(&mut dyn GuiGraphics, &ContainerRender) + Send + Sync>;

/// 按下、松开、拖动的处理器。
pub type MouseButtonHandler = Box<dyn Fn(&mut MouseButtonEvent, &mut dyn ContainerScreen) + Send + Sync>;
/// 滚轮的处理器。
pub type MouseScrollHandler = Box<dyn Fn(&mut MouseScrollEvent, &mut dyn ContainerScreen) + Send + Sync>;

// ---------------- 提示框组件（design.md D6） ----------------

/// 提示框里的一块内容（照 26.3 `ClientTooltipComponent`）。
pub trait ClientTooltipComponent {
    /// 高（照 `getHeight(Font)`）。
    fn height(&self) -> i32;
    /// 宽（照 `getWidth(Font)`）。
    fn width(&self, g: &mut dyn GuiGraphics) -> i32;
    /// 画，(x, y) 是这块内容的左上角（照 `extractImage`）。
    fn render(&self, g: &mut dyn GuiGraphics, x: i32, y: i32);
}

/// 收集物品提示框内容的事件（照 NeoForge `RenderTooltipEvent.GatherComponents`）：处理器用 [`add`](Self::add) 在文字行后面追加组件。
pub struct GatherTooltip {
    /// 鼠标指着的物品。
    pub stack: Stack,
    /// Shift 是不是按着。
    pub shift: bool,
    components: Vec<Box<dyn ClientTooltipComponent>>,
}

impl GatherTooltip {
    pub fn new(stack: Stack, shift: bool) -> Self {
        Self { stack, shift, components: Vec::new() }
    }

    /// 在文字行（和已经追加的组件）后面追加一块。
    pub fn add(&mut self, c: Box<dyn ClientTooltipComponent>) {
        self.components.push(c);
    }

    /// 追加的组件，按追加的先后。
    pub fn components(&self) -> &[Box<dyn ClientTooltipComponent>] {
        &self.components
    }

    /// 拿走追加的组件。
    pub fn into_components(self) -> Vec<Box<dyn ClientTooltipComponent>> {
        self.components
    }
}

/// 提示框处理器。
pub type TooltipHandler = Box<dyn Fn(&mut GatherTooltip) + Send + Sync>;

// ---------------- 客户端每刻（design.md D7） ----------------

/// 客户端每刻事件（照 NeoForge `ClientTickEvent.Post`）：世界每走一刻一次，在这一刻的世界更新和玩家每刻事件之后。
pub struct ClientTick<'a> {
    pub player: &'a dyn LocalPlayer,
}

/// 客户端每刻处理器。
pub type TickHandler = Box<dyn for<'a> Fn(&ClientTick<'a>) + Send + Sync>;

// ---------------- 注册的内容（design.md D1） ----------------

/// 完整层顺序里的一项。
struct OrderEntry {
    id: String,
    kind: OrderKind,
}

enum OrderKind {
    Vanilla,
    /// 旧方法插的，层在 `ClientContent::layers` 里。
    Old,
    New(Layer),
}

/// 模组注册的全部客户端内容，存在事件总线的扩展槽里。初始化结束后不再变化。
pub struct ClientContent {
    keys: Vec<KeyMapping>,
    layers: Vec<LayerEntry>,
    /// 完整的层顺序（mod-client-events D6）：24 个原版层、旧方法插的层、新方法插的层。
    order: Vec<OrderEntry>,
    mouse_pressed: Vec<MouseButtonHandler>,
    mouse_released: Vec<MouseButtonHandler>,
    mouse_dragged: Vec<MouseButtonHandler>,
    mouse_scrolled: Vec<MouseScrollHandler>,
    container_render: Vec<ContainerRenderHandler>,
    gather_tooltip: Vec<TooltipHandler>,
    client_tick: Vec<TickHandler>,
    preset_editors: preset_editor::PresetEditors,
    map_sources: map_source::MapSources,
    camera: camera::CameraSlot,
    overlays: overlay::Overlays,
    side_panel: side_panel::Panel,
}

impl Default for ClientContent {
    /// 没有模组注册时的样子：层的顺序表只有原版的血条和饥饿条，别的都空。
    fn default() -> Self {
        let vanilla = |id: &str| LayerEntry { id: id.to_owned(), layer: None };
        Self {
            keys: Vec::new(),
            layers: vec![vanilla(PLAYER_HEALTH), vanilla(FOOD_LEVEL)],
            order: gui_layer::VANILLA_LAYERS.iter().map(|id| OrderEntry { id: (*id).to_owned(), kind: OrderKind::Vanilla }).collect(),
            mouse_pressed: Vec::new(),
            mouse_released: Vec::new(),
            mouse_dragged: Vec::new(),
            mouse_scrolled: Vec::new(),
            container_render: Vec::new(),
            gather_tooltip: Vec::new(),
            client_tick: Vec::new(),
            preset_editors: Default::default(),
            map_sources: Default::default(),
            camera: Default::default(),
            overlays: Default::default(),
            side_panel: Default::default(),
        }
    }
}

impl ClientContent {
    /// 事件总线里的客户端内容；没有模组注册过时给一份共用的空的（只有原版的两个层）。
    pub fn of(hooks: &Hooks) -> &ClientContent {
        static EMPTY: std::sync::LazyLock<ClientContent> = std::sync::LazyLock::new(ClientContent::default);
        hooks.ext::<ClientContent>().unwrap_or(&EMPTY)
    }

    /// 模组登记的第一人称镜头。
    pub fn camera(&self) -> Option<&dyn camera::CameraController> {
        self.camera.get()
    }

    /// 注册的按键，按注册先后。
    pub fn keys(&self) -> &[KeyMapping] {
        &self.keys
    }

    /// 层的顺序表，先画的在前。
    pub fn layers(&self) -> &[LayerEntry] {
        &self.layers
    }

    /// 层的 id，先画的在前。
    pub fn layer_ids(&self) -> Vec<&str> {
        self.layers.iter().map(|l| l.id.as_str()).collect()
    }

    /// 有没有模组注册的层（没有时客户端走原来的画法）。
    pub fn has_mod_layers(&self) -> bool {
        self.layers.iter().any(|l| l.layer.is_some())
    }

    pub fn has_mouse_handlers(&self) -> bool {
        !(self.mouse_pressed.is_empty() && self.mouse_released.is_empty() && self.mouse_dragged.is_empty() && self.mouse_scrolled.is_empty())
    }

    pub fn has_tooltip_handlers(&self) -> bool {
        !self.gather_tooltip.is_empty()
    }

    pub fn has_tick_handlers(&self) -> bool {
        !self.client_tick.is_empty()
    }

    /// 世界预设的选项（earth-mod design.md D4）。
    pub fn preset_editors(&self) -> &preset_editor::PresetEditors {
        &self.preset_editors
    }

    /// 盖在容器界面上的几层（jei-mod design.md D1）。
    pub fn overlays(&self) -> &overlay::Overlays {
        &self.overlays
    }

    /// 物品栏旁边的面板（curios-mod design.md D4）。
    pub fn side_panel(&self) -> Option<&dyn side_panel::SidePanel> {
        self.side_panel.get()
    }

    /// 地图的数据来源（earth-mod design.md D5）。
    pub fn map_sources(&self) -> &map_source::MapSources {
        &self.map_sources
    }

    /// 加一个按键；同名的已经有了返回 `Err`（报错含名字）。
    pub fn add_key(&mut self, key: KeyMapping) -> Result<KeyMapping, String> {
        if self.keys.iter().any(|k| k.name() == key.name()) {
            return Err(format!("按键 {} 已经注册过了（两个按键同名）", key.name()));
        }
        self.keys.push(key.clone());
        Ok(key)
    }

    /// 把层插在 `other` 后面一位（`above`）或所在的位置（`!above`），照 `RegisterGuiLayersEvent.register` 的 `index + 1` 和 `index`。
    /// 参照找不到、id 已经有了返回 `Err`（报错含那个名字）。
    pub fn add_layer(&mut self, other: &str, id: &str, above: bool, layer: Layer) -> Result<(), String> {
        if self.order.iter().any(|l| l.id == id) {
            return Err(format!("HUD 层 {id} 已经注册过了"));
        }
        let Some(at) = self.layers.iter().position(|l| l.id == other) else {
            return Err(format!("HUD 层 {id} 的参照 {other} 不是能当参照的层（只能是 {PLAYER_HEALTH}、{FOOD_LEVEL} 和已经注册的模组层）"));
        };
        self.layers.insert(at + above as usize, LayerEntry { id: id.to_owned(), layer: Some(layer) });
        if let Some(at) = self.order.iter().position(|l| l.id == other) {
            self.order.insert(at + above as usize, OrderEntry { id: id.to_owned(), kind: OrderKind::Old });
        }
        Ok(())
    }

    /// 把层插在完整顺序里（mod-client-events D6），每个原版层都能当锚点。锚点找不到、id 已经有了返回 `Err`（报错含那个名字）。
    pub fn add_layer_at(&mut self, at: gui_layer::LayerAt, id: &str, layer: Layer) -> Result<(), String> {
        use gui_layer::LayerAt;
        if self.order.iter().any(|l| l.id == id) {
            return Err(format!("HUD 层 {id} 已经注册过了"));
        }
        let find = |o: &str| self.order.iter().position(|l| l.id == o).ok_or_else(|| format!("HUD 层 {id} 的参照 {o} 不存在"));
        let i = match at {
            LayerAt::Above(o) => find(o)? + 1,
            LayerAt::Below(o) => find(o)?,
            LayerAt::AboveAll => self.order.len(),
            LayerAt::BelowAll => 0,
        };
        self.order.insert(i, OrderEntry { id: id.to_owned(), kind: OrderKind::New(layer) });
        Ok(())
    }

    /// 完整的层顺序，先画的在前：(id, 模组层)；原版的层没有第二项，由客户端自己画。
    pub fn full_layers(&self) -> impl Iterator<Item = (&str, Option<&Layer>)> {
        self.order.iter().map(|l| {
            let f = match &l.kind {
                OrderKind::Vanilla => None,
                OrderKind::New(f) => Some(f),
                OrderKind::Old => self.layers.iter().find(|o| o.id == l.id).and_then(|o| o.layer.as_ref()),
            };
            (l.id.as_str(), f)
        })
    }

    /// 这一层是不是用旧方法（[`add_layer`](Self::add_layer)）插的：隐藏界面时不调用。
    pub fn is_old_layer(&self, id: &str) -> bool {
        self.order.iter().any(|l| l.id == id && matches!(l.kind, OrderKind::Old))
    }

    /// 有没有用 [`add_layer_at`](Self::add_layer_at) 插的层。
    pub fn has_new_layers(&self) -> bool {
        self.order.iter().any(|l| matches!(l.kind, OrderKind::New(_)))
    }

    /// 按下事件；返回真表示被取消了（界面不再处理）。
    pub fn fire_mouse_pressed(&self, ev: &mut MouseButtonEvent, screen: &mut dyn ContainerScreen) -> bool {
        fire_cancellable(&self.mouse_pressed, ev, screen)
    }

    /// 松开事件；返回真表示被取消了。
    pub fn fire_mouse_released(&self, ev: &mut MouseButtonEvent, screen: &mut dyn ContainerScreen) -> bool {
        fire_cancellable(&self.mouse_released, ev, screen)
    }

    /// 拖动事件；返回真表示被取消了。
    pub fn fire_mouse_dragged(&self, ev: &mut MouseButtonEvent, screen: &mut dyn ContainerScreen) -> bool {
        fire_cancellable(&self.mouse_dragged, ev, screen)
    }

    /// 滚轮事件（界面没用掉这次滚动时调）。
    pub fn fire_mouse_scrolled(&self, ev: &mut MouseScrollEvent, screen: &mut dyn ContainerScreen) {
        for f in &self.mouse_scrolled {
            f(ev, screen);
        }
    }

    /// 有没有模组要在容器界面上画东西。
    pub fn has_container_render(&self) -> bool {
        !self.container_render.is_empty()
    }

    /// 容器界面画完了。
    pub fn fire_container_render(&self, g: &mut dyn GuiGraphics, ev: &ContainerRender) {
        for f in &self.container_render {
            f(g, ev);
        }
    }

    /// 收集提示框组件。
    pub fn fire_gather_tooltip(&self, ev: &mut GatherTooltip) {
        for f in &self.gather_tooltip {
            f(ev);
        }
    }

    /// 客户端每刻。
    pub fn fire_client_tick(&self, ev: &ClientTick) {
        for f in &self.client_tick {
            f(ev);
        }
    }
}

/// 按顺序调，取消以后后面的不再调（NeoForge 的监听默认不收已取消的事件）。返回是不是取消了。
fn fire_cancellable(list: &[MouseButtonHandler], ev: &mut MouseButtonEvent, screen: &mut dyn ContainerScreen) -> bool {
    for f in list {
        if ev.is_cancelled() {
            break;
        }
        f(ev, screen);
    }
    ev.is_cancelled()
}

fn add_layer_or_error(r: &mut Registrar, other: &str, id: &str, above: bool, layer: Layer) {
    if let Err(e) = r.ext::<ClientContent>().add_layer(other, id, above, layer) {
        let m = r.mod_id();
        r.error(format!("模组 {m}：{e}"));
    }
}

// ---------------- 注册（design.md D1） ----------------

/// 给 [`Registrar`] 加上注册客户端内容的方法（`use modapi::client::ClientRegistrar;`）。出错时用 [`Registrar::error`] 报，启动失败。
pub trait ClientRegistrar {
    /// 注册按键，返回同一个按键的句柄（照 `RegisterKeyMappingsEvent.register`）。两个按键同名时启动失败，报错含名字。
    fn register_key_mapping(&mut self, key: KeyMapping) -> KeyMapping;
    /// 把层 `id` 注册在 `other` 上面（后画，照 `RegisterGuiLayersEvent.registerAbove`）。
    fn register_layer_above(&mut self, other: &str, id: &str, layer: impl for<'a> Fn(&mut dyn GuiGraphics, &mut LayerCtx<'a>) + Send + Sync + 'static);
    /// 把层 `id` 注册在 `other` 下面（先画，照 `registerBelow`）。
    fn register_layer_below(&mut self, other: &str, id: &str, layer: impl for<'a> Fn(&mut dyn GuiGraphics, &mut LayerCtx<'a>) + Send + Sync + 'static);
    /// 容器界面的按下事件（照 `ScreenEvent.MouseButtonPressed.Pre`）。
    fn on_mouse_pressed(&mut self, f: impl Fn(&mut MouseButtonEvent, &mut dyn ContainerScreen) + Send + Sync + 'static);
    /// 容器界面的松开事件（照 `ScreenEvent.MouseButtonReleased.Pre`）。
    fn on_mouse_released(&mut self, f: impl Fn(&mut MouseButtonEvent, &mut dyn ContainerScreen) + Send + Sync + 'static);
    /// 容器界面的拖动事件（照 `ScreenEvent.MouseDragged.Pre`）。
    fn on_mouse_dragged(&mut self, f: impl Fn(&mut MouseButtonEvent, &mut dyn ContainerScreen) + Send + Sync + 'static);
    /// 容器界面的滚轮事件（照 `ScreenEvent.MouseScrolled.Post`）。
    fn on_mouse_scrolled(&mut self, f: impl Fn(&mut MouseScrollEvent, &mut dyn ContainerScreen) + Send + Sync + 'static);
    /// 容器界面画完以后（照 `ScreenEvent.Render.Post`）。
    fn on_container_render(&mut self, f: impl Fn(&mut dyn GuiGraphics, &ContainerRender) + Send + Sync + 'static);
    /// 物品提示框收集内容（照 `RenderTooltipEvent.GatherComponents`）。
    fn on_gather_tooltip(&mut self, f: impl Fn(&mut GatherTooltip) + Send + Sync + 'static);
    /// 客户端每刻（照 `ClientTickEvent.Post`）。
    fn on_client_tick(&mut self, f: impl for<'a> Fn(&ClientTick<'a>) + Send + Sync + 'static);
    /// 世界预设自己的新建世界选项（照 `RegisterPresetEditorsEvent.register`）。
    fn register_preset_editor(&mut self, preset: world::Identifier, editor: impl preset_editor::PresetEditor + 'static);
    /// 某种生成器的世界，地图的边界、经纬度、底图、地名从哪来（本项目自己的口子）。
    fn register_map_source(&mut self, generator: world::Identifier, f: map_source::MapSourceFactory);
    /// 管第一人称的镜头（本项目自己的口子，见 [`camera`]）；登记两次时启动失败。
    fn register_camera_controller(&mut self, c: impl camera::CameraController + 'static);
    /// 盖在容器界面上的一层（本项目自己的口子，见 [`overlay`]）。
    fn register_container_overlay(&mut self, o: impl overlay::ContainerOverlay + 'static);
    /// 物品栏旁边的面板（本项目自己的口子，见 [`side_panel`]）；登记两次时启动失败。
    fn register_side_panel(&mut self, p: impl side_panel::SidePanel + 'static);
}

impl ClientRegistrar for Registrar<'_> {
    fn register_key_mapping(&mut self, key: KeyMapping) -> KeyMapping {
        match self.ext::<ClientContent>().add_key(key.clone()) {
            Ok(k) => k,
            Err(e) => {
                let m = self.mod_id();
                self.error(format!("模组 {m}：{e}"));
                key
            }
        }
    }

    fn register_layer_above(&mut self, other: &str, id: &str, layer: impl for<'a> Fn(&mut dyn GuiGraphics, &mut LayerCtx<'a>) + Send + Sync + 'static) {
        add_layer_or_error(self, other, id, true, Box::new(layer));
    }

    fn register_layer_below(&mut self, other: &str, id: &str, layer: impl for<'a> Fn(&mut dyn GuiGraphics, &mut LayerCtx<'a>) + Send + Sync + 'static) {
        add_layer_or_error(self, other, id, false, Box::new(layer));
    }

    fn on_mouse_pressed(&mut self, f: impl Fn(&mut MouseButtonEvent, &mut dyn ContainerScreen) + Send + Sync + 'static) {
        self.ext::<ClientContent>().mouse_pressed.push(Box::new(f));
    }

    fn on_mouse_released(&mut self, f: impl Fn(&mut MouseButtonEvent, &mut dyn ContainerScreen) + Send + Sync + 'static) {
        self.ext::<ClientContent>().mouse_released.push(Box::new(f));
    }

    fn on_mouse_dragged(&mut self, f: impl Fn(&mut MouseButtonEvent, &mut dyn ContainerScreen) + Send + Sync + 'static) {
        self.ext::<ClientContent>().mouse_dragged.push(Box::new(f));
    }

    fn on_mouse_scrolled(&mut self, f: impl Fn(&mut MouseScrollEvent, &mut dyn ContainerScreen) + Send + Sync + 'static) {
        self.ext::<ClientContent>().mouse_scrolled.push(Box::new(f));
    }

    fn on_container_render(&mut self, f: impl Fn(&mut dyn GuiGraphics, &ContainerRender) + Send + Sync + 'static) {
        self.ext::<ClientContent>().container_render.push(Box::new(f));
    }

    fn on_gather_tooltip(&mut self, f: impl Fn(&mut GatherTooltip) + Send + Sync + 'static) {
        self.ext::<ClientContent>().gather_tooltip.push(Box::new(f));
    }

    fn on_client_tick(&mut self, f: impl for<'a> Fn(&ClientTick<'a>) + Send + Sync + 'static) {
        self.ext::<ClientContent>().client_tick.push(Box::new(f));
    }

    fn register_preset_editor(&mut self, preset: world::Identifier, editor: impl preset_editor::PresetEditor + 'static) {
        self.ext::<ClientContent>().preset_editors.register(preset, Box::new(editor));
    }

    fn register_map_source(&mut self, generator: world::Identifier, f: map_source::MapSourceFactory) {
        self.ext::<ClientContent>().map_sources.register(generator, f);
    }

    fn register_container_overlay(&mut self, o: impl overlay::ContainerOverlay + 'static) {
        self.ext::<ClientContent>().overlays.add(Box::new(o));
    }

    fn register_side_panel(&mut self, p: impl side_panel::SidePanel + 'static) {
        let m = self.mod_id();
        if let Err(e) = self.ext::<ClientContent>().side_panel.register(m, Box::new(p)) {
            self.error(e);
        }
    }

    fn register_camera_controller(&mut self, c: impl camera::CameraController + 'static) {
        let m = self.mod_id();
        if let Err(e) = self.ext::<ClientContent>().camera.register(m, Box::new(c)) {
            self.error(e);
        }
    }
}

/// 流体的画面（mod-fluids design.md D6）。
pub mod fluid;
/// 模型层定义和烘焙（mod-entities design.md D9）。
pub mod model;
/// 实体渲染器的登记和渲染状态（mod-entities design.md D9）。
pub mod entity;
/// 粒子的样子（mod-effects-particles design.md D9）。
pub mod particle;
/// 菜单的界面（mod-menus design.md D3）。
pub mod menu;
/// 方块实体渲染器（mod-menus design.md D10）。
pub mod block_entity;
pub mod thrown;
/// 客户端事件总线（mod-client-events design.md D2）。
pub mod event;
/// 模组自己的界面（mod-client-events design.md D5）。
pub mod screen;
/// 修饰键、冲突上下文（mod-client-events design.md D7）。
pub mod key;
/// 完整的 HUD 层顺序（mod-client-events design.md D6）。
pub mod gui_layer;
/// 世界渲染阶段（mod-client-events design.md D8）。
pub mod level_stage;
/// 世界预设的新建世界选项（earth-mod design.md D4）。
pub mod preset_editor;
/// 地图的数据来源（earth-mod design.md D5）。
pub mod map_source;
/// 玩家模型的动作（parcool-mod design.md D2）。
pub mod animation;
/// 第一人称的镜头（realcamera-mod design.md D1）。
pub mod camera;

pub mod edit_box;
/// 盖在容器界面上的一层（jei-mod design.md D1）。
pub mod overlay;
/// 配方查看里的一类配方怎么摆（jei-mod design.md D2）。
pub mod recipe_view;
/// 按一叠物品的内容选模型和颜色（规格 mod-item-models）。
pub mod item_model;
/// 物品栏旁边的面板（curios-mod design.md D4）。
pub mod side_panel;

pub mod cli;
pub mod foliage;
pub mod frame;

pub mod actions;
pub mod baked;
pub mod geometry;
pub mod geo_model;
pub mod models;
pub mod item_decoration;
pub mod client_frame;
pub mod viewport;
pub mod special_model;
pub mod sub_level;
pub mod map_like;
pub mod worn;
pub mod input;

pub mod texture;

#[cfg(test)]
mod tests {
    use super::*;

    fn nop() -> Layer {
        Box::new(|_, _| {})
    }

    #[test]
    fn insert_first_and_last() {
        let mut c = ClientContent::default();
        c.add_layer(PLAYER_HEALTH, "m:first", false, nop()).unwrap();
        c.add_layer(FOOD_LEVEL, "m:last", true, nop()).unwrap();
        assert_eq!(c.layer_ids(), ["m:first", PLAYER_HEALTH, FOOD_LEVEL, "m:last"]);
        assert!(c.has_mod_layers());
    }

    #[test]
    fn insert_several_in_a_row() {
        let mut c = ClientContent::default();
        for id in ["m:a", "m:b", "m:c"] {
            c.add_layer(PLAYER_HEALTH, id, true, nop()).unwrap();
        }
        // 每次都插在血条后面一位：后插的在前
        assert_eq!(c.layer_ids(), [PLAYER_HEALTH, "m:c", "m:b", "m:a", FOOD_LEVEL]);
        for id in ["m:x", "m:y"] {
            c.add_layer(FOOD_LEVEL, id, false, nop()).unwrap();
        }
        // 每次都插在饥饿条所在的位置：先插的在前
        assert_eq!(c.layer_ids(), [PLAYER_HEALTH, "m:c", "m:b", "m:a", "m:x", "m:y", FOOD_LEVEL]);
    }

    #[test]
    fn errors_name_the_layer() {
        let mut c = ClientContent::default();
        let e = c.add_layer("minecraft:hotbar", "m:a", true, nop()).unwrap_err();
        assert!(e.contains("minecraft:hotbar"), "{e}");
        c.add_layer(FOOD_LEVEL, "m:a", true, nop()).unwrap();
        let e = c.add_layer(FOOD_LEVEL, "m:a", true, nop()).unwrap_err();
        assert!(e.contains("m:a"), "{e}");
        assert_eq!(c.layer_ids(), [PLAYER_HEALTH, FOOD_LEVEL, "m:a"], "出错的不插");
    }

    #[test]
    fn key_clicks_and_title() {
        let k = KeyMapping::new("key.m.ping", 14, "m:main");
        assert_eq!(k.category_title_key(), "key.category.m.main");
        assert!(!k.consume_click());
        k.press();
        k.press();
        assert!(k.is_down());
        k.release();
        assert!(!k.is_down());
        assert!(k.consume_click() && k.consume_click() && !k.consume_click());
        let mut c = ClientContent::default();
        c.add_key(k.clone()).unwrap();
        let e = c.add_key(KeyMapping::new("key.m.ping", 15, "m:main")).err().unwrap();
        assert!(e.contains("key.m.ping"), "{e}");
    }

    #[test]
    fn white_alpha() {
        assert_eq!(white(1.0), 0xFFFF_FFFF);
        assert_eq!(white(0.0), 0x00FF_FFFF);
        assert_eq!(white(0.5) >> 24, 127);
    }
}
