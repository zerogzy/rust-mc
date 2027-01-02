//! 枪、配件、弹药的数据（mods\pointblank\tools 生成的 guns.json）和条件判断。

use glam::Vec3;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, OnceLock};
use modapi::{BlockId, reg};

use super::stack::Build;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fire {
    Single,
    Auto,
    Burst,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Preparing,
    Reloading,
    Completing,
}

/// 条件（Conditions.java）。
#[derive(Clone, Debug)]
pub enum Cond {
    Always,
    All(Vec<Cond>),
    Any(Vec<Cond>),
    Not(Box<Cond>),
    /// 直接装在身上的配件。
    Has(String),
    /// 这条路径开头的配件（能往下找）。
    Under(String),
    Group(String),
    Category(String),
    Mode(String),
    InHands(bool),
    DefaultMuzzle(bool),
    /// 换弹进行到第几轮：(是不是“大于”, 数)。
    Round(bool, i32),
    Ammo(bool, i32),
}

/// 判断条件时要看的东西。
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub root: &'a Build,
    /// 正在看的那一件（枪自己或某个配件）。
    pub item: &'a Build,
    pub ammo: i32,
    pub round: i32,
    pub hands: bool,
}

impl<'a> Ctx<'a> {
    pub fn of(root: &'a Build) -> Self {
        Self { root, item: root, ammo: root.loaded() as i32, round: 0, hands: true }
    }
}

impl Cond {
    pub fn test(&self, c: &Ctx) -> bool {
        let over = |gt: bool, n: i32, v: i32| if gt { v > n } else { v == n };
        match self {
            Cond::Always => true,
            Cond::All(v) => v.iter().all(|x| x.test(c)),
            Cond::Any(v) => v.iter().any(|x| x.test(c)),
            Cond::Not(x) => !x.test(c),
            Cond::Has(n) => c.item.parts.iter().any(|p| p.name() == n),
            Cond::Under(p) => c.item.walk().iter().any(|(k, _)| k.starts_with(p.as_str())),
            Cond::Group(g) => c.item.parts.iter().any(|p| p.part().is_some_and(|p| p.groups.iter().any(|x| x == g))),
            Cond::Category(g) => c.item.walk().iter().any(|(_, b)| b.part().is_some_and(|p| p.category.eq_ignore_ascii_case(g))),
            Cond::Mode(m) => c.root.mode().is_some_and(|x| x.name.eq_ignore_ascii_case(m)),
            Cond::InHands(b) => c.hands == *b,
            Cond::DefaultMuzzle(b) => c.root.mode().is_none_or(|m| m.default_muzzle) == *b,
            Cond::Round(gt, n) => over(*gt, *n, c.round),
            Cond::Ammo(gt, n) => over(*gt, *n, c.ammo),
        }
    }

