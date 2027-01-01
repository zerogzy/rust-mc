//! 盖在容器界面上的一层（openspec 变更 jei-mod，design.md D1）：物品列表、配方查看这类。
//!
//! NeoForge 里这类模组自己接 `ScreenEvent` 的一串事件，再用 Mixin 读容器界面里的东西；这里合成一个 trait，
//! 客户端把容器界面的情况整理成 [`ContainerView`] 递进来。先后：画的时候 `layout`、`render`，容器界面，`render_tooltip`；
//! 输入先问它，它用掉了容器界面和别的模组就都收不到。

use super::GuiGraphics;
use super::key::KeyInput;
use super::recipe_view::Category;
use crate::BookRecipe;
use crate::{BlockId, Slot, Stack};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// 这个界面能摆哪种配方（照 JEI 的 `IRecipeTransferHandler`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Station {
    #[default]
    None,
    /// 几格宽的合成格。
    Craft(usize),
    /// 炉子：smelting / blasting / smoking。
    Furnace(&'static str),
}

/// 容器界面现在的样子。坐标是界面缩放以后的像素。
#[derive(Clone, Debug, Default)]
pub struct ContainerView {
    /// 界面连同旁边挂着的东西，左右到哪（照 `IGuiContainerHandler.getGuiExtraAreas`）。
    pub left: f32,
    pub right: f32,
    pub mouse: (f32, f32),
    pub shift: bool,
    pub ctrl: bool,
    pub station: Station,
    /// 点了看配方的地方 [x, y, 宽, 高] 和看哪几类（照 `addRecipeClickArea`）。
    pub click_area: Option<([f32; 4], Vec<&'static str>)>,
    /// 手上有的东西：物品栏加这个界面的合成格。
    pub stock: Vec<Slot>,
    /// 鼠标下面那一格的东西。
    pub under: Slot,
    /// 鼠标上拿着的。
    pub carried: Slot,
    /// 界面自己正在打字。
    pub typing: bool,
    /// 玩家在创造模式。
    pub creative: bool,
}

/// 引擎手里的配方资料。
pub trait RecipeSource {
    /// 此次排版所用的配方表，切服和重载后旧下标失效。
    fn world_recipes(&self) -> crate::WorldRules {
        Default::default()
    }
    /// 创造栏里的全部物品，照原版的先后。
    fn items(&self) -> Vec<BlockId>;
    /// 不在配方表里、由代码合成的（烟火、地图），和各能合出什么。
    fn special(&self) -> Vec<(&'static BookRecipe, Vec<Stack>)>;
    /// 铁砧修东西：左边、右边能放的、结果。
    fn anvil(&self) -> Vec<(Stack, Vec<Stack>, Stack)>;
    /// 现成的分类，排在最后。还在引擎里的老模组（家具）的在前，后面是模组登记的（[`RecipeCategories`](super::recipe_view::RecipeCategories)）。
    fn categories(&self) -> Vec<Category>;
    /// 手上的东西各有几个；带附加数据、不能拿去合成的不算。
    fn count(&self, stock: &[Slot]) -> HashMap<BlockId, u32>;
    /// 这些东西够不够合一次。
    fn can_craft(&self, r: &BookRecipe, have: &HashMap<BlockId, u32>) -> bool;
}

/// 能让容器界面做的事。
pub trait ContainerActions {
    /// 按排版时的配方书下标摆料，换表后旧下标失效。
    fn place_world_recipe(&mut self, world: &crate::WorldRules, id: u32, max: bool);
    /// 把配方的料摆进合成格或炉子；`max` 是尽量多摆（照 `handlePlaceRecipe`）。
    fn place_recipe(&mut self, r: &'static BookRecipe, max: bool);
    /// 往炉子里放这种燃料。
    fn add_fuel(&mut self, item: BlockId, max: bool);
    /// 创造模式：换掉鼠标上拿着的。
    fn set_creative_carried(&mut self, s: Slot);
}

/// 处理输入时给它的。
pub struct OverlayCtx<'a> {
    pub view: &'a ContainerView,
    pub actions: &'a mut dyn ContainerActions,
    /// 量字宽（照 `Font.width`）。
    pub font_width: &'a mut dyn FnMut(&str) -> i32,
    pub clipboard: &'a mut dyn FnMut() -> Option<String>,
}

/// 盖在容器界面上的一层。输入的方法返回真 = 用掉了。
pub trait ContainerOverlay: Send {
    /// 每帧画之前排一次版；输入用上一帧排好的位置。
    fn layout(&mut self, g: &mut dyn GuiGraphics, v: &ContainerView, src: &dyn RecipeSource);
    fn render(&mut self, g: &mut dyn GuiGraphics, v: &ContainerView);
    /// 容器界面画完以后。
    fn render_tooltip(&mut self, g: &mut dyn GuiGraphics, v: &ContainerView);
    /// 现在把容器界面整个盖住，容器界面不用画。
    fn covers_screen(&self) -> bool {
        false
    }
    /// `button` 是 1 左、2 中、3 右。
    fn mouse_pressed(&mut self, _button: i32, _cx: &mut OverlayCtx) -> bool {
        self.covers_screen()
    }
    fn mouse_released(&mut self, _button: i32, _cx: &mut OverlayCtx) -> bool {
        self.covers_screen()
    }
    /// 往上滚是正的。
    fn mouse_scrolled(&mut self, _scroll_y: f64, _cx: &mut OverlayCtx) -> bool {
        self.covers_screen()
    }
    /// `text` 是这个键打出来的字；`inventory` 是这个键开关物品栏。
    fn key_pressed(&mut self, _key: &KeyInput, _text: Option<&str>, _inventory: bool, _cx: &mut OverlayCtx) -> bool {
        self.covers_screen()
    }
    /// 输入法：`done` 是拼好了，不然是正在拼的字。
    fn text_input(&mut self, _text: &str, _done: bool) -> bool {
        self.covers_screen()
    }
    /// 正在打字的输入框在哪（x y 宽 高）。
    fn text_field(&self) -> Option<[f32; 4]> {
        None
    }
    /// 容器界面关了。
    fn removed(&mut self) {}
    /// 自测视图（`--ui-test jei…`）用：照 `what` 摆好。
    fn show(&mut self, _what: &str) {}
}

/// 登记的几层，先登记的先问。
#[derive(Default)]
pub struct Overlays(Vec<Mutex<Box<dyn ContainerOverlay>>>);

impl Overlays {
    pub fn add(&mut self, o: Box<dyn ContainerOverlay>) {
        self.0.push(Mutex::new(o));
    }

    /// 客户端用：一层一层取。
    pub fn iter(&self) -> impl Iterator<Item = MutexGuard<'_, Box<dyn ContainerOverlay>>> {
        self.0.iter().map(|o| o.lock().unwrap_or_else(PoisonError::into_inner))
    }
}
