//! 设置和按键绑定（默认值、范围、标签照原版 Options.java），存在 options.json。
//! 只列真的会起作用的选项；原版里还没有对应功能的不放。

use serde::{Deserialize, Serialize};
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
    Crawl,
    Perspective,
    Screenshot,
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
    Curios,
    DrawBack,
    DrawBelt,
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
    Occlusion,
    FreezeCull,
    Map,
    NewPoint,
    PointList,
    MinimapIn,
    MinimapOut,
    Reload,
    FireMode,
    Inspect,
    Attachments,
    ScopeSwitch,
    Interact,
    RealCamera,
    RealMode,
    RealAdjust,
    RealUp,
    RealDown,
    RealLeft,
    RealRight,
    RealFront,
    RealBack,
    RealNext,
    RealPrev,
    RealReset,
    FastRun,
    Dodge,
    Breakfall,
    HWallRun,
    Cling,
    Vault,
    HangDown,
    WallSlide,
    WallJump,
    HideInBlock,
    QuickTurn,
    Flipping,
    EffRadial,
    EffSettings,
    EffPassive,
    EffUndo,
    EffRedo,
    EffToggleClip,
    EffTogglePattern,
    EffToggleReplace,
    EffEditClip,
    EffEditPattern,
    EffMoveLeft,
    EffMoveRight,
    EffMoveForward,
    EffMoveBackward,
    EffMoveUp,
    EffMoveDown,
    EffRotateX,
    EffRotateY,
    EffRotateZ,
    EffMirrorX,
    EffMirrorY,
    EffMirrorZ,
    // 精妙背包
    PackOpen,
    PackInteract,
    PackToolSwap,
    PackToggle1,
    PackToggle2,
    PackToggle3,
    PackToggle4,
    PackToggle5,
    // WarBorn
    NvgToggle,
    RebToggle,
    // 森罗烧烤
    KgRack,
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
const REAL: &str = "Real Camera";
const GUNS: &str = "枪械";
const TALK: &str = "key.category.minecraft.multiplayer";
const PK: &str = "跑酷（ParCool）";
const EFF: &str = "key.effortless.category.default";
const CLIP: &str = "key.effortless.category.clipboard";
const SBP: &str = "key.category.sophisticatedbackpacks.main";
const WB: &str = "key.categories.warborn";

const fn eff(act: Act, name: &'static str, category: &'static str, default: Bind) -> KeyDef {
    KeyDef { act, name, category, default }
}

const fn pk(act: Act, name: &'static str, default: Bind) -> KeyDef {
    KeyDef { act, name, category: PK, default }
}

const fn k(act: Act, name: &'static str, category: &'static str, key: KeyCode) -> KeyDef {
    KeyDef { act, name, category, default: Bind::Key(key) }
}

const fn free(act: Act, name: &'static str) -> KeyDef {
    KeyDef { act, name, category: REAL, default: Bind::None }
}

