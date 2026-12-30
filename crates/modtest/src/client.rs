//! 客户端扩展点的测试辅助（openspec 变更 mod-client-ui，design.md D2、D12）：不要窗口和显卡。
//!
//! - [`Recorded`]：画图接口的测试实现，把每次调用按顺序记成 [`Draw`]；`text_width` 按每个字符 6 像素算。
//! - [`FakePlayer`]：只读玩家数据的测试实现，字段直接填。默认是生存模式、满血满饥饿、饱和度 5、手上是空的。
//! - [`RecordedWorld`]：世界画图接口的测试实现（mod-client-render D3），按顺序记成 [`WorldDraw`]。`FakePlayer` 的 `attachments` 是那个变更加的。
//! - [`draw_hud`]：照客户端的规矩把层的顺序表画一遍（原版层只记一个 [`DrawKind::Vanilla`] 标记，并照 NeoForge `Hud` 加左右高度）。

use modapi::client::render::{ItemDisplayContext, Light, Mat4, Mob, WorldGraphics};
use modapi::client::{ClientContent, ClientLevel, GuiGraphics, LayerCtx, LocalPlayer};
use modapi::{Attachments, BlockId, DVec3, Effect, ExtraSlots, Kind, Stack};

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
    /// `item`、`item_tooltip`：`name` 是物品名。
    Item,
    Tooltip,
    /// `framed_map`：`name` 是地图的编号，`x`、`y` 是变换以后的左上角（取整），`u` 是变换以后的边长（没取整），
    /// `w`、`h` 是取整的边长，`color` 是画面的 `version`（认得出是哪一张）。
    Map,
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
        (self.color >> 24) as f32 / 255.0
    }
}

/// 画图接口的测试实现：按调用顺序记下每一次。
pub struct Recorded {
    pub width: i32,
    pub height: i32,
    pub calls: Vec<Draw>,
    /// 接下来的调用记在哪个层名下。
    pub layer: Option<String>,
    /// 现在的变换：(挪 x, 挪 y, 放大)，和 `push_pose` 记下的。只算进 [`DrawKind::Map`]，别的调用照原样记。
    pose: (f32, f32, f32),
    poses: Vec<(f32, f32, f32)>,
}

impl Recorded {
    /// 界面大小 width×height。
    pub fn new(width: i32, height: i32) -> Self {
        Self { width, height, calls: Vec::new(), layer: None, pose: (0.0, 0.0, 1.0), poses: Vec::new() }
    }

    /// 某个层画的调用，按顺序。
    pub fn of_layer(&self, id: &str) -> Vec<&Draw> {
        self.calls.iter().filter(|d| d.layer.as_deref() == Some(id) && d.kind != DrawKind::Vanilla).collect()
    }

    /// 用到某张贴图或某个精灵的调用。
    pub fn using(&self, name: &str) -> Vec<&Draw> {
        self.calls.iter().filter(|d| matches!(d.kind, DrawKind::Blit | DrawKind::Sprite) && d.name == name).collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn push(&mut self, kind: DrawKind, name: &str, x: i32, y: i32, u: f32, v: f32, w: i32, h: i32, tex_w: i32, tex_h: i32, color: u32, shadow: bool) {
        self.calls.push(Draw { layer: self.layer.clone(), kind, name: name.to_owned(), x, y, u, v, w, h, tex_w, tex_h, color, shadow });
    }
}

impl GuiGraphics for Recorded {
    fn gui_width(&self) -> i32 {
        self.width
    }
    fn gui_height(&self) -> i32 {
        self.height
    }
    fn blit(&mut self, texture: &str, x: i32, y: i32, u: f32, v: f32, width: i32, height: i32, texture_width: i32, texture_height: i32, color: u32) {
        self.push(DrawKind::Blit, texture, x, y, u, v, width, height, texture_width, texture_height, color, false);
    }
    fn blit_sprite(&mut self, sprite: &str, x: i32, y: i32, width: i32, height: i32, color: u32) {
        self.push(DrawKind::Sprite, sprite, x, y, 0.0, 0.0, width, height, 0, 0, color, false);
    }
    fn text(&mut self, s: &str, x: i32, y: i32, color: u32, shadow: bool) {
        let w = 6 * s.chars().count() as i32;
        self.push(DrawKind::Text, s, x, y, 0.0, 0.0, w, 9, 0, 0, color, shadow);
    }
    fn text_width(&mut self, s: &str) -> i32 {
        6 * s.chars().count() as i32
    }
    fn item(&mut self, stack: &Stack, x: i32, y: i32) {
        self.push(DrawKind::Item, stack.name(), x, y, 0.0, 0.0, 16, 16, 0, 0, u32::MAX, false);
    }
    fn item_tooltip(&mut self, stack: &Stack, x: i32, y: i32) {
        self.push(DrawKind::Tooltip, stack.name(), x, y, 0.0, 0.0, 0, 0, 0, 0, u32::MAX, false);
    }
    /// 一行一条，`name` 是字。
    fn tooltip(&mut self, lines: &[(String, u32)], x: i32, y: i32) {
        for (s, c) in lines {
            self.push(DrawKind::Tooltip, s, x, y, 0.0, 0.0, 0, 0, 0, 0, *c, false);
        }
    }
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        self.push(DrawKind::Fill,"", x0, y0, 0.0, 0.0, x1 - x0, y1 - y0, 0, 0, color, false);
    }
    fn push_pose(&mut self) {
        self.poses.push(self.pose);
    }
    fn pop_pose(&mut self) {
        self.pose = self.poses.pop().expect("pop_pose 比 push_pose 多");
    }
    fn pose_translate(&mut self, x: f32, y: f32) {
        let (px, py, k) = self.pose;
        self.pose = (px + x * k, py + y * k, k);
    }
    /// 只记两个方向一样的放大；不一样的 [`DrawKind::Map`] 记不下来，画地图用不着。
    fn pose_scale(&mut self, x: f32, _y: f32) {
        self.pose.2 *= x;
    }
    fn framed_map(&mut self, id: u32, map: &dyn modapi::client::MapData) {
        let (x, y, k) = self.pose;
        let side = 128.0 * k;
        self.push(DrawKind::Map, &id.to_string(), x.round() as i32, y.round() as i32, side, 0.0, side.round() as i32, side.round() as i32, 0, 0, map.version(), false);
    }
    /// 没有语言文件：返回键，有参数时写成 `键(参数, 参数)`。
    fn translate(&mut self, key: &str, args: &[&str]) -> String {
        if args.is_empty() { key.to_owned() } else { format!("{key}({})", args.join(", ")) }
    }
}

