// 照抄 AppleSkin 3.0.10+mc26.3 squeek/appleskin/client/HUDOverlayHandler.class 及内部类 Overlay、HealthOverlay、HungerOverlay、
// SaturationOverlay、ExhaustionOverlay、OffsetsCache、HeldFoodCache，helpers/TextureHelper.class（javap 反汇编）
// 改动：静态字段（闪烁、两个偏移、两个缓存、随机数）放进 State，由六个层和每刻处理器共用；
//       HUDOverlayEvent（给别的模组取消用）不发，当作没有被取消；
//       isMountHealthShown 恒为假（还没有骑乘的血条）；isHardcore 恒为假（还没有极限模式）；
//       RandomSource 照 LegacyRandomSource（java.util.Random 的线性同余）。

use crate::config::Config;
use crate::food::{self, Queried};
use modapi::client::{ClientRegistrar, FOOD_LEVEL, GuiGraphics, LayerCtx, LocalPlayer, PLAYER_HEALTH, white};
use modapi::{Effect, Registrar};
use std::sync::{Arc, Mutex};

/// `TextureHelper.MOD_ICONS`。
pub const MOD_ICONS: &str = "appleskin:textures/icons.png";

pub const HEALTH_OFFSET: &str = "appleskin:health_offset";
pub const FOOD_OFFSET: &str = "appleskin:food_offset";
pub const HEALTH_RESTORED: &str = "appleskin:health_restored";
pub const HUNGER_RESTORED: &str = "appleskin:hunger_restored";
pub const SATURATION_LEVEL: &str = "appleskin:saturation_level";
pub const EXHAUSTION_LEVEL: &str = "appleskin:exhaustion_level";

/// `HUDOverlayHandler` 的静态字段。
pub struct State {
    cfg: Config,
    unclamped_flash_alpha: f32,
    /// 预览用的不透明度。
    pub flash_alpha: f32,
    alpha_dir: i8,
    food_icons_offset: i32,
    health_icons_offset: i32,
    offsets: OffsetsCache,
    held: HeldFoodCache,
    random: LegacyRandom,
}

impl State {
    /// `<clinit>`：闪烁值 0、方向向上。
    pub fn new(cfg: Config) -> Self {
        Self { cfg, unclamped_flash_alpha: 0.0, flash_alpha: 0.0, alpha_dir: 1, food_icons_offset: 0, health_icons_offset: 0, offsets: OffsetsCache::default(), held: HeldFoodCache::default(), random: LegacyRandom::new(0) }
    }

    pub fn shared(cfg: Config) -> Shared {
        Arc::new(Mutex::new(Self::new(cfg)))
    }

    /// `OffsetsCache.INSTANCE.getHealthBarOffsets`
    fn health_bar_offsets(&mut self, ticks: i32, p: &dyn LocalPlayer) -> Vec<IntPoint> {
        self.offsets.update(ticks, p, &mut self.random, *self.cfg.show_vanilla_animation_overlay.get());
        self.offsets.health.clone()
    }

    /// `OffsetsCache.INSTANCE.getFoodBarOffsets`
    fn food_bar_offsets(&mut self, ticks: i32, p: &dyn LocalPlayer) -> Vec<IntPoint> {
        self.offsets.update(ticks, p, &mut self.random, *self.cfg.show_vanilla_animation_overlay.get());
        self.offsets.food.clone()
    }

    /// `HeldFoodCache.INSTANCE.result`
    fn held_food(&mut self, ticks: i32, p: &dyn LocalPlayer) -> Option<Queried> {
        self.held.result(ticks, p, *self.cfg.show_food_values_overlay_when_offhand.get())
    }
}

pub type Shared = Arc<Mutex<State>>;

