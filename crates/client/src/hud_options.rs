// 摘用 Horizon 833aa39ae crates/horizon-client-render/src/hud_layout.rs 和 crates/horizon-client/src/game/interface/hud.rs。
// 另移植同一提交 crates/horizon-client-render/src/screen_effects.rs、hud_overlays.rs 的晕影和保存淡入淡出。
// 改动：按游戏刻取眼部光照，按实时时钟读取单人写线程。晕影颜色交给最终合成。
// 改动：从本项目的预测手和既有射线结果取状态。准星走反色着色器，快捷栏走界面图集。
use crate::camera::Controller;

pub struct Vignette(f32);

impl Default for Vignette {
    fn default() -> Self {
        Self(1.0)
    }
}

impl Vignette {
    pub fn tick(&mut self, raw: u8, ambient: f32) {
        let light = raw.min(15) as f32 / 15.0;
        let curved = light / (4.0 - 3.0 * light);
        let target = (1.0 - (curved + ambient * (1.0 - curved))).clamp(0.0, 1.0);
        self.0 += (target - self.0) * 0.01;
    }

    pub fn color(&self, enabled: bool, warning: f32) -> [f32; 3] {
        if !enabled { return [0.0; 3]; }
        let warning = warning.clamp(0.0, 1.0);
        let gb = self.0 + (1.0 - self.0) * warning;
        [self.0 * (1.0 - warning), gb, gb]
    }
}

#[derive(Default)]
pub struct SavingIndicator {
    last: f32,
    value: f32,
    elapsed: f32,
}

impl SavingIndicator {
    /// 暂停仍按实时时间推进，插值用 DeltaTracker.getRealtimeDeltaTicks。
    pub fn frame(&mut self, dt: f32, single: Option<bool>, enabled: bool) -> u32 {
        let Some(saving) = single else {
            *self = Self::default();
            return 0;
        };
        let delta = dt.max(0.0) * 20.0;
        self.elapsed += delta.min(10.0);
        while self.elapsed >= 1.0 {
            self.elapsed -= 1.0;
            self.last = self.value;
            self.value += (if saving { 1.0 } else { 0.0 } - self.value) * 0.2;
        }
        if !enabled { return 0; }
        let fade = (self.last + (self.value - self.last) * delta).clamp(0.0, 1.0);
        (255.0 * fade).floor() as u32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Attack {
    #[default]
    None,
    Cross(u8),
    Full,
    Bar(u8),
}

impl Attack {
    pub fn at(mode: u8, ticks: u32, speed: f32, target: bool) -> Self {
        let delay = 20.0 / speed.max(0.0);
        let scale = (ticks as f32 / delay).clamp(0.0, 1.0);
        match mode {
            1 if scale >= 1.0 && delay > 5.0 && target => Self::Full,
            1 if scale < 1.0 => Self::Cross((scale * 17.0) as u8),
            2 if scale < 1.0 => Self::Bar((scale * 19.0) as u8),
            _ => Self::None,
        }
    }

    pub fn read(camera: &Controller, mode: u8) -> Self {
        let game = &camera.game;
        let hands = if camera.remote() { camera.predictor.hands() } else { &game.hands_on };
        let v = &game.player.vitals;
        let speed = v.weapon.1;
        let speed = v.attribute(sim::attribute::ATTACK_SPEED, speed as f64 - 4.0, 1.0).map_or(speed, |v| v as f32);
        let cue = Self::at(mode, hands.attack_strength(), speed, true);
        if cue != Self::Full {
            return cue;
        }
        let Some(distance) = camera.interact.living_target(camera) else { return Self::None };
        let active = if hands.eating.is_some_and(|e| e.off) { &game.inv.offhand } else { &game.inv.items[game.inv.selected] };
        let range = active.as_ref().and_then(|s| sim::components::get(s, "minecraft:attack_range"));
        if in_range(range.as_ref(), game.player.mode == sim::player::GameMode::Creative, distance) { cue } else { Self::None }
    }

    pub fn cross(self) -> u8 {
        match self {
            Self::Cross(n) => n + 1,
            Self::Full => 18,
            _ => 0,
        }
    }

    pub fn bar_rect(self, w: i32, h: i32, left: bool) -> Option<(i32, i32, i32)> {
        let Self::Bar(n) = self else { return None };
        Some((w / 2 + if left { -113 } else { 97 }, h - 20, n as i32))
    }
}

/// AttackRange.isInRange 按眼睛到命中点的距离算，边距先按单精度加减。
pub fn in_range(range: Option<&sim::commands::nbt::Tag>, creative: bool, distance: f64) -> bool {
    use sim::commands::nbt::Tag;
    let Some(Tag::Compound(fields)) = range else { return true };
    let field = |name: &str, default: f32| fields.get(name).and_then(Tag::as_f64).map_or(default, |n| n as f32);
    let margin = field("hitbox_margin", 0.3);
    let (min, max) = if creative {
        (field("min_creative_reach", 0.0), field("max_creative_reach", 5.0))
    } else {
        (field("min_reach", 0.0), field("max_reach", 3.0))
    };
    ((min - margin) as f64..=(max + margin) as f64).contains(&distance)
}

/// 复用准星编译入口。后三幅按原版界面尺寸采样，避免高清包按纹素大小放大指示器。
pub struct Crosshair {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub fn crosshair(jar: &mut assets::Jar) -> Option<Crosshair> {
    let assets::Rgba { width, height, mut pixels } = jar.texture("gui/sprites/hud/crosshair").ok()?;
    for (part, h) in [("background", 4), ("progress", 4), ("full", 16)] {
        let image = jar.texture(&format!("gui/sprites/hud/crosshair_attack_indicator_{part}")).ok()
            .filter(|im| im.width > 0 && im.height > 0);
        for y in 0..h {
            for x in 0..16 {
                let pixel = image.as_ref().map_or([0; 4], |im| im.get(x * im.width / 16, y * im.height / h));
                pixels.extend_from_slice(&pixel);
            }
        }
    }
    Some(Crosshair { width, height, pixels })
}
