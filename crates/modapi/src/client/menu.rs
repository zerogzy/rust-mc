//! 菜单的界面（openspec 变更 mod-menus，design.md D3）。
//!
//! 照 NeoForge 26.3 `RegisterMenuScreensEvent.register`、原版 `MenuScreens`、`AbstractContainerScreen`（`imageWidth`、`imageHeight`、
//! `titleLabelX`、`titleLabelY`、`inventoryLabelX`、`inventoryLabelY`）。格子的位置在菜单类型里（[`crate::MenuType`]）。

use super::{GuiGraphics, MapData};
use crate::{Hooks, IVec3, Kind, MenuKey, MenuTypes, Registrar, Slot};
use sim::block_entity::BlockEntityData;
use std::sync::Arc;

/// 这一帧画的是哪一半。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuPart {
    /// 格子下面的：背景。鼠标位置（界面缩放以后的像素）和部分刻。
    Below { mouse: (i32, i32), partial: f32 },
    /// 格子上面的：标题。同一帧里总在 `Below` 之后。
    Above,
}

/// 自己画的界面（compat-bridge-3 design.md D6，照 26.3 `AbstractContainerScreen`）。一次只开着一个，问的都是开着的那个。
/// 格子、手上拿的东西和提示框还是引擎画。
pub trait MenuPainter: Send + Sync {
    /// 界面打开：返回界面的宽高（`imageWidth`、`imageHeight`）。None = 打不开。
    fn open(&self) -> Option<(i32, i32)>;
    fn draw(&self, g: &mut dyn GuiGraphics, part: MenuPart);
    /// 每帧画 `Below` 之前给它看对着哪一格、那一格的方块实体和玩家物品栏的 36 格。默认不看。
    fn see(&self, _pos: IVec3, _view: &MenuView, _inventory: &[Slot]) {}
    /// 对着生物的菜单（vanilla-extra-villagers design.md D9）：每帧画 `Below` 之前给它看规则多发的数据
    /// （`EntityMenu::extra`）、几个原料格和结果格、玩家物品栏的 36 格。默认不看。
    fn see_entity(&self, _view: &EntityMenuView, _inventory: &[Slot]) {}
    /// 对着方块的合成菜单（[`crate::BlockMenu`]）：同上。默认不看。
    fn see_block(&self, _view: &BlockMenuView, _inventory: &[Slot]) {}
    /// 鼠标按下（界面缩放以后的像素；`button` 0 左 1 右 2 中），在格子之前问。默认不管。
    fn mouse_clicked(&self, _mouse: (i32, i32), _button: u8) -> MenuClick {
        MenuClick::Pass
    }
    /// 按着键挪动鼠标；返回自己用掉了没有（用掉了就不拖着分东西）。默认不管。
    fn mouse_dragged(&self, _mouse: (i32, i32)) -> bool {
        false
    }
    /// 鼠标松开。
    fn mouse_released(&self) {}
    /// 滚轮（`dy` 往上是正的），在面板、模组的滚轮监听之前问。返回 true = 用掉了（`Screen.mouseScrolled` 的返回值）。默认不管。
    fn mouse_scrolled(&self, _mouse: (i32, i32), _dy: f64) -> bool {
        false
    }
    /// 界面里的输入框正在打字时在哪（x、y、宽、高，界面缩放以后的像素）：打出来的字不当快捷键用，输入法的候选框摆在旁边。
    /// 键和字从 `KeyPressedPre`、`CharTypedPre` 收。默认没有。
    fn typing(&self) -> Option<[i32; 4]> {
        None
    }
    /// 输入法正在拼的字。
    fn preedit(&self, _text: &str) {}
    /// 界面关上了（`Screen.removed`）。
    fn close(&self);
}

/// 界面怎么处理一次鼠标按下。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuClick {
    /// 不管，照平常点格子。
    Pass,
    /// 自己处理了。
    Handled,
    /// 把按钮编号发给服务端的菜单规则（`EntityMenu::button`、`BlockMenu::button`，26.3 `ServerboundContainerButtonClickPacket`），响一下按钮声。
    Button(i32),
    /// 同上，按钮声换成这一种（`SimpleSoundInstance.forUI(…, 1.0F)`：界面那一类，音量 0.25，音调 1）。
    ButtonWith(i32, &'static str),
}

/// 对着生物的菜单，界面能看的。
pub struct EntityMenuView<'a> {
    /// 对着的生物的编号。
    pub entity: u32,
    /// 规则多发的数据。
    pub extra: &'a [u8],
    /// 原料格里的东西。
    pub inputs: &'a [Slot],
    pub result: Slot,
    /// 界面的标题（规则给的，已经是现在的语言）。
    pub title: &'a str,
    pub left: i32,
    pub top: i32,
}

/// 对着方块的合成菜单，界面能看的。
pub struct BlockMenuView<'a> {
    /// 对着哪一格。
    pub pos: IVec3,
    /// 规则多发的数据（`BlockMenu::extra`）。
    pub extra: &'a [u8],
    /// 原料格里的东西。
    pub inputs: &'a [Slot],
    /// 和 `inputs` 一一对应：放的是已填的地图时，它的图（`MapItem.getSavedData`）；没收到过的是 None。
    pub maps: &'a [Option<Arc<dyn MapData>>],
    pub result: Slot,
    pub left: i32,
    pub top: i32,
}

impl std::fmt::Debug for dyn MenuPainter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MenuPainter")
    }
}

/// 画界面时能看的：界面左上角、对着的方块实体（服务端发给客户端的那份）。
pub struct MenuView<'a> {
    pub left: i32,
    pub top: i32,
    pub items: &'a [Slot],
    #[doc(hidden)]
    pub extra: &'a sim::block_entity::Extra,
}