pub fn lock(s: &Shared) -> std::sync::MutexGuard<'_, State> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// `HUDOverlayHandler.register`：六个层，先后和参照照字节码。
pub fn register(r: &mut Registrar, state: &Shared) {
    let s = state.clone();
    r.register_layer_below(PLAYER_HEALTH, HEALTH_OFFSET, move |_, ctx| lock(&s).health_icons_offset = ctx.left_height);
    let s = state.clone();
    r.register_layer_below(FOOD_LEVEL, FOOD_OFFSET, move |_, ctx| lock(&s).food_icons_offset = ctx.right_height);
    let s = state.clone();
    r.register_layer_above(PLAYER_HEALTH, HEALTH_RESTORED, move |g, ctx| overlay(&s, g, ctx, health_should_render, health_render));
    let s = state.clone();
    r.register_layer_above(FOOD_LEVEL, HUNGER_RESTORED, move |g, ctx| overlay(&s, g, ctx, |st, p, _| base_should_render(p) && *st.cfg.show_food_values_overlay.get(), hunger_render));
    let s = state.clone();
    r.register_layer_above(FOOD_LEVEL, SATURATION_LEVEL, move |g, ctx| overlay(&s, g, ctx, |st, p, _| base_should_render(p) && *st.cfg.show_saturation_overlay.get(), saturation_render));
    let s = state.clone();
    r.register_layer_below(FOOD_LEVEL, EXHAUSTION_LEVEL, move |g, ctx| overlay(&s, g, ctx, |st, p, _| base_should_render(p) && *st.cfg.show_food_exhaustion_underlay.get(), exhaustion_render));
}

/// 一个叠加层要的东西（`Overlay.render(Minecraft, Player, GuiGraphicsExtractor, left, right, top, guiTicks)` 的参数）。
struct Frame {
    right: i32,
    left: i32,
    top: i32,
    gui_ticks: i32,
}

/// `Overlay.render(GuiGraphicsExtractor, DeltaTracker)`：不该画就返回；left = 宽÷2 − 91，right = 宽÷2 + 91，top = 界面高。
fn overlay(
    s: &Shared,
    g: &mut dyn GuiGraphics,
    ctx: &mut LayerCtx,
    should: impl Fn(&mut State, &dyn LocalPlayer, i32) -> bool,
    render: fn(&mut State, &dyn LocalPlayer, &mut dyn GuiGraphics, &Frame),
) {
    let mut st = lock(s);
    let p = ctx.player;
    let ticks = ctx.gui_ticks as i32;
    if !should(&mut st, p, ticks) {
        return;
    }
    let f = Frame { left: g.gui_width() / 2 - 91, right: g.gui_width() / 2 + 91, top: g.gui_height(), gui_ticks: ticks };
    render(&mut st, p, g, &f);
}

/// `Overlay.shouldRenderOverlay`：界面没隐藏（隐藏时层根本不调）而且会受伤；`isMountHealthShown` 恒为假。
fn base_should_render(p: &dyn LocalPlayer) -> bool {
    p.can_hurt()
}

/// `HealthOverlay.shouldRenderOverlay`。
fn health_should_render(st: &mut State, p: &dyn LocalPlayer, ticks: i32) -> bool {
    if !base_should_render(p) {
        return false;
    }
    if st.health_bar_offsets(ticks, p).is_empty() {
        return false;
    }
    should_show_estimated_health(&st.cfg, p)
}

/// `HUDOverlayHandler.shouldShowEstimatedHealth`（凋零效果还没有，当作没有）。
fn should_show_estimated_health(cfg: &Config, p: &dyn LocalPlayer) -> bool {
    if !cfg.show_food_health_hud_overlay.get() || p.peaceful() || p.food_level() >= 18 {
        return false;
    }
    !(p.has_effect(Effect::Poison) || p.has_effect(Effect::Regeneration))
}

/// `HealthOverlay.render`。
fn health_render(st: &mut State, p: &dyn LocalPlayer, g: &mut dyn GuiGraphics, f: &Frame) {
    let Some(result) = st.held_food(f.gui_ticks, p) else {
        st.reset_flash();
        return;
    };
    let inc = food::estimated_health_increment(p, &result);
    let health = p.health();
    let modified = (health + inc).min(p.max_health());
    if health < modified {
        let (alpha, y) = (st.flash_alpha, f.top - st.health_icons_offset);
        draw_health_overlay(st, health, modified, p, g, f.left, y, alpha, f.gui_ticks);
    }
}

/// `HungerOverlay.render`。
fn hunger_render(st: &mut State, p: &dyn LocalPlayer, g: &mut dyn GuiGraphics, f: &Frame) {
    let Some(result) = st.held_food(f.gui_ticks, p) else {
        st.reset_flash();
        return;
    };
    let (alpha, y) = (st.flash_alpha, f.top - st.food_icons_offset);
    draw_hunger_overlay(st, result.nutrition, p.food_level(), p, g, f.right, y, alpha, food::is_rotten(&result), f.gui_ticks);
}

