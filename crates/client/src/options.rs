//! 设置和按键绑定（默认值、范围、标签照原版 Options.java），存在 options.json。
//! 只列真的会起作用的选项；原版里还没有对应功能的不放。

use serde::{Deserialize, Serialize};

fn attack_mode<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value.as_i64().map_or(1, |id| id.rem_euclid(3) as u8))
}
use std::collections::BTreeMap;
use winit::keyboard::KeyCode;

pub const UNLIMITED: u32 = 260;
/// 声音类别（SoundSource），顺序 = 音频混音器里的下标。
pub const SOUND_CATEGORIES: [&str; audio::CATEGORIES] = ["master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient", "voice", "ui"];
pub const SND_MUSIC: usize = 1;
pub const SND_WEATHER: usize = 3;
pub const SND_BLOCK: usize = 4;
/// 友好生物。
pub const SND_NEUTRAL: usize = 6;
pub const SND_PLAYER: usize = 7;
pub const SND_AMBIENT: usize = 8;
pub const SND_UI: usize = 10;
/// 皮肤外层（PlayerModelPart，披风没有）。
pub const MODEL_PARTS: [&str; 7] = ["jacket", "left_sleeve", "right_sleeve", "left_pants_leg", "right_pants_leg", "hat", "cape"];
/// `cape` 在 [`MODEL_PARTS`] 里的下标。
pub const CAPE: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Bind {
    Key(KeyCode),
    /// 0 左 1 右 2 中 3 后退 4 前进，再往后是其他键。
    Mouse(u16),
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Act {
    Forward,
    Left,
    Back,
    Right,
    Jump,
    Sneak,
    Sprint,
    Perspective,
    Screenshot,
    /// 打开数据包给的快捷操作对话框。
    QuickActions,
    Fullscreen,
    ToggleGui,
    GameMode,
    Use,
    Attack,
    Pick,
    Inventory,
    Chat,
    Command,
    SwapHands,
    Drop,
    Hotbar1,
    Hotbar2,
    Hotbar3,
    Hotbar4,
    Hotbar5,
    Hotbar6,
    Hotbar7,
    Hotbar8,
    Hotbar9,
    ShaderPanel,
    Stats,
    DebugOptions,
Occlusion,
    FreezeCull,
    ProjectorFlip,
}

pub struct KeyDef {
    pub act: Act,
    /// 语言键；没有原版对应的直接写中文。
    pub name: &'static str,
    pub category: &'static str,
    pub default: Bind,
}

const MOVE: &str = "key.category.minecraft.movement";
const MISC: &str = "key.category.minecraft.misc";
const PLAY: &str = "key.category.minecraft.gameplay";
const INV: &str = "key.category.minecraft.inventory";
const DEBUG: &str = "key.category.minecraft.debug";
const TALK: &str = "key.category.minecraft.multiplayer";

const fn eff(act: Act, name: &'static str, category: &'static str, default: Bind) -> KeyDef {
    KeyDef { act, name, category, default }
}

const fn k(act: Act, name: &'static str, category: &'static str, key: KeyCode) -> KeyDef {
    KeyDef { act, name, category, default: Bind::Key(key) }
}

/// 默认键位，原版有的照原版。
pub static KEYS: &[KeyDef] = &[
    k(Act::Forward, "key.forward", MOVE, KeyCode::KeyW),
    k(Act::Left, "key.left", MOVE, KeyCode::KeyA),
    k(Act::Back, "key.back", MOVE, KeyCode::KeyS),
    k(Act::Right, "key.right", MOVE, KeyCode::KeyD),
    k(Act::Jump, "key.jump", MOVE, KeyCode::Space),
    k(Act::Sneak, "key.sneak", MOVE, KeyCode::ShiftLeft),
    k(Act::Sprint, "key.sprint", MOVE, KeyCode::ControlLeft),
    k(Act::Screenshot, "key.screenshot", MISC, KeyCode::F2),
    k(Act::Perspective, "key.togglePerspective", MISC, KeyCode::F5),
    k(Act::QuickActions, "key.quickActions", MISC, KeyCode::KeyG),
    k(Act::Fullscreen, "key.fullscreen", MISC, KeyCode::F11),
    k(Act::ToggleGui, "key.toggleGui", MISC, KeyCode::F1),
    k(Act::ShaderPanel, "光影面板", MISC, KeyCode::F7),
    // 沉浸原油 `key.projector_flip`；以前写在开地图的键里
    k(Act::ProjectorFlip, "镜像投影", MISC, KeyCode::KeyM),
    KeyDef { act: Act::Use, name: "key.use", category: PLAY, default: Bind::Mouse(1) },
    KeyDef { act: Act::Attack, name: "key.attack", category: PLAY, default: Bind::Mouse(0) },
    KeyDef { act: Act::Pick, name: "key.pickItem", category: PLAY, default: Bind::Mouse(2) },
    k(Act::Inventory, "key.inventory", INV, KeyCode::KeyE),
    k(Act::Chat, "key.chat", TALK, KeyCode::KeyT),
    k(Act::Command, "key.command", TALK, KeyCode::Slash),
    k(Act::SwapHands, "key.swapOffhand", INV, KeyCode::KeyF),
    k(Act::Drop, "key.drop", INV, KeyCode::KeyQ),
    k(Act::Hotbar1, "key.hotbar.1", INV, KeyCode::Digit1),
    k(Act::Hotbar2, "key.hotbar.2", INV, KeyCode::Digit2),
    k(Act::Hotbar3, "key.hotbar.3", INV, KeyCode::Digit3),
    k(Act::Hotbar4, "key.hotbar.4", INV, KeyCode::Digit4),
    k(Act::Hotbar5, "key.hotbar.5", INV, KeyCode::Digit5),
    k(Act::Hotbar6, "key.hotbar.6", INV, KeyCode::Digit6),
    k(Act::Hotbar7, "key.hotbar.7", INV, KeyCode::Digit7),
    k(Act::Hotbar8, "key.hotbar.8", INV, KeyCode::Digit8),
    k(Act::Hotbar9, "key.hotbar.9", INV, KeyCode::Digit9),
    k(Act::Stats, "key.debug.overlay", DEBUG, KeyCode::F3),
    // 按着 F3 才算
    k(Act::DebugOptions, "key.debug.debugOptions", DEBUG, KeyCode::F6),
    // 按着 F3 才算（原版 keyDebugSwitchGameMode）
    k(Act::GameMode, "key.debug.switchGameMode", DEBUG, KeyCode::F4),
    k(Act::Occlusion, "开关遮挡剔除", DEBUG, KeyCode::F8),
    k(Act::FreezeCull, "冻结剔除相机", DEBUG, KeyCode::F9),
];

/// 有用的按键：老模组（`world::old`）没装时，它的按键不列出来，按了也没反应。
pub fn keys() -> impl Iterator<Item = &'static KeyDef> {
    KEYS.iter().filter(|k| k.act.owner().is_none_or(world::old::on))
}

