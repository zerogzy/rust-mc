//! 配方查看界面里的一类配方怎么摆（openspec 变更 jei-mod，design.md D2），照 JEI 的 `IRecipeCategory`、`IRecipeSlotBuilder`。
//!
//! 只有数据：哪一格放什么、画哪些箭头和火。坐标是这一条左上角起的界面像素。

use crate::BookRecipe;
use crate::{BlockId, Hooks, Registrar, Stack};
use std::sync::Arc;

/// 一格的用途（照 `RecipeIngredientRole`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    In,
    Out,
    /// 只给看（熔炉下面的燃料），不参与查找。
    Show,
}

pub struct RecipeSlot {
    pub x: f32,
    pub y: f32,
    pub role: Role,
    /// 大的结果格。
    pub big: bool,
    /// 底图上已经画了格子。
    pub bare: bool,
    /// 能放的东西，一秒换一个。
    pub items: Arc<[Stack]>,
}

/// 格子以外画的东西。贴图写完整的名字（`minecraft:textures/….png`），都是 256×256 的。
pub enum Part {
    Arrow(f32, f32),
    /// 慢慢填满的箭头（刻）。
    Cook(f32, f32, u32),
    Flame(f32, f32, u32),
    Plus(f32, f32),
    /// 下边居中：几秒。
    Seconds(u32),
    /// 能烧几个。
    Count(f32),
    Chance(u8),
    /// 贴图里的一块 [u, v, w, h]，垫在格子下面。
    Image(&'static str, f32, f32, [f32; 4]),
    /// 会慢慢填满的一块（往右，或者往下），几刻填满。
    Fill(&'static str, f32, f32, [f32; 4], u32, bool),
    /// 几张竖着排的轮着换：第一张是 [u, v, w, h]，一共几张，几刻换一张。
    Frames(&'static str, f32, f32, [f32; 4], u32, u32),
    /// 正中在 x：几秒。
    Time(f32, f32, u32),
    /// 小图标。
    Icon(f32, f32, Stack),
}

/// “+” 摆什么。
#[derive(Clone, Copy)]
pub enum Place {
    Recipe(&'static BookRecipe),
    WorldRecipe(u32),
    Fuel(BlockId),
}

/// 一条配方。
pub struct Entry {
    pub slots: Vec<RecipeSlot>,
    pub parts: Vec<Part>,
    pub shapeless: bool,
    pub place: Option<Place>,
    /// 同一类里摆法一模一样（每格第一样东西都一样）的第几条：书签名后面加上，免得认错。由配方查看的模组填。
    pub nth: u8,
}

/// 一类配方。
pub struct Category {
    pub uid: &'static str,
    /// 名字在语言文件里的键。
    pub title: String,
    /// 页签图标；flame = 右下角加一小团火（燃料页）。
    pub icon: Stack,
    pub flame: bool,
    /// 宽 0 = 看文字多长（燃料页）。
    pub w: f32,
    pub h: f32,
    /// 用什么方块做（照 `registerRecipeCatalysts`）。
    pub stations: Vec<Stack>,
    pub list: Vec<Entry>,
}

impl Category {
    /// 能不能收藏（燃料、堆肥没什么好收藏的）。
    pub fn marks(&self) -> bool {
        !self.flame && self.uid != "compost"
    }
}

impl Entry {
    pub fn out(&self) -> Option<Stack> {
        self.slots.iter().find(|s| s.role == Role::Out).and_then(|s| s.items.first().cloned())
    }

    pub fn has(&self, id: BlockId, role: Role) -> bool {
        self.slots.iter().any(|s| s.role == role && s.items.iter().any(|i| i.id == id))
    }

    /// 存书签用的名字：每格的第一样东西连起来。
    pub fn key(&self, uid: &str) -> String {
        let l: Vec<String> = self.slots.iter().filter(|s| s.role != Role::Show).map(|s| s.items.first().map_or(String::new(), |i| format!("{}*{}", i.name(), i.count))).collect();
        if self.nth > 0 { format!("{uid}/{}#{}", l.join(","), self.nth) } else { format!("{uid}/{}", l.join(",")) }
    }
}

type MakeCategory = Box<dyn Fn() -> Category + Send + Sync>;

/// 模组登记的分类，按登记的先后。
#[derive(Default)]
pub struct RecipeCategories(Vec<MakeCategory>);

impl RecipeCategories {
    pub fn all(hooks: &Hooks) -> Vec<Category> {
        hooks.ext::<Self>().map_or(Vec::new(), |c| c.0.iter().map(|f| f()).collect())
    }
}

/// 给 [`Registrar`] 加上登记的方法（照 JEI `IModPlugin.registerCategories`、`registerRecipes`、`registerRecipeCatalysts`）。
pub trait RecipeViewRegistrar {
    /// 注册表装好以后才调 `f`。
    fn register_recipe_category(&mut self, f: impl Fn() -> Category + Send + Sync + 'static);
}

impl RecipeViewRegistrar for Registrar<'_> {
    fn register_recipe_category(&mut self, f: impl Fn() -> Category + Send + Sync + 'static) {
        self.ext::<RecipeCategories>().0.push(Box::new(f));
    }
}