/// 只读世界情况的测试实现，没有地图。
#[derive(Clone, Copy, Debug)]
pub struct FakeLevel {
    pub day_time: f64,
    pub spawn: DVec3,
}

impl ClientLevel for FakeLevel {
    fn day_time(&self) -> f64 {
        self.day_time
    }
    fn shared_spawn_pos(&self) -> DVec3 {
        self.spawn
    }
    fn map_data(&self, _: u32) -> Option<&dyn modapi::client::MapData> {
        None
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
    /// 身上的数据附件（[`LocalPlayer::attachments`]）。
    pub attachments: FakeAttachments,
    /// 模组加的格子（[`LocalPlayer::extra_slots`]）。
    pub extra: Option<ExtraSlots>,
    /// 在哪、朝哪。
    pub position: (DVec3, f32),
    /// 主手是左手。
    pub left_handed: bool,
    /// 按着用的是不是副手的、用了几刻（[`LocalPlayer::using_item`]）。
    pub using: Option<(bool, u32)>,
    pub level: Option<FakeLevel>,
}

/// 假玩家身上的数据附件：包一层 `Arc`，让 [`FakePlayer`] 能克隆、能打印。
#[derive(Clone, Default)]
pub struct FakeAttachments(pub std::sync::Arc<Attachments>);

impl std::fmt::Debug for FakeAttachments {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FakeAttachments")
    }
}

impl Default for FakePlayer {
    /// 生存模式，血量 20/20，饥饿 20，饱和度 5，消耗度 0，手上是空的，没有效果，难度不是和平，自然回血开着。
    fn default() -> Self {
        Self {
            food_level: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            health: 20.0,
            max_health: 20.0,
            absorption: 0.0,
            main_hand: None,
            off_hand: None,
            can_hurt: true,
            effects: Vec::new(),
            peaceful: false,
            natural_regeneration: true,
            attachments: FakeAttachments::default(),
            extra: None,
            position: Default::default(),
            left_handed: false,
            using: None,
            level: None,
        }
    }
}

