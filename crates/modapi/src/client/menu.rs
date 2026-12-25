//! 菜单的界面（openspec 变更 mod-menus，design.md D3）。
//!
//! 照 NeoForge 26.3 `RegisterMenuScreensEvent.register`、原版 `MenuScreens`、`AbstractContainerScreen`（`imageWidth`、`imageHeight`、
//! `titleLabelX`、`titleLabelY`、`inventoryLabelX`、`inventoryLabelY`）。格子的位置在菜单类型里（[`crate::MenuType`]）。

use super::GuiGraphics;
use crate::{Hooks, MenuKey, MenuTypes, Registrar};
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
    /// 界面关上了（`Screen.removed`）。
    fn close(&self);
}

impl std::fmt::Debug for dyn MenuPainter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MenuPainter")
    }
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
    /// 玩家物品栏标题的位置（`inventoryLabelX`、`inventoryLabelY`），默认 (8, 界面高 − 94)。
    pub inventory_label: (i32, i32),
    /// 两行标题的颜色（ARGB），默认 0xFF404040。
    pub label_color: u32,
}

impl MenuScreen {
    /// 用原版默认的大小和位置。
    pub fn new(texture: &str) -> Self {
        Self { painter: None, texture: texture.to_owned(), texture_size: (256, 256), size: (176, 166), title: (8, 6), inventory_label: (8, 72), label_color: 0xFF40_4040 }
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

    pub fn inventory_label_at(mut self, x: i32, y: i32) -> Self {
        self.inventory_label = (x, y);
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