    fn parse(v: &Value) -> Self {
        if v.is_null() {
            return Cond::Always;
        }
        if let Some(s) = v.as_str() {
            let mut w = s.split_whitespace();
            let (name, op, n) = (w.next().unwrap_or(""), w.next().unwrap_or("=="), w.next().and_then(|n| n.parse().ok()).unwrap_or(0));
            return match name {
                "ammoCount" => Cond::Ammo(op == ">", n),
                "reloadIterationIndex" => Cond::Round(op == ">", n),
                _ => Cond::Always,
            };
        }
        let list = |v: &Value| v.as_array().into_iter().flatten().map(Cond::parse).collect();
        let Some((k, x)) = v.as_object().and_then(|o| o.iter().next()) else { return Cond::Always };
        let s = || x.as_str().unwrap_or("").to_string();
        let b = || x.as_bool().unwrap_or(true);
        let not = |c| Cond::Not(Box::new(c));
        match k.as_str() {
            "anyOf" => Cond::Any(list(x)),
            "allOf" => Cond::All(list(x)),
            "not" => not(Cond::parse(x)),
            "hasAttachment" => Cond::Has(s()),
            "doesNotHaveAttachment" => not(Cond::Has(s())),
            "hasAttachmentAtPathPrefix" => Cond::Under(s()),
            "hasAttachmentGroup" => Cond::Group(s()),
            "doesNotHaveAttachmentGroup" => not(Cond::Group(s())),
            "hasAttachmentInCategory" => Cond::Category(s()),
            "doesNotHaveAttachmentInCategory" => not(Cond::Category(s())),
            "selectedFireMode" => Cond::Mode(s()),
            "unselectedFireMode" => not(Cond::Mode(s())),
            "isGunInHands" => Cond::InHands(b()),
            "isUsingDefaultMuzzle" => Cond::DefaultMuzzle(b()),
            "onEmptyReload" => Cond::Round(!b(), 0),
            "ammoCount" => Cond::Ammo(false, x.as_i64().unwrap_or(0) as i32),
            "onReloadIteration" => Cond::Round(false, x.as_i64().unwrap_or(0) as i32),
            "beforePreparingReload" if b() => Cond::Round(false, -1),
            "beforePreparingReload" => not(Cond::Round(false, -1)),
            "afterPreparingReload" if b() => Cond::Round(true, -1),
            "afterPreparingReload" => not(Cond::Round(true, -1)),
            _ => panic!("不认识的条件 {k}"),
        }
    }
}

/// 一段动作：名字、条件、时长（毫秒，没写是 None）。
#[derive(Clone, Debug)]
pub struct Clip {
    pub name: String,
    pub when: Cond,
    pub ms: Option<f64>,
}

fn clips(v: &Value) -> Vec<Clip> {
    v.as_array().into_iter().flatten().map(|c| Clip { name: text(c, "name"), when: Cond::parse(&c["condition"]), ms: c["duration"].as_f64() }).collect()
}

/// 第一段条件满足的。
pub fn pick<'a>(v: &'a [Clip], c: &Ctx) -> Option<&'a Clip> {
    v.iter().find(|x| x.when.test(c))
}

#[derive(Clone, Debug)]
pub struct Mode {
    pub name: String,
    /// 文字表里的键。
    pub label: String,
    pub fire: Fire,
    /// None = 枪自己的弹药。
    pub ammo: Option<String>,
    pub capacity: u32,
    pub rpm: f64,
    pub burst: u32,
    pub damage: f64,
    pub range: f64,
    pub pellets: u32,
    pub spread: f64,
    pub default_muzzle: bool,
    pub fire_clips: Vec<Clip>,
    pub prepare_clips: Vec<Clip>,
    pub complete_clips: Vec<Clip>,
    /// 开枪时镜头抖动：幅度、速度、毫秒。
    pub shake: Option<(f64, f64, f64)>,
}

#[derive(Clone, Debug)]
pub struct Pip {
    pub zoom: f32,
    pub overlay: Option<String>,
    pub mask: String,
    pub parallax: bool,
}

#[derive(Clone, Debug)]
pub struct Reticle {
    pub texture: String,
    /// 视线偏开多少就看不见了（余弦）。
    pub limit: f32,
}

/// 什么时候放特效。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum When {
    Firing,
    Hit,
}

#[derive(Clone, Debug)]
pub struct Shell {
    pub model: String,
    pub texture: String,
    pub lift: f32,
}

/// 带条件的一串特效。
pub type Effects = Vec<(When, String, Cond)>;