impl Act {
    /// 是哪个老模组的按键；原版的和本项目自己的是 None。
    fn owner(self) -> Option<&'static str> {
        Some(match self {
            Act::ProjectorFlip => "immersivepetroleum",
            _ => return None,
        })
    }

    pub fn def(self) -> &'static KeyDef {
        KEYS.iter().find(|k| k.act == self).expect("按键表里缺一项")
    }

    /// 快捷栏 1–9 的下标。
    pub fn hotbar(self) -> Option<usize> {
        let i = self as usize;
        let first = Act::Hotbar1 as usize;
        (first..first + 9).contains(&i).then(|| i - first)
    }
}

/// 设置界面上的一项。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opt {
    Fov,
    Sensitivity,
    WheelSensitivity,
    DiscreteScroll,
    InvertX,
    InvertY,
    CursorChanges,
    FramerateLimit,
    Vsync,
    InactivityFps,
    GuiScale,
    DebugGuiScale,
    Fullscreen,
    Gamma,
    RenderDistance,
    FarView,
    LodLevels,
    Blur,
    Clouds,
    CloudRange,
    Volume(usize),
    SoundDevice,
    BuiltinShaders,
    ShaderPack,
    MusicFrequency,
    ToggleSneak,
    ToggleSprint,
    ToggleAttack,
    ToggleUse,
    AutoJump,
    SprintWindow,
    BobView,
    ShowAutosaveIndicator,
    Vignette,
    AttackIndicator,
    FovEffect,
    PanoramaSpeed,
    HideSplash,
    ModelPart(usize),
    SimulationDistance,
    SmoothLighting,
    Particles,
    MipmapLevels,
    EntityDistance,
    WeatherRadius,
    MainHand,
    TextBackgroundOpacity,
    TextBackground,
    ChatOpacity,
    ChatLineSpacing,
    NotificationTime,
    ScreenEffect,
    DamageTilt,
    HideLightning,
}

/// 主手，存的名字照原版 `HumanoidArm`。
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainHand {
    #[serde(rename = "left")]
    Left,
    #[serde(rename = "right")]
    Right,
}

/// 云的样式，存的名字照原版 `CloudStatus`。
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudStatus {
    #[serde(rename = "false")]
    Off,
    #[serde(rename = "fast")]
    Fast,
    #[serde(rename = "true")]
    Fancy,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Options {
    pub fov: i32,
    pub sensitivity: f64,
    pub wheel_sensitivity: f64,
    pub discrete_scroll: bool,
    pub invert_x: bool,
    pub invert_y: bool,
    pub cursor_changes: bool,
    /// 配方书（工作台和背包、熔炉、高炉、烟熏炉）：开着没、只看能做的没。
    pub recipe_book: [[bool; 2]; 4],
    /// 10–260，260 = 不限。
    pub framerate_limit: u32,
    pub vsync: bool,
    /// 无操作时也降帧（否则只在最小化时）。
    pub inactivity_afk: bool,
    /// 0 = 自动。
    pub gui_scale: u32,
    /// F3 的字多大：-1 和界面一样，0 = 最大的一半。
    pub debug_gui_scale: i32,
    pub fullscreen: bool,
    pub gamma: f32,
    /// 多近以内真的加载方块（区块）；再远的只画简化的地表和树。换过名字：旧设置里的 32 + 6 级不再沿用。
    #[serde(rename = "load_distance")]
    pub render_distance: i32,
    /// 渲染距离以外画不画远景。原版没有，默认关。
    pub far_view: bool,
    /// 开着远景时画几级（1..=7）；没开也留着。真正用的是 [`Self::levels`]。
    #[serde(rename = "far_levels")]
    pub lod_levels: u32,
    pub blur: i32,
    pub clouds: CloudStatus,
    /// 云画多远（区块），2–128。
    pub cloud_range: i32,
    pub volumes: BTreeMap<String, f32>,
    pub sound_device: Option<String>,
    /// 内置光影（和体积云）；关着就是原版的样子。
    pub builtin_shaders: bool,
    /// `run/shaderpacks/` 里的哪个，没有就是关。
    pub shader_pack: Option<String>,
    /// 选中的资源包，照原版 `options.txt`：编号，最下面的在最前，`vanilla` 是官方资源。空的就是一个也没选。
    #[serde(rename = "resourcePacks")]
    pub resource_packs: Vec<String>,
    /// 里面不兼容、玩家点过"是"的。
    #[serde(rename = "incompatibleResourcePacks")]
    pub incompatible_resource_packs: Vec<String>,
    /// 0 默认 1 频繁 2 持续。
    pub music_frequency: u8,
    pub toggle_sneak: bool,
    pub toggle_sprint: bool,
    pub toggle_attack: bool,
    pub toggle_use: bool,
    pub auto_jump: bool,
    pub sprint_window: i32,
    pub bob_view: bool,
    pub show_autosave_indicator: bool,
    pub vignette: bool,
    /// AttackIndicatorStatus：关闭、准星、快捷栏。
    #[serde(deserialize_with = "attack_mode")]
    pub attack_indicator: u8,
    pub fov_effect: f32,
    pub panorama_speed: f32,
    pub hide_splash: bool,
    pub model_parts: BTreeMap<String, bool>,
    /// 多近以内的世界在走（区块）；没加载的地方走不了，真正用的不超过渲染距离。
    /// 从这里到 `notification_time` 存的键名照原版 `options.txt`。
    #[serde(rename = "simulationDistance")]
    pub simulation_distance: i32,
    /// 平滑光照（`ambientOcclusion`）。
    #[serde(rename = "ao")]
    pub smooth_lighting: bool,
    /// `ParticleStatus`：0 全部，1 减少，2 最少。
    pub particles: u8,
    #[serde(rename = "mipmapLevels")]
    pub mipmap_levels: i32,
    #[serde(rename = "entityDistanceScaling")]
    pub entity_distance: f32,
    /// 雨雪画多远（格）。
    #[serde(rename = "weatherRadius")]
    pub weather_radius: i32,
    #[serde(rename = "mainHand")]
    pub main_hand: MainHand,
    #[serde(rename = "textBackgroundOpacity")]
    pub text_background: f32,
    #[serde(rename = "backgroundForChatOnly")]
    pub background_for_chat_only: bool,
    #[serde(rename = "chatOpacity")]
    pub chat_opacity: f32,
    #[serde(rename = "chatLineSpacing")]
    pub chat_line_spacing: f32,
    #[serde(rename = "notificationDisplayTime")]
    pub notification_time: f32,
    #[serde(rename = "screenEffectScale")]
    pub screen_effect: f32,
    #[serde(rename = "damageTiltStrength")]
    pub damage_tilt: f32,
    #[serde(rename = "hideLightningFlashes")]
    pub hide_lightning: bool,
    pub language: String,
    /// 只存改过的键位。读的时候跳过认不得的（以前有、后来去掉的操作），不让整份设置作废。
    #[serde(deserialize_with = "known_keys")]
    pub keys: BTreeMap<Act, Bind>,
    /// 模组按键的绑定，键是按键名字；启动时只留已注册的（mod-client-ui D3，见 `modkeys.rs`）。
    pub mod_keys: BTreeMap<String, Bind>,
    /// 改过绑定的模组按键带的修饰键：`SHIFT`、`CONTROL`、`ALT`；`mod_keys` 里有、这里没有的不带（mod-client-events D7）。
    pub mod_key_modifiers: BTreeMap<String, String>,
    /// 标题画面上的大字。
    pub game_title: String,
    /// 上次直接连接的地址，照 `Options.lastMpIp`。
    pub last_mp_ip: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            fov: 70,
            sensitivity: 0.5,
            wheel_sensitivity: 1.0,
            discrete_scroll: false,
            invert_x: false,
            invert_y: false,
            cursor_changes: true,
            recipe_book: [[false; 2]; 4],
            framerate_limit: UNLIMITED,
            vsync: false,
            inactivity_afk: true,
            gui_scale: 0,
            debug_gui_scale: 0,
            fullscreen: false,
            gamma: 0.5,
            render_distance: 12,
            far_view: false,
            lod_levels: 7,
            blur: 5,
            clouds: CloudStatus::Fancy,
            cloud_range: 128,
            volumes: BTreeMap::new(),
            sound_device: None,
            builtin_shaders: false,
            shader_pack: None,
            resource_packs: Vec::new(),
            incompatible_resource_packs: Vec::new(),
            music_frequency: 0,
            toggle_sneak: false,
            toggle_sprint: false,
            toggle_attack: false,
            toggle_use: false,
            auto_jump: false,
            sprint_window: 7,
            bob_view: true,
            show_autosave_indicator: true,
            vignette: true,
            attack_indicator: 1,
            fov_effect: 1.0,
            panorama_speed: 1.0,
            hide_splash: false,
            model_parts: BTreeMap::new(),
            simulation_distance: 12,
            smooth_lighting: true,
            particles: 0,
            mipmap_levels: 4,
            entity_distance: 1.0,
            weather_radius: 10,
            main_hand: MainHand::Right,
            text_background: 0.5,
            background_for_chat_only: true,
            chat_opacity: 1.0,
            chat_line_spacing: 0.0,
            notification_time: 1.0,
            screen_effect: 1.0,
            damage_tilt: 1.0,
            hide_lightning: false,
            language: "zh_cn".into(),
            keys: BTreeMap::new(),
            mod_keys: BTreeMap::new(),
            mod_key_modifiers: BTreeMap::new(),
            game_title: "Minecraft".into(),
            last_mp_ip: String::new(),
        }
    }
}