impl LocalPlayer for FakePlayer {
    fn food_level(&self) -> i32 {
        self.food_level
    }
    fn saturation(&self) -> f32 {
        self.saturation
    }
    fn exhaustion(&self) -> f32 {
        self.exhaustion
    }
    fn health(&self) -> f32 {
        self.health
    }
    fn max_health(&self) -> f32 {
        self.max_health
    }
    fn absorption(&self) -> f32 {
        self.absorption
    }
    fn main_hand(&self) -> Option<Stack> {
        self.main_hand.clone()
    }
    fn off_hand(&self) -> Option<Stack> {
        self.off_hand.clone()
    }
    fn can_hurt(&self) -> bool {
        self.can_hurt
    }
    fn has_effect(&self, e: Effect) -> bool {
        self.effects.contains(&e)
    }
    /// 照 `Player.canEat`：`always`、不会受伤、饥饿不到 20 时能吃。
    fn can_eat(&self, always: bool) -> bool {
        always || !self.can_hurt || self.food_level < 20
    }
    fn peaceful(&self) -> bool {
        self.peaceful
    }
    fn natural_regeneration(&self) -> bool {
        self.natural_regeneration
    }
    fn attachments(&self) -> &Attachments {
        &self.attachments.0
    }
    fn extra_slots(&self) -> Option<&ExtraSlots> {
        self.extra.as_ref()
    }
    fn position(&self) -> (DVec3, f32) {
        self.position
    }
    fn left_handed(&self) -> bool {
        self.left_handed
    }
    fn using_item(&self) -> Option<(bool, u32)> {
        self.using
    }
    fn level(&self) -> Option<&dyn ClientLevel> {
        self.level.as_ref().map(|l| l as _)
    }
}

// ---------------- 世界画图接口（mod-client-render D3） ----------------

/// 世界画图的一次调用的种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldDrawKind {
    Block,
    Item,
    Entity,
}

/// 记下来的一次世界画图调用。
#[derive(Clone, Debug)]
pub struct WorldDraw {
    pub kind: WorldDrawKind,
    /// `Block` 的方块状态。
    pub block: Option<BlockId>,
    /// `Item` 的物品。
    pub item: Option<Stack>,
    /// `Item` 的显示场合。
    pub display: Option<ItemDisplayContext>,
    /// `Entity` 的生物种类。
    pub mob: Option<Kind>,
    pub pose: Mat4,
    /// `Block`、`Item` 的光照；`Entity` 是 `None`。
    pub light: Option<Light>,
}

/// 世界画图接口的测试实现：按顺序记下每次调用。
#[derive(Default)]
pub struct RecordedWorld {
    pub draws: Vec<WorldDraw>,
}

impl RecordedWorld {
    /// 某一种调用的记录。
    pub fn of(&self, kind: WorldDrawKind) -> Vec<&WorldDraw> {
        self.draws.iter().filter(|d| d.kind == kind).collect()
    }
}

impl WorldGraphics for RecordedWorld {
    fn block(&mut self, state: BlockId, pose: Mat4, light: Light) {
        self.draws.push(WorldDraw { kind: WorldDrawKind::Block, block: Some(state), item: None, display: None, mob: None, pose, light: Some(light) });
    }
    fn item(&mut self, stack: &Stack, display: ItemDisplayContext, pose: Mat4, light: Light) {
        self.draws.push(WorldDraw { kind: WorldDrawKind::Item, block: None, item: Some(stack.clone()), display: Some(display), mob: None, pose, light: Some(light) });
    }
    fn entity(&mut self, mob: &Mob, pose: Mat4) {
        self.draws.push(WorldDraw { kind: WorldDrawKind::Entity, block: None, item: None, display: None, mob: Some(mob.kind), pose, light: None });
    }
}

/// 按着用 `item` 时模组换的手：看的是拿着它的手在哪一边，不是主手还是副手。左撇子主手拿着和右撇子副手拿着画得一样，两边对称。
pub fn assert_hands_follow_main_arm(hooks: &sim::hooks::Hooks, item: Stack) {
    use modapi::client::render::{HumanoidPose, HumanoidRenderState, InteractionHand, RenderContent, RenderHand};
    let content = RenderContent::of(hooks);
    let seen = |left_handed: bool, off: bool| {
        let held = Some(item.clone());
        let p = FakePlayer { left_handed, using: Some((off, 10)), main_hand: held.clone().filter(|_| !off), off_hand: held.clone().filter(|_| off), ..Default::default() };
        let st = HumanoidRenderState { is_crouching: false, is_fall_flying: false, is_visually_swimming: false, swim_amount: 0.0, player: &p };
        let mut g = RecordedWorld::default();
        let hand = if off { InteractionHand::OffHand } else { InteractionHand::MainHand };
        assert!(content.fire_render_hand(&mut RenderHand::new(hand, Mat4::IDENTITY, 0.5, held, [1.0, 0.0], &st), &mut g), "这只手归模组画");
        assert_eq!(g.draws.len(), 1);
        let mut pose = HumanoidPose::default();
        content.fire_setup_anim(&mut pose, &st);
        // 上下晃的（`x_rot`、上下位置）有的跟着真实时间走，两次不会一样，只看动没动
        let arms = [pose.right_arm, pose.left_arm].map(|a| (a.x_rot != 0.0, a.y_rot, a.z_rot));
        (g.draws[0].display, g.draws[0].pose.w_axis.x, arms)
    };
    let (right, left) = (seen(false, false), seen(false, true));
    assert_eq!((right.0, left.0), (Some(ItemDisplayContext::FirstPersonRightHand), Some(ItemDisplayContext::FirstPersonLeftHand)));
    assert!(right.1 > 0.0 && (right.1 + left.1).abs() < 1e-5, "两边对称：{} {}", right.1, left.1);
    assert_ne!(right.2, left.2, "前提：胳膊的姿势分左右");
    assert_eq!(seen(true, false), left, "左撇子的主手在左边");
    assert_eq!(seen(true, true), right, "左撇子的副手在右边");
}