/// 一件东西带的本事；每种最多一个，后写的盖掉先写的。
#[derive(Clone, Debug, Default)]
pub struct Feats {
    /// 条件、拉近、晃动。
    pub aiming: Option<(Cond, (f32, f32))>,
    pub pip: Option<Pip>,
    pub reticle: Option<(Cond, Reticle)>,
    pub parts: HashMap<String, Cond>,
    pub modes: Vec<Mode>,
    pub flash: Option<(Cond, Effects)>,
    pub muzzle: Option<Cond>,
    /// 声音、音量、条件。
    pub sound: Option<(Cond, Vec<(String, f32, Cond)>)>,
    pub accuracy: Option<(Cond, f64)>,
    pub recoil: Option<(Cond, f64)>,
    pub skin: Option<String>,
    pub shell: Option<(Cond, Shell)>,
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

fn num(v: &Value, k: &str, d: f64) -> f64 {
    v[k].as_f64().unwrap_or(d)
}

fn texture(p: &str) -> String {
    full(p.trim_start_matches("pointblank:"))
}

fn names(v: &Value, k: &str) -> Vec<String> {
    v[k].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(str::to_string).collect()
}

fn effects(v: &Value) -> Effects {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|e| (if e["phase"].as_str().is_some_and(|p| p.eq_ignore_ascii_case("FIRING")) { When::Firing } else { When::Hit }, text(e, "name"), Cond::parse(&e["condition"])))
        .collect()
}

impl Feats {
    fn parse(v: &Value) -> Self {
        let mut f = Self::default();
        for x in v.as_array().into_iter().flatten() {
            let when = Cond::parse(&x["condition"]);
            match text(x, "type").to_ascii_uppercase().as_str() {
                "AIMING" => f.aiming = Some((when, (num(x, "zoom", 0.1) as f32, num(x, "viewBobbing", 1.0) as f32))),
                "PIP" => {
                    f.pip = Some(Pip {
                        zoom: num(x, "zoom", 0.9) as f32,
                        overlay: x["overlayTexture"].as_str().map(texture),
                        mask: texture(x["maskTexture"].as_str().unwrap_or("textures/gui/pip_mask_square.png")),
                        parallax: x["parallax"].as_bool().unwrap_or(false),
                    })
                }
                "RETICLE" => {
                    let parallax = x["parallax"].as_bool().unwrap_or(false);
                    let t = x["texture"].as_str().unwrap_or(if parallax { "textures/item/reticle4.png" } else { "textures/item/reticle.png" });
                    f.reticle = Some((when, Reticle { texture: texture(t), limit: (num(x, "maxAngularOffset", 5.0) as f32).clamp(0.0, 45.0).to_radians().cos() }));
                }
                "PARTVISIBILITY" => {
                    for p in x["parts"].as_array().into_iter().flatten() {
                        let c = Cond::parse(&p["condition"]);
                        f.parts.insert(text(p, "name"), if p["visible"].as_bool().unwrap_or(true) { c } else { Cond::Not(Box::new(c)) });
                    }
                }
                "FIREMODE" => f.modes = x["fireModes"].as_array().into_iter().flatten().map(Mode::parse).collect(),
                "MUZZLEFLASH" => f.flash = Some((when, effects(&x["effects"]))),
                "ACTIVEMUZZLE" => f.muzzle = Some(when),
                "SOUND" => {
                    let many: Vec<_> = x["fireSounds"].as_array().into_iter().flatten().map(|s| (text(s, "sound"), num(s, "volume", 5.0) as f32, Cond::parse(&s["condition"]))).collect();
                    let one = vec![(text(x, "fireSound"), num(x, "fireSoundVolume", 5.0) as f32, when.clone())];
                    f.sound = Some((when, if many.is_empty() { one } else { many }));
                }
                "ACCURACY" => f.accuracy = Some((when, num(x, "accuracyModifier", 1.0))),
                "RECOIL" => f.recoil = Some((when, num(x, "recoilModifier", 1.0))),
                "SKIN" => f.skin = x["texture"].as_str().map(texture),
                "SHELL_EJECTION" => {
                    let model = text(x, "model").rsplit('/').next().unwrap_or("").to_string();
                    f.shell = Some((when, Shell { model, texture: texture(&text(x, "texture")), lift: num(x, "verticalLiftScale", 1.35) as f32 }));
                }
                t => panic!("不认识的特性 {t}"),
            }
        }
        f
    }
}

