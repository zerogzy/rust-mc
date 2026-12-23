//! 客户端扩展点的测试辅助（openspec 变更 mod-client-ui，design.md D2、D12）：不要窗口和显卡。
//!
//! - [`Recorded`]：画图接口的测试实现，把每次调用按顺序记成 [`Draw`]；`text_width` 按每个字符 6 像素算。
//! - [`FakePlayer`]：只读玩家数据的测试实现，字段直接填。默认是生存模式、满血满饥饿、饱和度 5、手上是空的。
//! - [`draw_hud`]：照客户端的规矩把层的顺序表画一遍（原版层只记一个 [`DrawKind::Vanilla`] 标记，并照 NeoForge `Hud` 加左右高度）。

use modapi::client::{ClientContent, GuiGraphics, LocalPlayer};
use modapi::{Effect, Stack};

/// 一次画图调用的种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawKind {
    /// `blit`：贴图文件的一块。
    Blit,
    /// `blit_sprite`：GUI 精灵。
    Sprite,
    /// `text`：文字。`name` 是文字内容。
    Text,
    /// `fill`：色块。`x`、`y` 是 (x0, y0)，`w`、`h` 是 x1 − x0、y1 − y0。
    Fill,
    /// [`draw_hud`] 轮到原版层时记的标记，`name` 是层的 id（`minecraft:player_health`、`minecraft:food_level`）。
    Vanilla,
}

/// 记下来的一次画图调用。
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    /// 画这一下的层（[`draw_hud`] 里设；直接调画图接口时是 `None`）。
    pub layer: Option<String>,
    pub kind: DrawKind,
    /// 贴图或精灵的完整 id，文字的内容，色块是空的。
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub u: f32,
    pub v: f32,
    pub w: i32,
    pub h: i32,
    /// `blit` 的贴图总宽高；别的是 0。
    pub tex_w: i32,
    pub tex_h: i32,
    /// ARGB。
    pub color: u32,
    /// 文字有没有阴影。
    pub shadow: bool,
}

impl Draw {
    /// 颜色里的不透明度（0..1）。
    pub fn alpha(&self) -> f32 {
        todo!()
    }
}

/// 画图接口的测试实现：按调用顺序记下每一次。
pub struct Recorded {
    pub width: i32,
    pub height: i32,
    pub calls: Vec<Draw>,
    /// 接下来的调用记在哪个层名下。
    pub layer: Option<String>,
}

impl Recorded {
    /// 界面大小 width×height。
    pub fn new(width: i32, height: i32) -> Self {
        todo!()
    }

    /// 某个层画的调用，按顺序。
    pub fn of_layer(&self, id: &str) -> Vec<&Draw> {
        todo!()
    }

    /// 用到某张贴图或某个精灵的调用。
    pub fn using(&self, name: &str) -> Vec<&Draw> {
        todo!()
    }
}

impl GuiGraphics for Recorded {
    fn gui_width(&self) -> i32 {
        todo!()
    }
    fn gui_height(&self) -> i32 {
        todo!()
    }
    fn blit(&mut self, texture: &str, x: i32, y: i32, u: f32, v: f32, width: i32, height: i32, texture_width: i32, texture_height: i32, color: u32) {
        todo!()
    }
    fn blit_sprite(&mut self, sprite: &str, x: i32, y: i32, width: i32, height: i32, color: u32) {
        todo!()
    }
    fn text(&mut self, s: &str, x: i32, y: i32, color: u32, shadow: bool) {
        todo!()
    }
    fn text_width(&mut self, s: &str) -> i32 {
        todo!()
    }
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        todo!()
    }
}

/// 只读玩家数据的测试实现。
#[derive(Clone, Debug)]
pub struct FakePlayer {
    pub food_level: i32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub health: f32,
    pub max_health: f32,
    pub absorption: f32,
    pub main_hand: Option<Stack>,
    pub off_hand: Option<Stack>,
    /// 生存是真，创造、旁观是假。
    pub can_hurt: bool,
    pub effects: Vec<Effect>,
    pub peaceful: bool,
    pub natural_regeneration: bool,
}

impl Default for FakePlayer {
    /// 生存模式，血量 20/20，饥饿 20，饱和度 5，消耗度 0，手上是空的，没有效果，难度不是和平，自然回血开着。
    fn default() -> Self {
        todo!()
    }
}

impl LocalPlayer for FakePlayer {
    fn food_level(&self) -> i32 {
        todo!()
    }
    fn saturation(&self) -> f32 {
        todo!()
    }
    fn exhaustion(&self) -> f32 {
        todo!()
    }
    fn health(&self) -> f32 {
        todo!()
    }
    fn max_health(&self) -> f32 {
        todo!()
    }
    fn absorption(&self) -> f32 {
        todo!()
    }
    fn main_hand(&self) -> Option<Stack> {
        todo!()
    }
    fn off_hand(&self) -> Option<Stack> {
        todo!()
    }
    fn can_hurt(&self) -> bool {
        todo!()
    }
    fn has_effect(&self, e: Effect) -> bool {
        todo!()
    }
    /// 照 `Player.canEat`：`always`、不会受伤、饥饿不到 20 时能吃。
    fn can_eat(&self, always: bool) -> bool {
        todo!()
    }
    fn peaceful(&self) -> bool {
        todo!()
    }
    fn natural_regeneration(&self) -> bool {
        todo!()
    }
}

/// 照客户端的规矩画一帧 HUD 的层（design.md D4）：左右高度从 39 开始，按顺序表走；
/// 轮到原版层时记一个 [`DrawKind::Vanilla`] 标记（玩家不会受伤时不记），血条之后左边加 (行数 − 1) × 行高 + 10、饥饿条之后右边加 10
/// （行数、行高照原版 `Gui.extractPlayerHealth`）；轮到模组层时把 `rec.layer` 设成它的 id 再调它。
pub fn draw_hud(content: &ClientContent, player: &dyn LocalPlayer, rec: &mut Recorded, partial_tick: f32, gui_ticks: u32) {
    todo!()
}