/// `SaturationOverlay.render`。
fn saturation_render(st: &mut State, p: &dyn LocalPlayer, g: &mut dyn GuiGraphics, f: &Frame) {
    let y = f.top - st.food_icons_offset;
    draw_saturation_overlay(st, 0.0, p.saturation(), p, g, f.right, y, 1.0, f.gui_ticks);
    if !st.cfg.show_food_values_overlay.get() {
        return;
    }
    let Some(result) = st.held_food(f.gui_ticks, p) else { return };
    let food_level = p.food_level() + result.nutrition;
    let sat = p.saturation() + result.saturation;
    let gained = if sat > food_level as f32 { food_level as f32 - p.saturation() } else { result.saturation };
    let alpha = st.flash_alpha;
    draw_saturation_overlay(st, gained, p.saturation(), p, g, f.right, y, alpha, f.gui_ticks);
}

/// `ExhaustionOverlay.render`。
fn exhaustion_render(st: &mut State, p: &dyn LocalPlayer, g: &mut dyn GuiGraphics, f: &Frame) {
    draw_exhaustion_overlay(p.exhaustion(), g, f.right, f.top - st.food_icons_offset);
}

/// `HUDOverlayHandler.drawSaturationOverlay(float, float, Player, GuiGraphicsExtractor, int, int, float, int)`。
#[allow(clippy::too_many_arguments)]
fn draw_saturation_overlay(st: &mut State, gained: f32, level: f32, p: &dyn LocalPlayer, g: &mut dyn GuiGraphics, right: i32, top: i32, alpha: f32, ticks: i32) {
    if level + gained < 0.0 {
        return;
    }
    let color = white(alpha);
    let modified = (level + gained).min(20.0).max(0.0);
    let mut start = 0;
    let end = (modified / 2.0).ceil() as i32;
    if gained != 0.0 {
        start = (level / 2.0).max(0.0) as i32;
    }
    let size = 9;
    let offsets = st.food_bar_offsets(ticks, p);
    for i in start..end {
        let o = offsets.get(i as usize).copied().unwrap_or_default();
        let (x, y) = (right + o.x, top + o.y);
        let e = modified / 2.0 - i as f32;
        let u = if e >= 1.0 {
            3 * size
        } else if e as f64 > 0.5 {
            2 * size
        } else if e as f64 > 0.25 {
            size
        } else {
            0
        };
        g.blit(MOD_ICONS, x, y, u as f32, 0.0, size, size, 256, 256, color);
    }
}

/// `HUDOverlayHandler.drawHungerOverlay(int, int, Player, GuiGraphicsExtractor, int, int, float, boolean, int)`。
#[allow(clippy::too_many_arguments)]
fn draw_hunger_overlay(st: &mut State, restored: i32, food_level: i32, p: &dyn LocalPlayer, g: &mut dyn GuiGraphics, right: i32, top: i32, alpha: f32, rotten: bool, ticks: i32) {
    if restored <= 0 {
        return;
    }
    let color = white(alpha);
    let modified = (food_level + restored).min(20).max(0);
    let start = (food_level / 2).max(0);
    let end = (modified as f32 / 2.0).ceil() as i32;
    let size = 9;
    let offsets = st.food_bar_offsets(ticks, p);
    for i in start..end {
        let o = offsets.get(i as usize).copied().unwrap_or_default();
        let (x, y) = (right + o.x, top + o.y);
        g.blit_sprite(food_texture(rotten, FoodType::Empty), x, y, size, size, white(alpha * 0.25));
        let t = if i * 2 + 1 == modified { FoodType::Half } else { FoodType::Full };
        g.blit_sprite(food_texture(rotten, t), x, y, size, size, color);
    }
}

/// `HUDOverlayHandler.drawHealthOverlay(float, float, Player, GuiGraphicsExtractor, int, int, float, int)`。
#[allow(clippy::too_many_arguments)]
fn draw_health_overlay(st: &mut State, health: f32, modified: f32, p: &dyn LocalPlayer, g: &mut dyn GuiGraphics, left: i32, top: i32, alpha: f32, ticks: i32) {
    if modified <= health {
        return;
    }
    let color = white(alpha);
    let fixed = modified.ceil() as i32;
    let hardcore = false;
    let start = (health.ceil() as f64 / 2.0).max(0.0) as i32;
    let end = ((modified / 2.0).ceil() as f64).max(0.0) as i32;
    let size = 9;
    let offsets = st.health_bar_offsets(ticks, p);
    for i in start..end {
        let o = offsets.get(i as usize).copied().unwrap_or_default();
        let (x, y) = (left + o.x, top + o.y);
        g.blit_sprite(heart_texture(hardcore, HeartType::Container), x, y, size, size, white(alpha * 0.25));
        let t = if i * 2 + 1 == fixed { HeartType::Half } else { HeartType::Full };
        g.blit_sprite(heart_texture(hardcore, t), x, y, size, size, color);
    }
}