impl Mode {
    fn parse(v: &Value) -> Self {
        let fire = match text(v, "type").to_ascii_uppercase().as_str() {
            "AUTOMATIC" => Fire::Auto,
            "BURST" => Fire::Burst,
            _ => Fire::Single,
        };
        let shake = v["shakeRecoilAmplitude"].is_number().then(|| (num(v, "shakeRecoilAmplitude", 0.5), num(v, "shakeRecoilSpeed", 8.0), num(v, "shakeRecoilDuration", 400.0)));
        let mut fire_clips = clips(&v["fireAnimations"]);
        if fire_clips.is_empty() {
            fire_clips.push(Clip { name: v["animationName"].as_str().unwrap_or("animation.model.fire").into(), when: Cond::Always, ms: None });
        }
        let name = text(v, "name");
        Self {
            label: v["displayName"].as_str().map_or_else(|| format!("label.pointblank.fireMode.{}", name.to_lowercase()), str::to_string),
            name,
            fire,
            ammo: v["ammo"].as_str().map(str::to_string),
            capacity: num(v, "maxAmmoCapacity", 1.0) as u32,
            rpm: num(v, "rpm", -1.0),
            burst: num(v, "burstShots", 0.0).max(0.0) as u32,
            damage: num(v, "damage", 5.0),
            range: num(v, "maxShootingDistance", 200.0),
            pellets: num(v, "pelletCount", 0.0) as u32,
            spread: num(v, "pelletSpread", 1.0),
            default_muzzle: v["isUsingDefaultMuzzle"].as_bool().unwrap_or(true),
            fire_clips,
            prepare_clips: clips(&v["prepareFireAnimations"]),
            complete_clips: clips(&v["completeFireAnimations"]),
            shake,
        }
    }
}

/// 换弹的一步。
#[derive(Clone, Debug)]
pub struct Step {
    pub phase: Phase,
    pub when: Cond,
    pub ms: f64,
    pub clip: String,
    /// 什么时候开始、多久、幅度、衰减。
    pub shakes: Vec<[f64; 4]>,
}

/// 会自己发亮的零件。
#[derive(Clone, Debug)]
pub struct Glow {
    pub bone: String,
    pub texture: Option<String>,
    /// 只画朝西那面。
    pub west: bool,
}

/// 连发时枪身越抬越高：每发的增量和上限。
#[derive(Clone, Copy, Debug, Default)]
pub struct Climb {
    pub pitch: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub pitch_cap: f64,
    pub y_cap: f64,
    pub z_cap: f64,
    pub on_aim: bool,
    pub decay: f64,
}

pub struct Gun {
    pub name: String,
    pub pistol: bool,
    pub scale: f32,
    pub capacity: u32,
    /// 一轮最多装几发。
    pub per_round: u32,
    /// 能双手各拿一把。
    pub dual: bool,
    pub lock_ms: f64,
    pub rpm: f64,
    pub burst: u32,
    pub ammo: Vec<String>,
    pub fits: Vec<String>,
    pub fit_groups: Vec<String>,
    pub defaults: Vec<String>,
    pub view_recoil: f64,
    /// 幅度、速度、毫秒。
    pub shake: (f64, f64, f64),
    /// 枪身后坐：幅度、俯仰倍数、毫秒。
    pub kick: [f64; 3],
    pub climb: Climb,
    pub sway: f64,
    pub jump: f64,
    /// 平时、瞄准、疾跑。
    pub inaccuracy: [f64; 3],
    pub fire_sound: Option<String>,
    pub fire_volume: f32,
    pub prepare_ms: f64,
    pub complete_ms: f64,
    pub effects: Effects,
    pub steps: Vec<Step>,
    pub draw: Vec<Clip>,
    pub idle: Vec<Clip>,
    pub inspect: Vec<Clip>,
    pub glows: Vec<Glow>,
    /// 会转的枪管：骨头、每秒几圈、加速、减速。
    pub spin: Option<(String, f64, f64, f64)>,
    pub scope_overlay: Option<String>,
    pub lock_overlay: Option<String>,
    /// 开始锁定、锁定了。
    pub lock_sounds: [Option<String>; 2],
}