/// 默认键位。和原版不同的地方是用户定的：Ctrl = 趴下，疾跑靠双击前进（疾跑键默认不绑）。
pub static KEYS: &[KeyDef] = &[
    k(Act::Forward, "key.forward", MOVE, KeyCode::KeyW),
    k(Act::Left, "key.left", MOVE, KeyCode::KeyA),
    k(Act::Back, "key.back", MOVE, KeyCode::KeyS),
    k(Act::Right, "key.right", MOVE, KeyCode::KeyD),
    k(Act::Jump, "key.jump", MOVE, KeyCode::Space),
    k(Act::Sneak, "key.sneak", MOVE, KeyCode::ShiftLeft),
    KeyDef { act: Act::Sprint, name: "key.sprint", category: MOVE, default: Bind::None },
    k(Act::Crawl, "趴下", MOVE, KeyCode::ControlLeft),
    k(Act::Screenshot, "key.screenshot", MISC, KeyCode::F2),
    k(Act::Perspective, "key.togglePerspective", MISC, KeyCode::F5),
    k(Act::Fullscreen, "key.fullscreen", MISC, KeyCode::F11),
    k(Act::ToggleGui, "key.toggleGui", MISC, KeyCode::F1),
    k(Act::ShaderPanel, "光影面板", MISC, KeyCode::F7),
    k(Act::Map, "世界地图", MISC, KeyCode::KeyM),
    k(Act::NewPoint, "新建路标", MISC, KeyCode::KeyB),
    k(Act::PointList, "路标列表", MISC, KeyCode::KeyU),
    k(Act::MinimapIn, "小地图放大", MISC, KeyCode::Equal),
    k(Act::MinimapOut, "小地图缩小", MISC, KeyCode::Minus),
    KeyDef { act: Act::Use, name: "key.use", category: PLAY, default: Bind::Mouse(1) },
    KeyDef { act: Act::Attack, name: "key.attack", category: PLAY, default: Bind::Mouse(0) },
    KeyDef { act: Act::Pick, name: "key.pickItem", category: PLAY, default: Bind::Mouse(2) },
    k(Act::Inventory, "key.inventory", INV, KeyCode::KeyE),
    k(Act::Chat, "key.chat", TALK, KeyCode::KeyT),
    k(Act::Command, "key.command", TALK, KeyCode::Slash),
    k(Act::SwapHands, "key.swapOffhand", INV, KeyCode::KeyF),
    k(Act::Drop, "key.drop", INV, KeyCode::KeyQ),
    k(Act::Curios, "打开/关闭饰品栏", INV, KeyCode::KeyG),
    k(Act::DrawBack, "拔出/收起背上的枪", INV, KeyCode::KeyH),
    k(Act::DrawBelt, "拔出/收起腰上的枪", INV, KeyCode::KeyN),
    k(Act::Hotbar1, "key.hotbar.1", INV, KeyCode::Digit1),
    k(Act::Hotbar2, "key.hotbar.2", INV, KeyCode::Digit2),
    k(Act::Hotbar3, "key.hotbar.3", INV, KeyCode::Digit3),
    k(Act::Hotbar4, "key.hotbar.4", INV, KeyCode::Digit4),
    k(Act::Hotbar5, "key.hotbar.5", INV, KeyCode::Digit5),
    k(Act::Hotbar6, "key.hotbar.6", INV, KeyCode::Digit6),
    k(Act::Hotbar7, "key.hotbar.7", INV, KeyCode::Digit7),
    k(Act::Hotbar8, "key.hotbar.8", INV, KeyCode::Digit8),
    k(Act::Hotbar9, "key.hotbar.9", INV, KeyCode::Digit9),
    k(Act::Stats, "显示帧率", DEBUG, KeyCode::F3),
    // 按着 F3 才算（原版 keyDebugSwitchGameMode）
    k(Act::GameMode, "key.debug.switchGameMode", DEBUG, KeyCode::F4),
    k(Act::Occlusion, "开关遮挡剔除", DEBUG, KeyCode::F8),
    k(Act::FreezeCull, "冻结剔除相机", DEBUG, KeyCode::F9),
    k(Act::Reload, "换弹", GUNS, KeyCode::KeyR),
    k(Act::FireMode, "切换射击模式", GUNS, KeyCode::KeyB),
    k(Act::Inspect, "检视", GUNS, KeyCode::KeyI),
    k(Act::Attachments, "装配件", GUNS, KeyCode::KeyY),
    k(Act::ScopeSwitch, "切换瞄具（瞄准时）", GUNS, KeyCode::KeyV),
    k(Act::Interact, "拿着枪时对方块用东西", GUNS, KeyCode::KeyG),
    k(Act::RealCamera, "开启/关闭", REAL, KeyCode::F6),
    free(Act::RealMode, "切换摄像头模式"),
    free(Act::RealAdjust, "切换调整模式"),
    free(Act::RealUp, "向上调整"),
    free(Act::RealDown, "向下调整"),
    free(Act::RealLeft, "向左调整"),
    free(Act::RealRight, "向右调整"),
    free(Act::RealFront, "向前调整"),
    free(Act::RealBack, "向后调整"),
    free(Act::RealNext, "切换到下一个配置"),
    free(Act::RealPrev, "切换到上一个配置"),
    free(Act::RealReset, "重置配置索引"),
    pk(Act::Breakfall, "受身（落地缓冲）", Bind::Key(KeyCode::KeyR)),
    pk(Act::Cling, "猫挂（边缘悬挂）", Bind::Mouse(1)),
    pk(Act::Dodge, "躲闪", Bind::Key(KeyCode::KeyR)),
    pk(Act::FastRun, "疾跑", Bind::Key(KeyCode::KeyZ)),
    pk(Act::Flipping, "空翻", Bind::None),
    pk(Act::HWallRun, "横向跑墙", Bind::Key(KeyCode::KeyR)),
    pk(Act::QuickTurn, "快速转向", Bind::None),
    pk(Act::HangDown, "挂杠（吊挂）", Bind::Mouse(1)),
    pk(Act::HideInBlock, "方块藏匿（干草或树叶块）", Bind::Key(KeyCode::KeyC)),
    pk(Act::Vault, "撑越（撑手跳）", Bind::Mouse(1)),
    pk(Act::WallJump, "蹬墙跳", Bind::Key(KeyCode::Space)),
    pk(Act::WallSlide, "滑墙（贴墙滑降）", Bind::Mouse(1)),
    // 轻松建造（EffortlessKeys）
    eff(Act::EffSettings, "key.effortless.settings.desc", EFF, Bind::None),
    eff(Act::EffRadial, "key.effortless.build_mode_radial.desc", EFF, Bind::Key(KeyCode::AltLeft)),
    eff(Act::EffPassive, "key.effortless.passive_build_modifier.desc", EFF, Bind::None),
    eff(Act::EffUndo, "key.effortless.undo.desc", EFF, Bind::Key(KeyCode::BracketLeft)),
    eff(Act::EffRedo, "key.effortless.redo.desc", EFF, Bind::Key(KeyCode::BracketRight)),
    eff(Act::EffToggleClip, "key.effortless.toggle_clipboard.desc", EFF, Bind::None),
    eff(Act::EffTogglePattern, "key.effortless.toggle_pattern.desc", EFF, Bind::None),
    eff(Act::EffToggleReplace, "key.effortless.toggle_replace.desc", EFF, Bind::None),
    eff(Act::EffEditClip, "key.effortless.edit_clipboard.desc", EFF, Bind::None),
    eff(Act::EffEditPattern, "key.effortless.edit_pattern.desc", EFF, Bind::None),
    eff(Act::EffMoveLeft, "key.effortless.move_left.desc", CLIP, Bind::Key(KeyCode::ArrowLeft)),
    eff(Act::EffMoveRight, "key.effortless.move_right.desc", CLIP, Bind::Key(KeyCode::ArrowRight)),
    eff(Act::EffMoveForward, "key.effortless.move_forward.desc", CLIP, Bind::Key(KeyCode::ArrowUp)),
    eff(Act::EffMoveBackward, "key.effortless.move_backward.desc", CLIP, Bind::Key(KeyCode::ArrowDown)),
    eff(Act::EffMoveUp, "key.effortless.move_up.desc", CLIP, Bind::Key(KeyCode::PageUp)),
    eff(Act::EffMoveDown, "key.effortless.move_down.desc", CLIP, Bind::Key(KeyCode::PageDown)),
    eff(Act::EffRotateX, "key.effortless.rotate_x.desc", CLIP, Bind::None),
    eff(Act::EffRotateY, "key.effortless.rotate_y.desc", CLIP, Bind::None),
    eff(Act::EffRotateZ, "key.effortless.rotate_z.desc", CLIP, Bind::None),
    eff(Act::EffMirrorX, "key.effortless.mirror_x.desc", CLIP, Bind::None),
    eff(Act::EffMirrorY, "key.effortless.mirror_y.desc", CLIP, Bind::None),
    eff(Act::EffMirrorZ, "key.effortless.mirror_z.desc", CLIP, Bind::None),
    // 精妙背包（SBPKeybinds）：开关升级要同时按着 Alt
    eff(Act::PackOpen, "key.sophisticatedbackpacks.open_backpack", SBP, Bind::Key(KeyCode::KeyK)),
    eff(Act::PackInteract, "key.sophisticatedbackpacks.inventory_interaction", SBP, Bind::Key(KeyCode::KeyC)),
    eff(Act::PackToolSwap, "key.sophisticatedbackpacks.tool_swap", SBP, Bind::None),
    eff(Act::PackToggle1, "key.sophisticatedbackpacks.toggle_upgrade_1", SBP, Bind::Key(KeyCode::KeyZ)),
    eff(Act::PackToggle2, "key.sophisticatedbackpacks.toggle_upgrade_2", SBP, Bind::Key(KeyCode::KeyX)),
    eff(Act::PackToggle3, "key.sophisticatedbackpacks.toggle_upgrade_3", SBP, Bind::None),
    eff(Act::PackToggle4, "key.sophisticatedbackpacks.toggle_upgrade_4", SBP, Bind::None),
    eff(Act::PackToggle5, "key.sophisticatedbackpacks.toggle_upgrade_5", SBP, Bind::None),
    // 原版是 N / B，这里 N、B 都占了
    eff(Act::NvgToggle, "key.warborn.nvg_toggle", WB, Bind::Key(KeyCode::KeyO)),
    eff(Act::RebToggle, "key.warborn.reb_backpack_toggle", WB, Bind::Key(KeyCode::KeyL)),
    // RackKeyHandler.KEY：GLFW 280 = Caps Lock
    eff(Act::KgRack, "key.kaleidoscope_grilling.rack_swap", "key.categories.kaleidoscope_grilling", Bind::Key(KeyCode::CapsLock)),
];