type Tr<'a> = &'a dyn Fn(&str) -> String;

/// 原版 String.format：%s、%1$s、%%。
pub fn format(pattern: &str, args: &[&str]) -> String {
    let (mut out, mut next, mut it) = (String::new(), 0, pattern.chars().peekable());
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut num = String::new();
        while let Some(d) = it.peek().filter(|c| c.is_ascii_digit()) {
            num.push(*d);
            it.next();
        }
        match it.next() {
            Some('%') => out.push('%'),
            Some('$') => {
                it.next();
                out.push_str(num.parse::<usize>().ok().and_then(|i| args.get(i.wrapping_sub(1))).unwrap_or(&""));
            }
            _ => {
                out.push_str(args.get(next).unwrap_or(&""));
                next += 1;
            }
        }
    }
    out
}

/// OptionInstance.IntRange：整数 ↔ 滑块 0..1。
fn int_to_slider(v: i32, min: i32, max: i32) -> f32 {
    match v {
        v if v <= min => 0.0,
        v if v >= max => 1.0,
        v => (v as f32 + 0.5 - min as f32) / (max + 1 - min) as f32,
    }
}

fn slider_to_int(s: f32, min: i32, max: i32) -> i32 {
    min + (s.clamp(0.0, 0.99999) * (max + 1 - min) as f32).floor() as i32
}

fn known_keys<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<Act, Bind>, D::Error> {
    let all = BTreeMap::<String, Bind>::deserialize(d)?;
    Ok(all.into_iter().filter_map(|(k, b)| Some((serde_json::from_value(k.into()).ok()?, b))).collect())
}