pub struct Part {
    pub category: String,
    pub groups: Vec<String>,
    pub fits: Vec<String>,
    pub fit_groups: Vec<String>,
    pub defaults: Vec<String>,
    pub about: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Shot {
    /// 格/秒。
    pub speed: f64,
    pub gravity: f64,
    pub trails: Vec<String>,
    pub power: f32,
    pub volume: f32,
    pub blasts: Vec<String>,
    /// 毫秒。
    pub life: f64,
    pub ricochet: bool,
    pub top_down: bool,
}

/// 摆放：旋转（度）、位移（1/16 格）、缩放。
pub type Show = [Vec3; 3];

pub struct Def {
    pub id: BlockId,
    pub name: String,
    pub feats: Feats,
    pub gun: Option<Gun>,
    pub part: Option<Part>,
    pub shot: Option<Shot>,
}

/// 打印机能做的一样东西。
pub struct Print {
    pub id: BlockId,
    pub count: u32,
    /// 材料；以 # 开头是标签。
    pub need: Vec<(String, u32)>,
}

pub struct Data {
    pub defs: Vec<Def>,
    by_id: HashMap<BlockId, usize>,
    by_name: HashMap<String, usize>,
    pub show: HashMap<String, HashMap<String, Show>>,
    pub prints: Vec<Print>,
}

fn gun(v: &Value) -> (Gun, Feats) {
    let mut f = Feats::parse(&v["features"]);
    let pellets = num(v, "pelletCount", 0.0) as u32;
    let capacity = if v["maxAmmoCapacity"].is_string() { u32::MAX } else { num(v, "maxAmmoCapacity", 1.0) as u32 };
    let rpm = num(v, "rpm", 600.0);
    let burst = num(v, "burstShots", 3.0);
    if f.modes.is_empty() {
        let range = num(v, "maxShootingDistance", 200.0).min(if pellets > 1 { 50.0 } else { 1e9 });
        for n in names(v, "fireModes") {
            f.modes.push(Mode::parse(&serde_json::json!({
                "name": n, "type": n, "damage": num(v, "damage", 5.0), "rpm": rpm, "burstShots": burst, "pelletCount": pellets,
                "pelletSpread": num(v, "pelletSpread", 1.0), "maxShootingDistance": range, "fireAnimations": v["fireAnimations"],
            })));
        }
    }
    if f.muzzle.is_none() {
        f.muzzle = Some(Cond::All(vec![Cond::DefaultMuzzle(true), Cond::Not(Box::new(Cond::Category("muzzle".into())))]));
    }
    if f.flash.is_none() {
        let own = effects(&v["effects"]).into_iter().filter(|e| e.0 == When::Firing && e.1.starts_with("muzzle_flash"));
        f.flash = Some((Cond::Always, own.collect()));
    }
    if f.aiming.is_none() && v["aimingEnabled"].as_bool().unwrap_or(true) {
        f.aiming = Some((Cond::Always, (num(v, "aimingZoom", 0.05) as f32, 1.0)));
    }
    let s = &v["sustainedRecoil"];
    let mut climb = Climb { pitch_cap: 0.01, y_cap: -0.05, z_cap: 0.08, decay: 400.0, ..Climb::default() };
    if s.is_object() {
        climb = Climb {
            pitch: num(s, "pitchIncrement", 0.0025),
            y: num(s, "posYIncrement", -0.0125),
            z: num(s, "posZIncrement", 0.01),
            yaw: num(s, "yawMultiplier", 0.05),
            pitch_cap: num(s, "pitchCap", 0.01),
            y_cap: num(s, "posYCap", -0.05),
            z_cap: num(s, "posZCap", 0.08),
            on_aim: s["onAim"].as_bool().unwrap_or(false),
            decay: num(s, "decayTime", 400.0),
        };
    }
    let steps = v["phasedReloads"].as_array().into_iter().flatten().map(|r| Step {
        phase: match text(r, "phase").to_ascii_uppercase().as_str() {
            "PREPARING" => Phase::Preparing,
            "RELOADING" => Phase::Reloading,
            _ => Phase::Completing,
        },
        when: Cond::parse(&r["condition"]),
        ms: num(r, "duration", 1000.0),
        clip: text(r, "animation"),
        shakes: r["shakeEffects"].as_array().into_iter().flatten().map(|s| [num(s, "start", 0.0), num(s, "duration", 500.0), num(s, "initialAmplitude", 0.15), num(s, "rateOfAmplitudeDecay", 0.3)]).collect(),
    });
    let or = |k: &str, name: &str, ms: f64| {
        let c = clips(&v[k]);
        if c.is_empty() { vec![Clip { name: name.into(), when: Cond::Always, ms: Some(ms) }] } else { c }
    };
    let opt = |k: &str| v[k].as_str().map(str::to_string);
    let g = Gun {
        name: text(v, "name"),
        pistol: v["animationType"].as_str() == Some("PISTOL"),
        scale: num(v, "modelScale", 1.0) as f32,
        capacity,
        per_round: num(v, "maxAmmoPerReloadIteration", 1e9) as u32,
        dual: v["dualWielding"].as_bool().unwrap_or(false),
        lock_ms: num(v, "minTargetLockTime", 0.0),
        rpm,
        burst: burst as u32,
        ammo: names(v, "compatibleAmmo"),
        fits: names(v, "compatibleAttachments"),
        fit_groups: names(v, "compatibleAttachmentGroups"),
        defaults: names(v, "defaultAttachments"),
        view_recoil: num(v, "viewRecoilAmplitude", 1.0),
        shake: (num(v, "shakeRecoilAmplitude", 0.5), num(v, "shakeRecoilSpeed", 8.0), num(v, "shakeRecoilDuration", 400.0)),
        kick: [num(v, "gunRecoilInitialAmplitude", 0.3), num(v, "gunRecoilPitchMultiplier", 1.0), num(v, "gunRecoilDuration", 500.0)],
        climb,
        sway: num(v, "gunRandomizationAmplitude", 0.01),
        jump: num(v, "jumpMultiplier", 1.0),
        inaccuracy: [num(v, "inaccuracy", 0.03), num(v, "inaccuracyAiming", 0.0), num(v, "inaccuracySprinting", 0.1)],
        fire_sound: opt("fireSound"),
        fire_volume: num(v, "fireSoundVolume", 5.0) as f32,
        prepare_ms: num(v, "prepareFireCooldownDuration", 0.0),
        complete_ms: num(v, "completeFireCooldownDuration", 0.0),
        effects: effects(&v["effects"]),
        steps: steps.collect(),
        draw: or("drawAnimations", "animation.model.draw", num(v, "drawCooldownDuration", 500.0)),
        idle: clips(&v["idleAnimations"]),
        inspect: or("inspectAnimations", "animation.model.inspect", num(v, "inspectCooldownDuration", 1000.0)),
        glows: v["glowingParts"].as_array().into_iter().flatten().map(|g| Glow { bone: text(g, "name"), texture: g["texture"].as_str().map(texture), west: g["direction"].as_str() == Some("west") }).collect(),
        spin: v["rotations"].as_array().and_then(|r| r.first()).map(|r| (text(r, "modelPart"), num(r, "rpm", 180.0) / 60.0, num(r, "acceleration", 1.0), num(r, "deceleration", 5.0))),
        scope_overlay: v["scopeOverlay"].as_str().map(texture),
        lock_overlay: v["targetLockOverlay"].as_str().map(texture),
        lock_sounds: [opt("targetStartLockingSound"), opt("targetLockedSound")],
    };
    (g, f)
}

static DATA: OnceLock<Data> = OnceLock::new();

static TABLES: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../tables/guns.json")).expect("枪的数据坏了"));

/// 登记的时候用：表里有没有这个名字，是枪的话能不能双持。那时物品还没有编号，[`data`] 不能用——它只建一次，建出来是空的。
pub fn listed(name: &str) -> Option<bool> {
    let find = |k: &str| TABLES[k].as_array().unwrap().iter().find(|x| x["name"] == name);
    find("guns").map(|g| gun(g).0.dual).or_else(|| find("attachments").or_else(|| find("ammo")).map(|_| false))
}

/// 全部枪械的数据，按物品编号查。模组登记期间不能调，见 [`listed`]。
pub fn data() -> &'static Data {
    DATA.get_or_init(|| {
        let v = &*TABLES;
        let r = reg();
        let mut d = Data { defs: Vec::new(), by_id: HashMap::new(), by_name: HashMap::new(), show: HashMap::new(), prints: Vec::new() };
        let mut add = |name: String, feats, gun, part, shot| {
            let Some(id) = r.item(&full(&name)) else { return };
            d.by_id.insert(id, d.defs.len());
            d.by_name.insert(name.clone(), d.defs.len());
            d.defs.push(Def { id, name, feats, gun, part, shot });
        };
        for g in v["guns"].as_array().unwrap() {
            let (g, f) = gun(g);
            add(g.name.clone(), f, Some(g), None, None);
        }
        for a in v["attachments"].as_array().unwrap() {
            let p = Part {
                category: text(a, "category"),
                groups: names(a, "groups"),
                fits: names(a, "compatibleAttachments"),
                fit_groups: names(a, "compatibleAttachmentGroups"),
                defaults: names(a, "defaultAttachments"),
                about: a["description"].as_str().map(str::to_string),
            };
            add(text(a, "name"), Feats::parse(&a["features"]), None, Some(p), None);
        }
        for a in v["ammo"].as_array().unwrap() {
            let p = &a["projectile"];
            let shot = p.is_object().then(|| Shot {
                speed: num(p, "speed", 50.0),
                gravity: num(p, "gravity", 0.05),
                trails: names(p, "trails"),
                power: num(&p["explosion"], "power", 2.0) as f32,
                volume: num(&p["explosion"], "volume", 4.0) as f32,
                blasts: names(&p["explosion"], "effects"),
                life: num(p, "life", 5000.0),
                ricochet: p["ricochet"].as_bool().unwrap_or(false),
                top_down: p["topDown"].as_bool().unwrap_or(false),
            });
            add(text(a, "name"), Feats::default(), None, None, shot);
        }
        for (n, s) in v["display"].as_object().unwrap() {
            let v3 = |x: &Value| Vec3::from(std::array::from_fn(|i| x[i].as_f64().unwrap_or(0.0) as f32));
            let m = s.as_object().unwrap().iter().map(|(k, x)| (k.clone(), [v3(&x[0]), v3(&x[1]), v3(&x[2])])).collect();
            d.show.insert(n.clone(), m);
        }
        let made: BTreeMap<String, Value> = serde_json::from_str(include_str!("../tables/recipes.json")).expect("打印机配方坏了");
        for &(n, ..) in super::table::ITEMS {
            if let (Some(m), Some(id)) = (made.get(n), r.item(&full(n))) {
                let need = m["need"].as_array().unwrap().iter().map(|x| (x[0].as_str().unwrap().to_string(), x[1].as_u64().unwrap() as u32));
                d.prints.push(Print { id, count: m["count"].as_u64().unwrap_or(1) as u32, need: need.collect() });
            }
        }
        d
    })
}

/// 登记的名字。
pub fn full(name: &str) -> String {
    format!("pointblank:{name}")
}

/// 物品名去掉命名空间；不是这个模组的是 None。
pub fn short(name: &'static str) -> Option<&'static str> {
    name.strip_prefix("pointblank:")
}

pub fn def(id: BlockId) -> Option<&'static Def> {
    let d = data();
    d.by_id.get(&id).map(|&i| &d.defs[i])
}

pub fn named(name: &str) -> Option<&'static Def> {
    let d = data();
    d.by_name.get(name).map(|&i| &d.defs[i])
}

pub fn gun_of(id: BlockId) -> Option<&'static Gun> {
    def(id)?.gun.as_ref()
}

/// 这件东西在某种场合怎么摆。
pub fn show(name: &str, place: &str) -> Option<&'static Show> {
    data().show.get(name)?.get(place)
}