impl MenuView<'_> {
    /// 方块实体自己的数据；类型没有写数据、或者不是 `T` 时是 None。
    pub fn data<T: BlockEntityData>(&self) -> Option<&T> {
        self.extra.get()
    }
}

/// 背景和标题画完以后再画的字（子类重写的 `extractLabels`）。
pub type LabelsFn = for<'a, 'b> fn(&'a mut dyn GuiGraphics, &'a MenuView<'b>);

/// 界面里跟着鼠标转的动物（`InventoryScreen.renderEntityInInventoryFollowsMouse`）。
#[derive(Clone, Debug)]
pub struct MenuEntity {
    pub kind: Kind,
    /// 相对界面左上角：x、y、宽、高。
    pub at: [i32; 4],
    /// 一格画成几像素。
    pub size: i32,
    pub show: for<'a, 'b> fn(&'a MenuView<'b>) -> bool,
}

/// 一种菜单的界面。
#[derive(Clone, Debug)]
pub struct MenuScreen {
    /// 自己画的；有的话下面几项都不用。
    pub painter: Option<Arc<dyn MenuPainter>>,
    /// 背景贴图的完整 id（`ns:textures/gui/….png`）。
    pub texture: String,
    /// 贴图文件的宽高（`blit` 最后两个参数），默认 256×256。
    pub texture_size: (i32, i32),
    /// 界面的宽高（`imageWidth`、`imageHeight`），默认 176×166。背景画贴图左上角这么大的一块。
    pub size: (i32, i32),
    /// 标题的位置（`titleLabelX`、`titleLabelY`），默认 (8, 6)。
    pub title: (i32, i32),
    /// 标题横着居中，不看 `title` 的 x（`titleLabelX = (imageWidth - font.width(title)) / 2`）。
    pub title_centered: bool,
    /// 玩家物品栏标题的位置（`inventoryLabelX`、`inventoryLabelY`），默认 (8, 界面高 − 94)。
    pub inventory_label: (i32, i32),
    /// 两行标题的颜色（ARGB），默认 0xFF404040。
    pub label_color: u32,
    pub labels: Option<LabelsFn>,
    pub entity: Option<MenuEntity>,
}

impl MenuScreen {
    /// 用原版默认的大小和位置。
    pub fn new(texture: &str) -> Self {
        Self { painter: None, texture: texture.to_owned(), texture_size: (256, 256), size: (176, 166), title: (8, 6), title_centered: false, inventory_label: (8, 72), label_color: 0xFF40_4040, labels: None, entity: None }
    }

    /// 全部由 `painter` 画。
    pub fn painted(painter: Arc<dyn MenuPainter>) -> Self {
        Self { painter: Some(painter), ..Self::new("") }
    }

    /// 界面宽高；玩家物品栏标题跟着挪到 (原来的 x, 高 − 94)（`AbstractContainerScreen` 的构造函数）。
    pub fn image_size(mut self, w: i32, h: i32) -> Self {
        self.size = (w, h);
        self.inventory_label.1 = h - 94;
        self
    }

    pub fn texture_size(mut self, w: i32, h: i32) -> Self {
        self.texture_size = (w, h);
        self
    }

    pub fn title_at(mut self, x: i32, y: i32) -> Self {
        self.title = (x, y);
        self
    }

    /// 标题横着居中。
    pub fn centered_title(mut self) -> Self {
        self.title_centered = true;
        self
    }

    pub fn inventory_label_at(mut self, x: i32, y: i32) -> Self {
        self.inventory_label = (x, y);
        self
    }

    /// 标题以后再画的。
    pub fn extract_labels(mut self, f: LabelsFn) -> Self {
        self.labels = Some(f);
        self
    }

    pub fn entity(mut self, e: MenuEntity) -> Self {
        self.entity = Some(e);
        self
    }

    pub fn label_color(mut self, argb: u32) -> Self {
        self.label_color = argb;
        self
    }
}

/// 模组注册的界面。
#[derive(Debug, Default)]
pub struct MenuScreens(Vec<(MenuKey, MenuScreen)>);

impl MenuScreens {
    /// 界面里要画的动物有哪几种。
    pub fn entities(hooks: &Hooks) -> Vec<Kind> {
        let all = hooks.ext::<MenuScreens>().map_or(&[][..], |s| &s.0);
        all.iter().filter_map(|s| s.1.entity.as_ref().map(|e| e.kind)).collect()
    }

    /// 菜单 `key` 的界面；没注册过是 None。
    pub fn get(hooks: &Hooks, key: MenuKey) -> Option<&MenuScreen> {
        hooks.ext::<MenuScreens>()?.0.iter().find(|s| s.0 == key).map(|s| &s.1)
    }
}

/// 给 [`Registrar`] 加上注册界面的方法（`use modapi::client::menu::MenuScreenRegistrar;`）。
pub trait MenuScreenRegistrar {
    /// 给菜单类型注册界面。同一种菜单注册两次时启动失败，报错里含有菜单类型的 id。
    fn menu_screen(&mut self, menu: MenuKey, screen: MenuScreen);
}

impl MenuScreenRegistrar for Registrar<'_> {
    fn menu_screen(&mut self, menu: MenuKey, screen: MenuScreen) {
        if self.ext::<MenuScreens>().0.iter().any(|s| s.0 == menu) {
            let id = self.ext::<MenuTypes>().id(menu).map_or_else(String::new, |i| i.as_str().to_owned());
            let m = self.mod_id();
            return self.error(format!("模组 {m}：菜单类型 {id} 已经注册过界面"));
        }
        self.ext::<MenuScreens>().0.push((menu, screen));
    }
}