impl Act {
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
    Fullscreen,
    Gamma,
    RenderDistance,
    FarView,
    LodLevels,
    Blur,
    Volume(usize),
    SoundDevice,
    ShaderPack,
    MusicFrequency,
    ToggleSneak,
    ToggleSprint,
    ToggleCrawl,
    ToggleAttack,
    ToggleUse,
    AutoJump,
    SprintWindow,
    BobView,
    FovEffect,
    PanoramaSpeed,
    HideSplash,
    ModelPart(usize),
    /// 白天、晚上过得多快。
    DaySpeed(usize),
    Real(crate::realcam::Item),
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
    pub jei: crate::gui::jei::Config,
    pub map: crate::map::Config,
    pub real_camera: crate::realcam::Config,
    /// 轻松建造的设置（各模式的选项、被动模式、预览、图案预设、剪贴板收藏）。
    pub effortless: crate::effortless::Config,
    /// 10–260，260 = 不限。
    pub framerate_limit: u32,
    pub vsync: bool,
    /// 无操作时也降帧（否则只在最小化时）。
    pub inactivity_afk: bool,
    /// 0 = 自动。
    pub gui_scale: u32,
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
    pub volumes: BTreeMap<String, f32>,
    pub sound_device: Option<String>,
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
    pub toggle_crawl: bool,
    pub toggle_attack: bool,
    pub toggle_use: bool,
    pub auto_jump: bool,
    pub sprint_window: i32,
    pub bob_view: bool,
    pub fov_effect: f32,
    pub panorama_speed: f32,
    pub hide_splash: bool,
    /// 白天、晚上的时间快慢，百分比（100 = 原版）。
    pub day_speed: [i32; 2],
    pub model_parts: BTreeMap<String, bool>,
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
            jei: Default::default(),
            map: Default::default(),
            real_camera: Default::default(),
            effortless: Default::default(),
            framerate_limit: UNLIMITED,
            vsync: false,
            inactivity_afk: true,
            gui_scale: 0,
            fullscreen: true,
            gamma: 0.5,
            render_distance: 12,
            far_view: false,
            lod_levels: 7,
            blur: 5,
            volumes: BTreeMap::new(),
            sound_device: None,
            shader_pack: None,
            resource_packs: Vec::new(),
            incompatible_resource_packs: Vec::new(),
            music_frequency: 0,
            toggle_sneak: false,
            toggle_sprint: false,
            toggle_crawl: false,
            toggle_attack: false,
            toggle_use: false,
            auto_jump: false,
            sprint_window: 7,
            bob_view: true,
            fov_effect: 1.0,
            panorama_speed: 1.0,
            hide_splash: false,
            day_speed: [100; 2],
            model_parts: BTreeMap::new(),
            language: "zh_cn".into(),
            keys: BTreeMap::new(),
            mod_keys: BTreeMap::new(),
            mod_key_modifiers: BTreeMap::new(),
            game_title: "Minecraft".into(),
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
        o.map.size = o.map.size.clamp(40, 300);
        o.map.zoom_by(0);
        o.real_camera.clamp();
        o.blur = o.blur.clamp(0, 10);
        o.sprint_window = o.sprint_window.clamp(0, 10);
        // JEI 书签里的物品写完整 id：旧设置里的旧名字按别名找到（design.md D5），下次写出时就是全名；
        // "页/配方"形式的是配方书签，不动；认不得的原样留着（读书签时跳过）。
        for n in o.jei.list.iter_mut().filter(|n| !n.contains('/')) {
            if let Some(id) = world::blocks::reg().item(n) {
                *n = crate::save::item_name(id);
            }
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
        KEYS.iter().map(|k| k.act).filter(|&a| b != Bind::None && self.bind(a) == b).collect()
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
            Opt::ToggleCrawl => &mut self.toggle_crawl,
            Opt::ToggleAttack => &mut self.toggle_attack,
            Opt::ToggleUse => &mut self.toggle_use,
            Opt::AutoJump => &mut self.auto_jump,
            Opt::BobView => &mut self.bob_view,
            Opt::HideSplash => &mut self.hide_splash,
            Opt::ModelPart(i) => self.model_parts.entry(MODEL_PARTS[i].into()).or_insert(true),
            Opt::Real(i) => return self.real_camera.toggle(i),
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
            Opt::Volume(i) => self.volume(i),
            Opt::SprintWindow => int_to_slider(self.sprint_window, 0, 10),
            Opt::FovEffect => self.fov_effect.max(0.0).sqrt(),
            Opt::PanoramaSpeed => self.panorama_speed,
            Opt::DaySpeed(i) => int_to_slider(self.day_speed[i] / 5, 1, 80),
            Opt::Real(i) => return self.real_camera.slider(i),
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
            Opt::Volume(i) => {
                self.volumes.insert(SOUND_CATEGORIES[i].into(), s);
            }
            Opt::SprintWindow => self.sprint_window = slider_to_int(s, 0, 10),
            Opt::FovEffect => self.fov_effect = s * s,
            Opt::PanoramaSpeed => self.panorama_speed = s,
            Opt::DaySpeed(i) => self.day_speed[i] = slider_to_int(s, 1, 80) * 5,
            Opt::Real(i) => self.real_camera.set_slider(i, s),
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
            Opt::DaySpeed(_) => 1.0 / 80.0,
            Opt::LodLevels => 1.0 / 7.0,
            Opt::Blur | Opt::SprintWindow => 1.0 / 11.0,
            Opt::Real(i) => self.real_camera.notch(i),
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
            Opt::Real(i) => self.real_camera.cycle(i, dir),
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
            Opt::Volume(i) => percent_off(&format!("soundCategory.{}", SOUND_CATEGORIES[i]), self.volume(i)),
            Opt::SoundDevice => value("options.audioDevice", self.sound_device.clone().unwrap_or_else(|| tr("options.audioDevice.default"))),
            Opt::ShaderPack => value("光影包", self.shader_pack.clone().unwrap_or_else(|| tr("options.off"))),
            Opt::MusicFrequency => {
                let v = ["options.music_frequency.default", "options.music_frequency.frequent", "options.music_frequency.constant"];
                value("options.music_frequency", tr(v[self.music_frequency.min(2) as usize]))
            }
            Opt::ToggleSneak => hold("key.sneak", self.toggle_sneak),
            Opt::ToggleSprint => hold("key.sprint", self.toggle_sprint),
            Opt::ToggleCrawl => hold("趴下", self.toggle_crawl),
            Opt::ToggleAttack => hold("key.attack", self.toggle_attack),
            Opt::ToggleUse => hold("key.use", self.toggle_use),
            Opt::AutoJump => on("options.autoJump", self.auto_jump),
            Opt::SprintWindow if self.sprint_window == 0 => value("options.sprintWindow", tr("options.off")),
            Opt::SprintWindow => value("options.sprintWindow", self.sprint_window.to_string()),
            Opt::BobView => on("options.viewBobbing", self.bob_view),
            Opt::FovEffect => percent_off("options.fovEffectScale", self.fov_effect),
            Opt::PanoramaSpeed => percent("options.accessibility.panorama_speed", self.panorama_speed),
            Opt::DaySpeed(i) => {
                let m = [13000.0, 11000.0][i] / 1200.0 * 100.0 / self.day_speed[i] as f32;
                value(["白天速度", "夜晚速度"][i], format!("{}%（{m:.1} 分钟）", self.day_speed[i]))
            }
            Opt::HideSplash => on("options.hideSplashTexts", self.hide_splash),
            Opt::ModelPart(i) => on(&format!("options.modelPart.{}", MODEL_PARTS[i]), self.model_part(i)),
            Opt::Real(i) => {
                let (name, v) = self.real_camera.label(i);
                match self.real_camera.clone().toggle(i) {
                    Some(b) => on(&name, *b),
                    None => value(&name, v),
                }
            }
        }
    }

    /// 提示框的语言键（或直接的中文）。
    pub fn tooltip(&self, o: Opt) -> Option<&'static str> {
        Some(match o {
            Opt::CursorChanges => "options.allowCursorChanges.tooltip",
            Opt::InactivityFps if self.inactivity_afk => "options.inactivityFpsLimit.afk.tooltip",
            Opt::InactivityFps => "options.inactivityFpsLimit.minimized.tooltip",
            Opt::FarView => "渲染距离以外也画出低精度的地形，雾跟着放远。原版没有，关掉就是原版的样子。",
            Opt::LodLevels if !self.far_view => "打开「远景」以后才能调。",
            Opt::LodLevels => "渲染距离以外的低精度地形能看到多远。",
            Opt::ShaderPack => "放在 run/shaderpacks/ 里的 OptiFine、Iris 光影包。在后台编译，编好了才换上，第一次可能要一分多钟。选了以后内置光影面板的参数不起作用。",
            Opt::Blur => "options.accessibility.menu_background_blurriness.tooltip",
            Opt::MusicFrequency => "options.music_frequency.tooltip",
            Opt::SprintWindow => "options.sprintWindow.tooltip",
            Opt::FovEffect => "options.fovEffectScale.tooltip",
            Opt::HideSplash => "options.hideSplashTexts.tooltip",
            Opt::DaySpeed(_) => "100% 是原版的快慢。越小，这一段时间过得越慢。只影响日升日落，不影响作物和机器。",
            Opt::Real(i) => return crate::realcam::Config::tooltip(i),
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