/// `HUDOverlayHandler.drawExhaustionOverlay(float, Player, GuiGraphicsExtractor, int, int, float)`：不透明度固定 0.75（参数没用到）。
fn draw_exhaustion_overlay(exhaustion: f32, g: &mut dyn GuiGraphics, right: i32, top: i32) {
    let max = food::MAX_EXHAUSTION;
    let ratio = (exhaustion / max).max(0.0).min(1.0);
    let width = (ratio * 81.0) as i32;
    let height = 9;
    g.blit(MOD_ICONS, right - width, top, (81 - width) as f32, 18.0, width, height, 256, 256, white(0.75));
}

impl State {
    /// `HUDOverlayHandler.onClientTick`。
    pub fn on_client_tick(&mut self) {
        self.unclamped_flash_alpha += self.alpha_dir as f32 * 0.125;
        if self.unclamped_flash_alpha >= 1.5 {
            self.alpha_dir = -1;
        } else if self.unclamped_flash_alpha <= -0.5 {
            self.alpha_dir = 1;
        }
        self.flash_alpha = self.unclamped_flash_alpha.min(1.0).max(0.0) * (*self.cfg.max_hud_overlay_flash_alpha.get() as f32).min(1.0).max(0.0);
    }

    /// `HUDOverlayHandler.resetFlash`。
    pub fn reset_flash(&mut self) {
        self.flash_alpha = 0.0;
        self.unclamped_flash_alpha = 0.0;
        self.alpha_dir = 1;
    }
}

// ---------------- TextureHelper ----------------

#[derive(Clone, Copy)]
pub(crate) enum FoodType {
    Empty,
    Half,
    Full,
}

#[derive(Clone, Copy)]
enum HeartType {
    Container,
    Half,
    Full,
}

/// `TextureHelper.getFoodTexture`。
pub(crate) fn food_texture(rotten: bool, t: FoodType) -> &'static str {
    match (rotten, t) {
        (true, FoodType::Empty) => "minecraft:hud/food_empty_hunger",
        (true, FoodType::Half) => "minecraft:hud/food_half_hunger",
        (true, FoodType::Full) => "minecraft:hud/food_full_hunger",
        (false, FoodType::Empty) => "minecraft:hud/food_empty",
        (false, FoodType::Half) => "minecraft:hud/food_half",
        (false, FoodType::Full) => "minecraft:hud/food_full",
    }
}

/// `TextureHelper.getHeartTexture`。
fn heart_texture(hardcore: bool, t: HeartType) -> &'static str {
    match (hardcore, t) {
        (false, HeartType::Container) => "minecraft:hud/heart/container",
        (true, HeartType::Container) => "minecraft:hud/heart/container_hardcore",
        (false, HeartType::Full) => "minecraft:hud/heart/full",
        (true, HeartType::Full) => "minecraft:hud/heart/hardcore_full",
        (false, HeartType::Half) => "minecraft:hud/heart/half",
        (true, HeartType::Half) => "minecraft:hud/heart/hardcore_half",
    }
}

// ---------------- 缓存 ----------------

/// `squeek.appleskin.util.IntPoint`。
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IntPoint {
    pub x: i32,
    pub y: i32,
}

/// `HUDOverlayHandler.OffsetsCache`：每个界面刻算一次图标的位置偏移（跟着原版图标一起抖）。
#[derive(Default)]
struct OffsetsCache {
    food: Vec<IntPoint>,
    health: Vec<IntPoint>,
    last_gui_tick: i32,
}