impl Options {
    /// 读设置；文件坏了就改名留着，用默认值。
    pub fn load() -> Self {
        let file = crate::paths::options();
        match std::fs::read_to_string(&file) {
            Ok(s) => Self::parse(&s).unwrap_or_else(|e| {
                eprintln!("{} 读不了（{e}），改用默认设置，原文件改名为 options.json.damaged", file.display());
                let _ = std::fs::rename(&file, file.with_extension("json.damaged"));
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    /// 报给服务器的主手（`HumanoidArm`：0 左手，1 右手）和粒子（`ParticleStatus`）。
    pub fn told(&self) -> (u8, u8) {
        ((self.main_hand == MainHand::Right) as u8, self.particles)
    }

    /// 从 `options.json` 的内容读设置：超出范围的值收回范围里。
    pub fn parse(s: &str) -> Result<Self, String> {
        let mut o: Self = serde_json::from_str(s).map_err(|e| e.to_string())?;
        o.fov = o.fov.clamp(30, 110);
        o.sensitivity = o.sensitivity.clamp(0.0, 1.0);
        o.wheel_sensitivity = o.wheel_sensitivity.clamp(0.01, 10.0);
        o.framerate_limit = o.framerate_limit.clamp(10, UNLIMITED);
        o.gamma = o.gamma.clamp(0.0, 1.0);
        o.render_distance = o.render_distance.clamp(2, 32);
        // 以前 0 是关，现在开关是 far_view
        o.lod_levels = if o.lod_levels == 0 { 7 } else { o.lod_levels.min(7) };
        o.blur = o.blur.clamp(0, 10);
        o.cloud_range = o.cloud_range.clamp(2, 128);
        o.sprint_window = o.sprint_window.clamp(0, 10);
        o.simulation_distance = o.simulation_distance.clamp(5, 32);
        o.particles = o.particles.min(2);
        o.mipmap_levels = o.mipmap_levels.clamp(0, 4);
        o.entity_distance = o.entity_distance.clamp(0.5, 5.0);
        o.weather_radius = o.weather_radius.clamp(3, 10);
        o.notification_time = o.notification_time.clamp(0.5, 10.0);
        for v in [&mut o.text_background, &mut o.chat_opacity, &mut o.chat_line_spacing, &mut o.screen_effect, &mut o.damage_tilt] {
            *v = v.clamp(0.0, 1.0);
        }
        Ok(o)
    }

    pub fn save(&self) {
        let file = crate::paths::options();
        let tmp = file.with_extension("json.tmp");
        let r = serde_json::to_string_pretty(self)
            .map_err(|e| e.to_string())
            .and_then(|s| std::fs::write(&tmp, s).and_then(|()| std::fs::rename(&tmp, &file)).map_err(|e| e.to_string()));
        if let Err(e) = r {
            eprintln!("设置没存上：{e}");
        }
    }

    pub fn volume(&self, i: usize) -> f32 {
        self.volumes.get(SOUND_CATEGORIES[i]).copied().unwrap_or(1.0).clamp(0.0, 1.0)
    }

    pub fn volume_array(&self) -> [f32; audio::CATEGORIES] {
        std::array::from_fn(|i| self.volume(i))
    }

    pub fn model_part(&self, i: usize) -> bool {
        self.model_parts.get(MODEL_PARTS[i]).copied().unwrap_or(true)
    }

    pub fn model_mask(&self) -> u8 {
        (0..6).fold(0, |m, i| m | (self.model_part(i) as u8) << i)
    }

    // ---------- 按键 ----------

    pub fn bind(&self, a: Act) -> Bind {
        self.keys.get(&a).copied().unwrap_or(a.def().default)
    }

    pub fn set_bind(&mut self, a: Act, b: Bind) {
        if b == a.def().default {
            self.keys.remove(&a);
        } else {
            self.keys.insert(a, b);
        }
    }

    pub fn is_default(&self, a: Act) -> bool {
        self.bind(a) == a.def().default
    }

    /// 绑了这个键的所有动作。
    pub fn acts(&self, b: Bind) -> Vec<Act> {
        keys().map(|k| k.act).filter(|&a| b != Bind::None && self.bind(a) == b).collect()
    }

    /// 远景画几级，没开是 0。
    pub fn levels(&self) -> u32 {
        if self.far_view { self.lod_levels } else { 0 }
    }

    // ---------- 界面 ----------

    fn toggle(&mut self, o: Opt) -> Option<&mut bool> {
        Some(match o {
            Opt::DiscreteScroll => &mut self.discrete_scroll,
            Opt::InvertX => &mut self.invert_x,
            Opt::InvertY => &mut self.invert_y,
            Opt::CursorChanges => &mut self.cursor_changes,
            Opt::Vsync => &mut self.vsync,
            Opt::FarView => &mut self.far_view,
            Opt::InactivityFps => &mut self.inactivity_afk,
            Opt::Fullscreen => &mut self.fullscreen,
            Opt::ToggleSneak => &mut self.toggle_sneak,
            Opt::ToggleSprint => &mut self.toggle_sprint,
            Opt::ToggleAttack => &mut self.toggle_attack,
            Opt::ToggleUse => &mut self.toggle_use,
            Opt::AutoJump => &mut self.auto_jump,
            Opt::BobView => &mut self.bob_view,
            Opt::ShowAutosaveIndicator => &mut self.show_autosave_indicator,
            Opt::Vignette => &mut self.vignette,
            Opt::BuiltinShaders => &mut self.builtin_shaders,
            Opt::HideSplash => &mut self.hide_splash,
            Opt::SmoothLighting => &mut self.smooth_lighting,
            Opt::TextBackground => &mut self.background_for_chat_only,
            Opt::HideLightning => &mut self.hide_lightning,
            Opt::ModelPart(i) => self.model_parts.entry(MODEL_PARTS[i].into()).or_insert(true),
            _ => return None,
        })
    }

    /// 滑块类选项的位置 0..1；None = 点一下换一个值的按钮。
    pub fn slider(&self, o: Opt) -> Option<f32> {
        Some(match o {
            Opt::Fov => int_to_slider(self.fov, 30, 110),
            Opt::Sensitivity => self.sensitivity as f32,
            Opt::WheelSensitivity => int_to_slider((self.wheel_sensitivity.log10() * 100.0).round() as i32, -200, 100),
            Opt::FramerateLimit => int_to_slider(self.framerate_limit as i32 / 10, 1, 26),
            Opt::Gamma => self.gamma,
            Opt::RenderDistance => int_to_slider(self.render_distance, 2, 32),
            Opt::LodLevels => int_to_slider(self.lod_levels as i32, 1, 7),
            Opt::Blur => int_to_slider(self.blur, 0, 10),
            Opt::CloudRange => int_to_slider(self.cloud_range, 2, 128),
            Opt::Volume(i) => self.volume(i),
            Opt::SprintWindow => int_to_slider(self.sprint_window, 0, 10),
            Opt::FovEffect => self.fov_effect.max(0.0).sqrt(),
            Opt::PanoramaSpeed => self.panorama_speed,
            Opt::SimulationDistance => int_to_slider(self.simulation_distance, 5, 32),
            Opt::MipmapLevels => int_to_slider(self.mipmap_levels, 0, 4),
            Opt::EntityDistance => int_to_slider((self.entity_distance * 4.0).round() as i32, 2, 20),
            Opt::WeatherRadius => int_to_slider(self.weather_radius, 3, 10),
            Opt::NotificationTime => int_to_slider((self.notification_time * 10.0).round() as i32, 5, 100),
            Opt::TextBackgroundOpacity => self.text_background,
            Opt::ChatOpacity => self.chat_opacity,
            Opt::ChatLineSpacing => self.chat_line_spacing,
            Opt::ScreenEffect => self.screen_effect,
            Opt::DamageTilt => self.damage_tilt,
            _ => return None,
        })
    }

    /// 拖动滑块。返回值真的变了没有。
    pub fn set_slider(&mut self, o: Opt, s: f32) -> bool {
        let before = self.slider(o);
        let s = s.clamp(0.0, 1.0);
        match o {
            Opt::Fov => self.fov = slider_to_int(s, 30, 110),
            Opt::Sensitivity => self.sensitivity = s as f64,
            Opt::WheelSensitivity => self.wheel_sensitivity = 10f64.powf(slider_to_int(s, -200, 100) as f64 / 100.0),
            Opt::FramerateLimit => self.framerate_limit = slider_to_int(s, 1, 26) as u32 * 10,
            Opt::Gamma => self.gamma = s,
            Opt::RenderDistance => self.render_distance = slider_to_int(s, 2, 32),
            Opt::LodLevels => self.lod_levels = slider_to_int(s, 1, 7) as u32,
            Opt::Blur => self.blur = slider_to_int(s, 0, 10),
            Opt::CloudRange => self.cloud_range = slider_to_int(s, 2, 128),
            Opt::Volume(i) => {
                self.volumes.insert(SOUND_CATEGORIES[i].into(), s);
            }
            Opt::SprintWindow => self.sprint_window = slider_to_int(s, 0, 10),
            Opt::FovEffect => self.fov_effect = s * s,
            Opt::PanoramaSpeed => self.panorama_speed = s,
            Opt::SimulationDistance => self.simulation_distance = slider_to_int(s, 5, 32),
            Opt::MipmapLevels => self.mipmap_levels = slider_to_int(s, 0, 4),
            Opt::EntityDistance => self.entity_distance = slider_to_int(s, 2, 20) as f32 / 4.0,
            Opt::WeatherRadius => self.weather_radius = slider_to_int(s, 3, 10),
            Opt::NotificationTime => self.notification_time = slider_to_int(s, 5, 100) as f32 / 10.0,
            Opt::TextBackgroundOpacity => self.text_background = s,
            Opt::ChatOpacity => self.chat_opacity = s,
            Opt::ChatLineSpacing => self.chat_line_spacing = s,
            Opt::ScreenEffect => self.screen_effect = s,
            Opt::DamageTilt => self.damage_tilt = s,
            _ => {}
        }
        self.slider(o) != before
    }

    /// 方向键调滑块：整数项一格，百分比项 1/(宽−8)（AbstractSliderButton）。
    pub fn nudge(&mut self, o: Opt, dir: i32, width: f32) -> bool {
        let Some(s) = self.slider(o) else { return false };
        let step = match o {
            Opt::Fov => 1.0 / 81.0,
            Opt::WheelSensitivity => 1.0 / 301.0,
            Opt::FramerateLimit => 1.0 / 26.0,
            Opt::RenderDistance => 1.0 / 31.0,
            Opt::LodLevels => 1.0 / 7.0,
            Opt::CloudRange => 1.0 / 127.0,
            Opt::Blur | Opt::SprintWindow => 1.0 / 11.0,
            Opt::SimulationDistance => 1.0 / 28.0,
            Opt::MipmapLevels => 1.0 / 5.0,
            Opt::EntityDistance => 1.0 / 19.0,
            Opt::WeatherRadius => 1.0 / 8.0,
            Opt::NotificationTime => 1.0 / 96.0,
            _ => 1.0 / (width - 8.0),
        };
        self.set_slider(o, s + step * dir as f32)
    }

    /// 点按钮：换到下一个值（dir = −1 上一个）。max_scale = 当前窗口允许的最大界面尺寸。
    /// `devices`：声音输出设备，或者光影包。
    pub fn cycle(&mut self, o: Opt, dir: i32, max_scale: u32, devices: &[String]) {
        if let Some(b) = self.toggle(o) {
            *b = !*b;
            return;
        }
        let step = |i: usize, n: usize| (i as i32 + dir).rem_euclid(n as i32) as usize;
        match o {
            Opt::GuiScale => self.gui_scale = step(self.gui_scale.min(max_scale) as usize, max_scale as usize + 1) as u32,
            Opt::DebugGuiScale => self.debug_gui_scale = step((self.debug_gui_scale + 1).clamp(0, max_scale as i32 + 1) as usize, max_scale as usize + 2) as i32 - 1,
            Opt::Clouds => {
                let all = [CloudStatus::Off, CloudStatus::Fast, CloudStatus::Fancy];
                self.clouds = all[step(self.clouds as usize, all.len())];
            }
            Opt::Particles => self.particles = step(self.particles.min(2) as usize, 3) as u8,
            Opt::AttackIndicator => self.attack_indicator = step(self.attack_indicator as usize, 3) as u8,
            Opt::MainHand => self.main_hand = if self.main_hand == MainHand::Left { MainHand::Right } else { MainHand::Left },
            Opt::MusicFrequency => self.music_frequency = step(self.music_frequency.min(2) as usize, 3) as u8,
            Opt::ShaderPack => {
                let cur = self.shader_pack.as_ref().and_then(|d| devices.iter().position(|x| x == d)).map_or(0, |i| i + 1);
                self.shader_pack = step(cur, devices.len() + 1).checked_sub(1).map(|i| devices[i].clone());
            }
            Opt::SoundDevice => {
                let cur = self.sound_device.as_ref().and_then(|d| devices.iter().position(|x| x == d)).map_or(0, |i| i + 1);
                let n = step(cur, devices.len() + 1);
                self.sound_device = n.checked_sub(1).map(|i| devices[i].clone());
            }
            _ => {}
        }
    }

    pub fn label(&self, o: Opt, tr: Tr) -> String {
        let value = |k: &str, v: String| format(&tr("options.generic_value"), &[&tr(k), &v]);
        let percent = |k: &str, v: f32| format(&tr("options.percent_value"), &[&tr(k), &((v * 100.0 + 1e-3) as i32).to_string()]);
        let percent_off = |k: &str, v: f32| if v == 0.0 { value(k, tr("options.off")) } else { percent(k, v) };
        let on = |k: &str, b: bool| value(k, tr(if b { "options.on" } else { "options.off" }));
        let hold = |k: &str, b: bool| value(k, tr(if b { "options.key.toggle" } else { "options.key.hold" }));
        match o {
            Opt::Fov => match self.fov {
                70 => value("options.fov", tr("options.fov.min")),
                110 => value("options.fov", tr("options.fov.max")),
                v => value("options.fov", v.to_string()),
            },
            Opt::Sensitivity if self.sensitivity == 0.0 => value("options.sensitivity", tr("options.sensitivity.min")),
            Opt::Sensitivity if self.sensitivity == 1.0 => value("options.sensitivity", tr("options.sensitivity.max")),
            Opt::Sensitivity => percent("options.sensitivity", self.sensitivity as f32 * 2.0),
            Opt::WheelSensitivity => value("options.mouseWheelSensitivity", format!("{:.2}", self.wheel_sensitivity)),
            Opt::DiscreteScroll => on("options.discrete_mouse_scroll", self.discrete_scroll),
            Opt::InvertX => on("options.invertMouseX", self.invert_x),
            Opt::InvertY => on("options.invertMouseY", self.invert_y),
            Opt::CursorChanges => on("options.allowCursorChanges", self.cursor_changes),
            Opt::FramerateLimit if self.framerate_limit >= UNLIMITED => value("options.framerateLimit", tr("options.framerateLimit.max")),
            Opt::FramerateLimit => value("options.framerateLimit", format(&tr("options.framerate"), &[&self.framerate_limit.to_string()])),
            Opt::Vsync => on("options.vsync", self.vsync),
            Opt::InactivityFps => {
                let v = if self.inactivity_afk { "options.inactivityFpsLimit.afk" } else { "options.inactivityFpsLimit.minimized" };
                value("options.inactivityFpsLimit", tr(v))
            }
            Opt::GuiScale => value("options.guiScale", if self.gui_scale == 0 { tr("options.guiScale.auto") } else { self.gui_scale.to_string() }),
            Opt::DebugGuiScale => {
                let v = match self.debug_gui_scale {
                    -1 => tr("options.debugGuiScale.unchanged"),
                    0 => tr("options.guiScale.auto"),
                    n => n.to_string(),
                };
                value("options.guiScale", v)
            }
            Opt::Fullscreen => on("options.fullscreen", self.fullscreen),
            Opt::Gamma => {
                let v = match (self.gamma * 100.0) as i32 {
                    0 => tr("options.gamma.min"),
                    50 => tr("options.gamma.default"),
                    100 => tr("options.gamma.max"),
                    v => v.to_string(),
                };
                value("options.gamma", v)
            }
            Opt::RenderDistance => {
                let name = if self.far_view { "加载距离" } else { "options.renderDistance" };
                value(name, format(&tr("options.chunks"), &[&self.render_distance.to_string()]))
            }
            Opt::FarView => on("远景", self.far_view),
            Opt::LodLevels => {
                let blocks = world::lod::radius(((self.render_distance - 1) * 16) as f32, self.lod_levels);
                value("远景距离",format(&tr("options.chunks"), &[&format!("{:.0}", blocks / 16.0)]))
            }
            Opt::Blur if self.blur == 0 => value("options.accessibility.menu_background_blurriness", tr("options.off")),
            Opt::Blur => value("options.accessibility.menu_background_blurriness", self.blur.to_string()),
            Opt::Clouds => value("options.renderClouds", tr(["options.off", "options.clouds.fast", "options.clouds.fancy"][self.clouds as usize])),
            Opt::CloudRange => value("options.renderCloudsDistance", format(&tr("options.chunks"), &[&self.cloud_range.to_string()])),
            Opt::Volume(i) => percent_off(&format!("soundCategory.{}", SOUND_CATEGORIES[i]), self.volume(i)),
            Opt::SoundDevice => value("options.audioDevice", self.sound_device.clone().unwrap_or_else(|| tr("options.audioDevice.default"))),
            Opt::ShaderPack => value("光影包", self.shader_pack.clone().unwrap_or_else(|| tr("options.off"))),
            Opt::MusicFrequency => {
                let v = ["options.music_frequency.default", "options.music_frequency.frequent", "options.music_frequency.constant"];
                value("options.music_frequency", tr(v[self.music_frequency.min(2) as usize]))
            }
            Opt::ToggleSneak => hold("key.sneak", self.toggle_sneak),
            Opt::ToggleSprint => hold("key.sprint", self.toggle_sprint),
            Opt::ToggleAttack => hold("key.attack", self.toggle_attack),
            Opt::ToggleUse => hold("key.use", self.toggle_use),
            Opt::AutoJump => on("options.autoJump", self.auto_jump),
            Opt::SprintWindow if self.sprint_window == 0 => value("options.sprintWindow", tr("options.off")),
            Opt::SprintWindow => value("options.sprintWindow", self.sprint_window.to_string()),
            Opt::BobView => on("options.viewBobbing", self.bob_view),
            Opt::ShowAutosaveIndicator => on("options.autosaveIndicator", self.show_autosave_indicator),
            Opt::Vignette => on("options.vignette", self.vignette),
            Opt::AttackIndicator => value("options.attackIndicator", tr(["options.off", "options.attack.crosshair", "options.attack.hotbar"][(self.attack_indicator % 3) as usize])),
            Opt::BuiltinShaders => on("内置光影", self.builtin_shaders),
            Opt::FovEffect => percent_off("options.fovEffectScale", self.fov_effect),
            Opt::PanoramaSpeed => percent("options.accessibility.panorama_speed", self.panorama_speed),
            Opt::HideSplash => on("options.hideSplashTexts", self.hide_splash),
            Opt::ModelPart(i) => on(&format!("options.modelPart.{}", MODEL_PARTS[i]), self.model_part(i)),
            Opt::SimulationDistance => value("options.simulationDistance", format(&tr("options.chunks"), &[&self.simulation_distance.to_string()])),
            Opt::SmoothLighting => on("options.ao", self.smooth_lighting),
            Opt::Particles => {
                let v = ["options.particles.all", "options.particles.decreased", "options.particles.minimal"];
                value("options.particles", tr(v[self.particles.min(2) as usize]))
            }
            Opt::MipmapLevels if self.mipmap_levels == 0 => value("options.mipmapLevels", tr("options.off")),
            Opt::MipmapLevels => value("options.mipmapLevels", self.mipmap_levels.to_string()),
            Opt::EntityDistance => percent("options.entityDistanceScaling", self.entity_distance),
            Opt::WeatherRadius => value("options.weatherRadius", format(&tr("options.blocks"), &[&self.weather_radius.to_string()])),
            Opt::MainHand => value("options.mainHand", tr(if self.main_hand == MainHand::Left { "options.mainHand.left" } else { "options.mainHand.right" })),
            Opt::TextBackgroundOpacity => percent("options.accessibility.text_background_opacity", self.text_background),
            Opt::TextBackground => {
                let v = if self.background_for_chat_only { "options.accessibility.text_background.chat" } else { "options.accessibility.text_background.everywhere" };
                value("options.accessibility.text_background", tr(v))
            }
            Opt::ChatOpacity => percent("options.chat.opacity", self.chat_opacity * 0.9 + 0.1),
            Opt::ChatLineSpacing => percent("options.chat.line_spacing", self.chat_line_spacing),
            Opt::NotificationTime => value("options.notifications.display_time", format(&tr("options.multiplier"), &[&format!("{:.1}", self.notification_time)])),
            Opt::ScreenEffect => percent_off("options.screenEffectScale", self.screen_effect),
            Opt::DamageTilt => percent_off("options.damageTiltStrength", self.damage_tilt),
            Opt::HideLightning => on("options.hideLightningFlashes", self.hide_lightning),
        }
    }

    /// 提示框的语言键（或直接的中文）。
    pub fn tooltip(&self, o: Opt) -> Option<&'static str> {
        Some(match o {
            Opt::CursorChanges => "options.allowCursorChanges.tooltip",
            Opt::DebugGuiScale => "options.debugGuiScale.tooltip",
            Opt::InactivityFps if self.inactivity_afk => "options.inactivityFpsLimit.afk.tooltip",
            Opt::InactivityFps => "options.inactivityFpsLimit.minimized.tooltip",
            Opt::FarView => "渲染距离以外也画出低精度的地形，雾跟着放远。原版没有，关掉就是原版的样子。",
            Opt::LodLevels if !self.far_view => "打开「远景」以后才能调。",
            Opt::LodLevels => "渲染距离以外的低精度地形能看到多远。",
            Opt::BuiltinShaders => "游戏自带的光影和体积云。关着就是原版的样子；打开以后用上次调好的那套，进世界按 F7 或点“光影设置”可以调。",
            Opt::ShaderPack => "放在 run/shaderpacks/ 里的 OptiFine、Iris 光影包。在后台编译，编好了才换上，第一次可能要一分多钟。选了以后内置光影面板的参数不起作用。",
            Opt::Blur => "options.accessibility.menu_background_blurriness.tooltip",
            Opt::MusicFrequency => "options.music_frequency.tooltip",
            Opt::SprintWindow => "options.sprintWindow.tooltip",
            Opt::FovEffect => "options.fovEffectScale.tooltip",
            Opt::HideSplash => "options.hideSplashTexts.tooltip",
            Opt::WeatherRadius => "options.weatherRadius.tooltip",
            Opt::NotificationTime => "options.notifications.display_time.tooltip",
            Opt::ScreenEffect => "options.screenEffectScale.tooltip",
            Opt::DamageTilt => "options.damageTiltStrength.tooltip",
            Opt::HideLightning => "options.hideLightningFlashes.tooltip",
            _ => return None,
        })
    }
}

/// 键名（语言键 key.keyboard.* / key.mouse.*）。
pub fn bind_name(b: Bind, tr: Tr) -> String {
    let code = match b {
        Bind::None => return tr("key.keyboard.unknown"),
        Bind::Mouse(0) => return tr("key.mouse.left"),
        Bind::Mouse(1) => return tr("key.mouse.right"),
        Bind::Mouse(2) => return tr("key.mouse.middle"),
        Bind::Mouse(n) => return format(&tr("key.mouse"), &[&(n + 1).to_string()]),
        Bind::Key(c) => c,
    };
    let s = format!("{code:?}");
    if let Some(l) = s.strip_prefix("Key").filter(|l| l.len() == 1) {
        return l.to_string();
    }
    if let Some(d) = s.strip_prefix("Digit") {
        return d.to_string();
    }
    let key = match code {
        KeyCode::Space => "space",
        KeyCode::ShiftLeft => "left.shift",
        KeyCode::ShiftRight => "right.shift",
        KeyCode::ControlLeft => "left.control",
        KeyCode::ControlRight => "right.control",
        KeyCode::AltLeft => "left.alt",
        KeyCode::AltRight => "right.alt",
        KeyCode::SuperLeft => "left.win",
        KeyCode::SuperRight => "right.win",
        KeyCode::ArrowUp => "up",
        KeyCode::ArrowDown => "down",
        KeyCode::ArrowLeft => "left",
        KeyCode::ArrowRight => "right",
        KeyCode::PageUp => "page.up",
        KeyCode::PageDown => "page.down",
        KeyCode::CapsLock => "caps.lock",
        KeyCode::NumLock => "num.lock",
        KeyCode::ScrollLock => "scroll.lock",
        KeyCode::PrintScreen => "print.screen",
        KeyCode::ContextMenu => "menu",
        KeyCode::Backquote => "grave.accent",
        KeyCode::BracketLeft => "left.bracket",
        KeyCode::BracketRight => "right.bracket",
        KeyCode::Quote => "apostrophe",
        KeyCode::NumpadAdd => "keypad.add",
        KeyCode::NumpadSubtract => "keypad.subtract",
        KeyCode::NumpadMultiply => "keypad.multiply",
        KeyCode::NumpadDivide => "keypad.divide",
        KeyCode::NumpadDecimal => "keypad.decimal",
        KeyCode::NumpadEnter => "keypad.enter",
        KeyCode::NumpadEqual => "keypad.equal",
        _ => {
            let k = match s.strip_prefix("Numpad") {
                Some(n) => format!("key.keyboard.keypad.{n}"),
                None => format!("key.keyboard.{}", s.to_lowercase()),
            };
            let t = tr(&k);
            return if t == k { s } else { t };
        }
    };
    tr(&format!("key.keyboard.{key}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_round_trip() {
        let mut o = Options::default();
        for v in 30..=110 {
            o.fov = v;
            let s = o.slider(Opt::Fov).unwrap();
            o.set_slider(Opt::Fov, s);
            assert_eq!(o.fov, v);
        }
        for v in 2..=32 {
            o.render_distance = v;
            let s = o.slider(Opt::RenderDistance).unwrap();
            o.set_slider(Opt::RenderDistance, s);
            assert_eq!(o.render_distance, v);
        }
    }

    /// 新的游戏目录开在窗口里（`Options.fullscreen` 默认 false）；写过的照旧。
    #[test]
    fn starts_in_a_window() {
        assert!(!Options::parse("{}").unwrap().fullscreen);
        assert!(Options::parse(r#"{"fullscreen": true}"#).unwrap().fullscreen);
    }

    /// vanilla-clouds / 云的设置 / 默认值，和「存下来读回来」
    #[test]
    fn cloud_options_default_and_round_trip() {
        let mut o = Options::parse("{}").unwrap();
        assert_eq!((o.clouds, o.cloud_range), (CloudStatus::Fancy, 128));
        for v in 2..=128 {
            o.cloud_range = v;
            let s = o.slider(Opt::CloudRange).unwrap();
            o.set_slider(Opt::CloudRange, s);
            assert_eq!(o.cloud_range, v);
        }
        (o.clouds, o.cloud_range) = (CloudStatus::Fast, 32);
        let s = serde_json::to_string(&o).unwrap();
        assert!(s.contains(r#""clouds":"fast""#), "{s}");
        let o = Options::parse(&s).unwrap();
        assert_eq!((o.clouds, o.cloud_range), (CloudStatus::Fast, 32));
        assert_eq!(Options::parse(r#"{"cloud_range": 1}"#).unwrap().cloud_range, 2);
        assert_eq!(Options::parse(r#"{"cloud_range": 500}"#).unwrap().cloud_range, 128);
    }

    /// 照原版补的 15 项：键名、默认值照 `Options.java`。
    const VANILLA: &str = r#"{"simulationDistance":12,"ao":true,"particles":0,"mipmapLevels":4,"entityDistanceScaling":1.0,"weatherRadius":10,"mainHand":"right","textBackgroundOpacity":0.5,"backgroundForChatOnly":true,"chatOpacity":1.0,"chatLineSpacing":0.0,"notificationDisplayTime":1.0,"screenEffectScale":1.0,"damageTiltStrength":1.0,"hideLightningFlashes":false}"#;

    #[test]
    fn vanilla_options_keep_vanilla_names_and_defaults() {
        let want: serde_json::Map<String, serde_json::Value> = serde_json::from_str(VANILLA).unwrap();
        assert_eq!(want.len(), 15);
        let saved = serde_json::to_value(Options::parse("{}").unwrap()).unwrap();
        for (k, v) in &want {
            assert_eq!(saved.get(k), Some(v), "{k}");
        }
    }

    #[test]
    fn vanilla_options_survive_saving_and_are_clamped() {
        let changed = r#"{"simulationDistance":7,"ao":false,"particles":1,"mipmapLevels":2,"entityDistanceScaling":2.5,"weatherRadius":4,"mainHand":"left","textBackgroundOpacity":0.25,"backgroundForChatOnly":false,"chatOpacity":0.75,"chatLineSpacing":0.5,"notificationDisplayTime":3.0,"screenEffectScale":0.25,"damageTiltStrength":0.5,"hideLightningFlashes":true}"#;
        let want: serde_json::Map<String, serde_json::Value> = serde_json::from_str(changed).unwrap();
        let o = Options::parse(changed).unwrap();
        let saved = serde_json::to_value(&o).unwrap();
        for (k, v) in &want {
            assert_eq!(saved.get(k), Some(v), "{k}");
        }
        assert_eq!((o.simulation_distance, o.main_hand, o.told()), (7, MainHand::Left, (0, 1)));
        for (big, sim, mip, far, rain, time, k) in [(true, 32, 4, 5.0, 10, 10.0, 1.0), (false, 5, 0, 0.5, 3, 0.5, 0.0)] {
            let v = if big { 99 } else { -9 };
            let o = Options::parse(&format!(
                r#"{{"simulationDistance":{v},"mipmapLevels":{v},"entityDistanceScaling":{v},"weatherRadius":{v},"notificationDisplayTime":{v},"chatOpacity":{v},"textBackgroundOpacity":{v},"chatLineSpacing":{v},"screenEffectScale":{v},"damageTiltStrength":{v}}}"#
            ))
            .unwrap();
            assert_eq!((o.simulation_distance, o.mipmap_levels, o.entity_distance, o.weather_radius, o.notification_time), (sim, mip, far, rain, time));
            assert_eq!([o.chat_opacity, o.text_background, o.chat_line_spacing, o.screen_effect, o.damage_tilt], [k; 5]);
        }
    }

    /// 拖到两头、拖到每一档都停得住；写出来的字照原版。
    #[test]
    fn vanilla_sliders_and_labels() {
        use Opt::*;
        let tr = |k: &str| match k {
            "options.generic_value" => "%s: %s",
            "options.percent_value" => "%s: %s%%",
            "options.chunks" => "%s 个区块",
            "options.blocks" => "%s 格",
            "options.multiplier" => "%sx",
            k => k,
        }
        .to_string();
        let mut o = Options::default();
        for (opt, low, high) in [
            (SimulationDistance, "options.simulationDistance: 5 个区块", "options.simulationDistance: 32 个区块"),
            (MipmapLevels, "options.mipmapLevels: options.off", "options.mipmapLevels: 4"),
            (EntityDistance, "options.entityDistanceScaling: 50%", "options.entityDistanceScaling: 500%"),
            (WeatherRadius, "options.weatherRadius: 3 格", "options.weatherRadius: 10 格"),
            (TextBackgroundOpacity, "options.accessibility.text_background_opacity: 0%", "options.accessibility.text_background_opacity: 100%"),
            (ChatOpacity, "options.chat.opacity: 10%", "options.chat.opacity: 100%"),
            (ChatLineSpacing, "options.chat.line_spacing: 0%", "options.chat.line_spacing: 100%"),
            (NotificationTime, "options.notifications.display_time: 0.5x", "options.notifications.display_time: 10.0x"),
            (ScreenEffect, "options.screenEffectScale: options.off", "options.screenEffectScale: 100%"),
            (DamageTilt, "options.damageTiltStrength: options.off", "options.damageTiltStrength: 100%"),
        ] {
            for (at, want) in [(0.0, low), (1.0, high)] {
                o.set_slider(opt, at);
                assert_eq!(o.slider(opt), Some(at), "{opt:?}");
                assert_eq!(o.label(opt, &tr), want);
            }
        }
        for v in 5..=32 {
            o.simulation_distance = v;
            let s = o.slider(SimulationDistance).unwrap();
            o.set_slider(SimulationDistance, s);
            assert_eq!(o.simulation_distance, v);
        }
        for v in 2..=20 {
            o.entity_distance = v as f32 / 4.0;
            let s = o.slider(EntityDistance).unwrap();
            o.set_slider(EntityDistance, s);
            assert_eq!(o.entity_distance, v as f32 / 4.0);
        }
        let mut seen = [0; 3].map(|_| {
            o.cycle(Particles, 1, 4, &[]);
            o.particles
        });
        assert_eq!(seen, [1, 2, 0]);
        seen.sort();
        o.cycle(MainHand, 1, 4, &[]);
        assert_eq!((o.main_hand, o.label(MainHand, &tr).as_str()), (super::MainHand::Left, "options.mainHand: options.mainHand.left"));
        o.cycle(MainHand, 1, 4, &[]);
        assert_eq!(o.main_hand, super::MainHand::Right);
    }

    /// vanilla-clouds / 云的设置 / 点一下换一档
    #[test]
    fn cloud_button_cycles_like_vanilla() {
        let mut o = Options { clouds: CloudStatus::Off, ..Default::default() };
        let seen = [0; 3].map(|_| {
            o.cycle(Opt::Clouds, 1, 4, &[]);
            o.clouds
        });
        assert_eq!(seen, [CloudStatus::Fast, CloudStatus::Fancy, CloudStatus::Off]);
        assert_eq!(o.label(Opt::Clouds, &|k| k.into()), "options.generic_value");
    }

    /// 规格 far-view「远景默认关」：默认设置、旧设置。
    #[test]
    fn far_view_is_off_until_asked() {
        let o = Options::default();
        assert_eq!((o.levels(), o.render_distance), (0, 12));
        // 旧设置里没有开关那一项
        let mut o = Options::parse(r#"{"far_levels": 5, "load_distance": 16}"#).unwrap();
        assert_eq!((o.levels(), o.render_distance), (0, 16));
        o.far_view = true;
        assert_eq!(o.levels(), 5);
        let o = Options::parse(&serde_json::to_string(&o).unwrap()).unwrap();
        assert_eq!(o.levels(), 5, "存下来的开关读回来不一样");
        // 以前把远景拖到 0 的，打开以后要看得见
        assert_eq!(Options::parse(r#"{"far_levels": 0, "far_view": true}"#).unwrap().levels(), 7);
    }

    #[test]
    fn binds_survive_json() {
        let mut o = Options::default();
        o.set_bind(Act::Forward, Bind::Mouse(4));
        o.set_bind(Act::Jump, Bind::None);
        o.set_bind(Act::Left, Bind::Key(KeyCode::ArrowLeft));
        let p: Options = serde_json::from_str(&serde_json::to_string(&o).unwrap()).unwrap();
        assert_eq!(p.keys, o.keys);
        assert_eq!(p.bind(Act::Right), Bind::Key(KeyCode::KeyD));
        assert_eq!(p.acts(Bind::Mouse(4)), [Act::Forward]);
    }

    /// mod-loading / 还写在引擎里的老模组默认不装 / 按键不响应
    #[test]
    fn keys_of_missing_mods_do_nothing() {
        let o = Options::default();
        let m = Bind::Key(KeyCode::KeyM);
        assert_eq!(o.acts(m), [Act::ProjectorFlip], "对照：都装着时 M 是镜像投影");
        crate::testkit::in_child(concat!(module_path!(), "::keys_of_missing_mods_do_nothing"), || {
            world::old::choose(&[]).unwrap();
            assert_eq!(o.acts(m), []);
            assert_eq!(o.acts(Bind::Key(KeyCode::KeyE)), [Act::Inventory], "原版的照旧");
            assert!(keys().all(|k| k.act != Act::ProjectorFlip), "设置里也不列");
        });
    }

    /// 去掉了的操作（J 自动跳跃、P 停时间）留在旧设置里：只跳过它们，别的设置照读。
    #[test]
    fn removed_acts_are_skipped() {
        let o = Options::parse(r#"{"fov": 90, "keys": {"AutoJump": {"Key": "KeyK"}, "PauseTime": "None", "Jump": {"Mouse": 4}}}"#).unwrap();
        assert_eq!(o.fov, 90);
        assert_eq!(o.keys, BTreeMap::from([(Act::Jump, Bind::Mouse(4))]));
        for c in [KeyCode::KeyJ, KeyCode::KeyP] {
            assert_eq!(o.acts(Bind::Key(c)), [], "{c:?} 原版没有绑东西");
        }
    }

    #[test]
    fn format_like_vanilla() {
        assert_eq!(format("%s：%s%%", &["a", "5"]), "a：5%");
        assert_eq!(format("鼠标按键%1$s", &["4"]), "鼠标按键4");
        assert_eq!(Act::Hotbar9.hotbar(), Some(8));
        assert_eq!(Act::Drop.hotbar(), None);
    }
}