#[cfg(test)]
mod world_tests {
    use super::*;

    #[test]
    fn records_in_order() {
        // 下面按名字取物品会用到注册表：先装上测试模组，免得这个测试二进制里的别的测试装不上
        crate::install_test_mods();
        let mut w = RecordedWorld::default();
        let stone = Stack::named("stone", 1).unwrap();
        w.block(modapi::AIR, Mat4::IDENTITY, [1.0, 0.0]);
        w.item(&stone, ItemDisplayContext::None, Mat4::from_scale(glam::Vec3::splat(2.0)), [0.5, 0.5]);
        let mut sheep = Mob::default();
        sheep.kind = Kind::Sheep;
        w.entity(&sheep, Mat4::IDENTITY);
        assert_eq!(w.draws.iter().map(|d| d.kind).collect::<Vec<_>>(), [WorldDrawKind::Block, WorldDrawKind::Item, WorldDrawKind::Entity]);
        let it = w.of(WorldDrawKind::Item);
        assert_eq!((it.len(), it[0].item.clone().map(|s| s.id), it[0].display, it[0].light), (1, Some(stone.id), Some(ItemDisplayContext::None), Some([0.5, 0.5])));
        assert_eq!(w.of(WorldDrawKind::Entity)[0].mob, Some(Kind::Sheep));
    }
}

/// 照客户端的规矩画一帧 HUD 的层（design.md D4）：左右高度从 39 开始，按顺序表走；
/// 轮到原版层时记一个 [`DrawKind::Vanilla`] 标记（玩家不会受伤时不记），血条之后左边加 (行数 − 1) × 行高 + 10、饥饿条之后右边加 10
/// （行数、行高照原版 `Gui.extractPlayerHealth`）；轮到模组层时把 `rec.layer` 设成它的 id 再调它。
/// 走的是完整的顺序表（用 `add_gui_layer` 插的层也在里面）；原版层只记 [`ClientContent::layers`] 里有的那些。
pub fn draw_hud(content: &ClientContent, player: &dyn LocalPlayer, rec: &mut Recorded, partial_tick: f32, gui_ticks: u32) {
    let mut ctx = LayerCtx { partial_tick, gui_ticks, player, left_height: 39, right_height: 39 };
    let marked = |id: &str| content.layers().iter().any(|l| l.id == id);
    for (id, layer) in content.full_layers() {
        rec.layer = Some(id.to_owned());
        match layer {
            Some(f) => f(rec, &mut ctx),
            None if !player.can_hurt() || !marked(id) => {}
            None => {
                rec.push(DrawKind::Vanilla, id, 0, 0, 0.0, 0.0, 0, 0, 0, 0, 0, false);
                if id == modapi::client::PLAYER_HEALTH {
                    let rows = ((player.max_health() + player.absorption().ceil()) / 2.0 / 10.0).ceil() as i32;
                    let row = (10 - (rows - 2)).max(3);
                    ctx.left_height += (rows - 1) * row + 10;
                } else if id == modapi::client::FOOD_LEVEL {
                    ctx.right_height += 10;
                }
            }
        }
    }
    rec.layer = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_keeps_order() {
        let mut r = Recorded::new(320, 240);
        r.layer = Some("m:a".into());
        r.blit("m:textures/x.png", 1, 2, 9.0, 0.0, 9, 9, 256, 256, 0xBFFF_FFFF);
        r.blit_sprite("minecraft:hud/food_full", 3, 4, 9, 9, 0xFFFF_FFFF);
        r.layer = None;
        r.fill(0, 0, 5, 6, 0xFF00_0000);
        r.text("ab", 0, 0, 0xFFFF_FFFF, true);
        let kinds: Vec<DrawKind> = r.calls.iter().map(|d| d.kind).collect();
        assert_eq!(kinds, [DrawKind::Blit, DrawKind::Sprite, DrawKind::Fill, DrawKind::Text]);
        assert_eq!(r.of_layer("m:a").len(), 2);
        assert_eq!(r.using("minecraft:hud/food_full")[0].x, 3);
        assert!((r.calls[0].alpha() - 0.749).abs() < 0.01);
        assert_eq!((r.calls[2].w, r.calls[2].h), (5, 6));
        assert_eq!(r.text_width("ab"), 12);
    }
}