impl OffsetsCache {
    /// `OffsetsCache.generate`。
    fn generate(&mut self, ticks: i32, p: &dyn LocalPlayer, random: &mut LegacyRandom, animate: bool) {
        let max_health = p.max_health();
        let absorption = p.absorption().ceil();
        let mut health_bars = ((max_health + absorption) / 2.0).ceil() as i32;
        if !(0..=1000).contains(&health_bars) {
            health_bars = 0;
        }
        let rows = (health_bars as f32 / 10.0).ceil() as i32;
        let row_height = (10 - (rows - 2)).max(3);
        let (mut shake_food, mut shake_health) = (false, false);
        if animate {
            shake_food = p.saturation() <= 0.0 && ticks % (p.food_level() * 3 + 1) == 0;
            shake_health = p.health().ceil() as f64 <= 4.0;
        }
        random.set_seed(ticks as i64 * 312_871);
        self.food.resize(10, IntPoint::default());
        self.health.resize(health_bars as usize, IntPoint::default());
        for i in (0..health_bars).rev() {
            let row = ((i + 1) as f32 / 10.0).ceil() as i32 - 1;
            let x = i % 10 * 8;
            let mut y = -(row * row_height);
            if shake_health {
                y += random.next_int(2);
            }
            self.health[i as usize] = IntPoint { x, y };
        }
        for i in 0..10 {
            let x = -(i * 8) - 9;
            let mut y = 0;
            if shake_food {
                y += random.next_int(3) - 1;
            }
            self.food[i as usize] = IntPoint { x, y };
        }
    }

    /// 这个界面刻还没算过就算一次（`animate` 是 `showVanillaAnimationsOverlay`）。
    fn update(&mut self, ticks: i32, p: &dyn LocalPlayer, random: &mut LegacyRandom, animate: bool) {
        if ticks != self.last_gui_tick {
            self.generate(ticks, p, random, animate);
            self.last_gui_tick = ticks;
        }
    }
}

/// `HUDOverlayHandler.HeldFoodCache`：每个界面刻查一次手上的食物。
#[derive(Default)]
struct HeldFoodCache {
    result: Option<Queried>,
    last_gui_tick: i32,
}

impl HeldFoodCache {
    /// `HeldFoodCache.query`。字节码里 `if (!shouldShow) result = null;` 后面紧跟着 `result = queryResult;`，
    /// 所以结果总是最后一次查询的（主手不行、副手也查过时是副手的）；照搬。
    fn query(&mut self, p: &dyn LocalPlayer, offhand: bool) {
        let mut stack = p.main_hand();
        let mut r = food::query(stack.clone());
        let mut should = r.as_ref().is_some_and(|f| food::can_consume(p, f));
        if offhand && !should {
            stack = p.off_hand();
            r = food::query(stack.clone());
            should = r.as_ref().is_some_and(|f| food::can_consume(p, f));
        }
        let _ = stack.is_some() && should;
        self.result = r;
    }

    /// `HeldFoodCache.result`（`offhand` 是 `showFoodValuesHudOverlayWhenOffhand`）。
    fn result(&mut self, ticks: i32, p: &dyn LocalPlayer, offhand: bool) -> Option<Queried> {
        if ticks != self.last_gui_tick {
            self.query(p, offhand);
            self.last_gui_tick = ticks;
        }
        self.result.clone()
    }
}

/// 原版 `LegacyRandomSource`（`java.util.Random` 的 48 位线性同余）。
struct LegacyRandom(i64);

impl LegacyRandom {
    const MULT: i64 = 0x5_DEEC_E66D;
    const MASK: i64 = (1 << 48) - 1;

    fn new(seed: i64) -> Self {
        let mut r = Self(0);
        r.set_seed(seed);
        r
    }

    fn set_seed(&mut self, seed: i64) {
        self.0 = (seed ^ Self::MULT) & Self::MASK;
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(Self::MULT).wrapping_add(0xB)) & Self::MASK;
        (self.0 >> (48 - bits)) as i32
    }

    /// `nextInt(bound)`。
    fn next_int(&mut self, bound: i32) -> i32 {
        if bound & -bound == bound {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let v = bits % bound;
            if bits - v + (bound - 1) >= 0 {
                return v;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches() {
        // new java.util.Random(42).nextInt(10) 依次是 0, 3, 8
        let mut r = LegacyRandom::new(42);
        assert_eq!([r.next_int(10), r.next_int(10), r.next_int(10)], [0, 3, 8]);
    }

    #[test]
    fn flash_cycle() {
        let mut s = State::new(Config::default());
        let mut seen = Vec::new();
        for t in 1..=24 {
            s.on_client_tick();
            if [4, 8, 12, 20, 24].contains(&t) {
                seen.push((s.flash_alpha * 1000.0).round() / 1000.0);
            }
        }
        assert_eq!(seen, [0.325, 0.65, 0.65, 0.325, 0.0]);
    }
}
