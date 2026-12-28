//! 管画面的命令背后的状态：血条、秒表、玩家的后处理效果，和定位栏上有哪些点（openspec 变更 commands-display）。
//! 照原版 26.3 `server/bossevents/CustomBossEvent`、`world/BossEvent`、`world/Stopwatch(es)`、`world/waypoints`。

use super::{Commands, Host};
use crate::item::Stack;
use crate::text::Text;
use super::entity::EntityId;
use super::nbt::Tag;
use crate::attribute::{WAYPOINT_RECEIVE_RANGE, WAYPOINT_TRANSMIT_RANGE};
use crate::level::Level;
use crate::mob::{Mob, Mobs};
use crate::player::{GameMode, Player};
use crate::vitals::Effect;
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::time::Instant;

/// 血条的颜色：名字和写它的名字时用的字的颜色（`BossEvent.BossBarColor`）。次序也是贴图的次序。
pub const BAR_COLORS: [(&str, u32); 7] =
    [("pink", 0xFF5555), ("blue", 0x5555FF), ("red", 0xAA0000), ("green", 0x55FF55), ("yellow", 0xFFFF55), ("purple", 0x0000AA), ("white", 0xFFFFFF)];

/// 血条分几段（`BossEvent.BossBarOverlay`）。
pub const BAR_STYLES: [&str; 5] = ["progress", "notched_6", "notched_10", "notched_12", "notched_20"];

/// 原版自带的后处理效果，补全时列（`assets/minecraft/post_effect`）。
pub(crate) const POST_EFFECTS: [&str; 5] = ["minecraft:blur", "minecraft:creeper", "minecraft:entity_outline", "minecraft:invert", "minecraft:spider"];

const WHITE: usize = 6;

/// 一条血条（`CustomBossEvent`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BossBar {
    pub id: String,
    pub name: Text,
    /// [`BAR_COLORS`]、[`BAR_STYLES`] 里的第几个。
    pub color: usize,
    pub style: usize,
    pub value: i32,
    pub max: i32,
    pub visible: bool,
    /// 给谁看，按 UUID 记。
    pub players: Vec<[i32; 4]>,
}

impl BossBar {
    pub(crate) fn new(id: &str, name: Text) -> Self {
        Self { id: id.into(), name, color: WHITE, style: 0, value: 0, max: 100, visible: true, players: Vec::new() }
    }

    /// 0 到 1。
    pub fn progress(&self) -> f32 {
        (self.value as f32 / self.max as f32).clamp(0.0, 1.0)
    }

    /// `getDisplayName`：带方括号的名字，血条的颜色。
    pub(crate) fn shown(&self) -> Text {
        self.name.clone().bracketed().tinted(BAR_COLORS.get(self.color).map(|c| c.1))
    }

    /// 存档里的写坏了的不要。
    fn sound(&self) -> bool {
        self.color < BAR_COLORS.len() && self.style < BAR_STYLES.len()
    }
}

/// 从程序开始过了多少毫秒，真实时间（`Stopwatches.currentTime`）。
fn millis() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as i64
}

/// 一块秒表（`Stopwatch`）：什么时候开始的，在那以前已经走了多少毫秒。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stopwatch {
    since: i64,
    before: i64,
}

impl Stopwatch {
    pub fn new(before: i64) -> Self {
        Self { since: millis(), before }
    }
    pub fn elapsed(&self) -> i64 {
        self.before + millis() - self.since
    }
    pub fn seconds(&self) -> f64 {
        self.elapsed() as f64 / 1000.0
    }
}

/// 存在 `Commands` 里的那一份。
#[derive(Default)]
pub(crate) struct Display {
    /// 按建的先后。
    pub bars: Vec<BossBar>,
    pub watches: BTreeMap<String, Stopwatch>,
    /// 正换在上面的玩家的后处理效果，按加的先后（`ServerPlayer.postEffects`）。
    pub effects: Vec<String>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Saved {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    bossbars: Vec<BossBar>,
    /// 已经走了多少毫秒。
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    stopwatches: BTreeMap<String, i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    post_effects: Vec<String>,
}

impl Display {
    /// 什么都没有时是 None。`own`：正换在上面的人的效果一起存。
    pub(super) fn save(&self, own: bool) -> Option<Saved> {
        let effects = if own { self.effects.clone() } else { Vec::new() };
        if self.bars.is_empty() && self.watches.is_empty() && effects.is_empty() {
            return None;
        }
        let stopwatches = self.watches.iter().map(|(id, w)| (id.clone(), w.elapsed())).collect();
        Some(Saved { bossbars: self.bars.clone(), stopwatches, post_effects: effects })
    }
}

impl From<Saved> for Display {
    fn from(s: Saved) -> Self {
        Self {
            bars: s.bossbars.into_iter().filter(BossBar::sound).collect(),
            watches: s.stopwatches.into_iter().map(|(id, ms)| (id, Stopwatch::new(ms))).collect(),
            effects: s.post_effects,
        }
    }
}

/// 图标存在实体 NBT 的这个键里（`LivingEntity.addAdditionalSaveData`）。
pub(crate) const ICON: &str = "locator_bar_icon";
pub(crate) const DEFAULT_STYLE: &str = "minecraft:default";

/// 定位栏上的一个点。
#[derive(Clone, Debug, PartialEq)]
pub struct Waypoint {
    /// 哪只生物。
    pub mob: u32,
    /// `0xRRGGBB`
    pub color: u32,
    /// `waypoint_style` 的 id。
    pub style: String,
}

/// 生物的信号传多远；0 是不发。
fn mob_range(m: &Mob) -> f64 {
    // 隐身把范围乘 0（`MobEffects.INVISIBILITY`）
    if m.invisible() { 0.0 } else { m.attribute_value(WAYPOINT_TRANSMIT_RANGE) }
}

/// 玩家的信号传多远；蹲着、隐身、戴着南瓜或头颅都是 0（`Waypoint.addHideAttribute`）。`hat` 是头上戴的。
pub fn signal_range(p: &Player, hat: Option<Stack>) -> f64 {
    let hidden = p.crouching || p.vitals.effects.iter().any(|e| e.0 == Effect::Invisibility) || hat.is_some_and(|s| crate::things::headgear(s.name()));
    if hidden { 0.0 } else { p.attribute_value(WAYPOINT_TRANSMIT_RANGE) }
}

impl Commands {
    /// 玩家看得见的血条，按次序。
    pub fn boss_bars(&self) -> impl Iterator<Item = &BossBar> {
        self.display.bars.iter().filter(|b| b.visible && b.players.contains(&self.me.uuid))
    }

    /// 玩家身上的后处理效果，按次序。
    pub fn post_effects(&self) -> &[String] {
        &self.display.effects
    }

    /// 正在发信号的活物，玩家在前（`ServerWaypointManager.transmitters`）。
    pub(crate) fn transmitters(&mut self, host: &mut dyn Host) -> Vec<EntityId> {
        let mut v: Vec<EntityId> = host.ids().into_iter().map(EntityId::Player).collect();
        v.retain(|e| super::entity::on(self, host, *e, |_, host| signal_range(host.player(), host.slot(super::ARMOR_SLOT)) > 0.0));
        v.extend(host.mobs().list.iter().filter(|m| mob_range(m) > 0.0).map(|m| EntityId::Mob(m.id)));
        v
    }

    /// 发信号的生物都得有 UUID：默认的颜色按它算，中途才给的话颜色会变。
    pub(crate) fn name_transmitters(&mut self, host: &mut dyn Host) {
        let new = |m: &&Mob| !self.uuids.contains_key(&EntityId::Mob(m.id)) && mob_range(m) > 0.0;
        let list: Vec<EntityId> = host.mobs().list.iter().filter(new).map(|m| EntityId::Mob(m.id)).collect();
        for id in list {
            self.uuid(host, id);
        }
    }

    /// 哪些生物在发信号：图标、在哪、传多远。和收的人无关，几个人收时算一次就够。
    pub fn beacons(&self, lv: &Level, mobs: &Mobs) -> Vec<(Waypoint, DVec3, f64)> {
        if !lv.game_rules.on(crate::gamerules::Rule::LOCATOR_BAR) {
            return Vec::new();
        }
        self.ranged.fetch_add(mobs.list.len() as u64, Ordering::Relaxed);
        let sends = |m: &Mob| {
            let r = mob_range(m);
            (r > 0.0).then(|| {
                let (color, style) = self.waypoint_icon(EntityId::Mob(m.id));
                (Waypoint { mob: m.id, color, style }, m.pos, r)
            })
        };
        mobs.list.iter().filter_map(sends).collect()
    }

    /// [`Self::beacons`] 一共看过几只生物（测试数它）。
    pub fn beacons_checked(&self) -> u64 {
        self.ranged.load(Ordering::Relaxed)
    }

    /// 玩家的定位栏上有哪些点（`WaypointTransmitter.doesSourceIgnoreReceiver`、`cloneAndAssignStyle`）；一个都没有时不画定位栏。
    /// `ride` 是玩家骑着的生物，它的点不显示。
    pub fn waypoints(&self, lv: &Level, p: &Player, mobs: &Mobs, ride: Option<u32>) -> Vec<Waypoint> {
        let receive = p.attribute_value(WAYPOINT_RECEIVE_RANGE);
        let seen = |w: &(Waypoint, DVec3, f64)| p.mode == GameMode::Spectator || ride != Some(w.0.mob) && w.1.distance(p.pos) < w.2.min(receive);
        self.beacons(lv, mobs).into_iter().filter(seen).map(|w| w.0).collect()
    }

    /// 它在定位栏上的颜色（`0xRRGGBB`）和样式。
    pub fn waypoint_icon(&self, id: EntityId) -> (u32, String) {
        let icon = self.extra.get(&id).and_then(|c| c.get(ICON)).and_then(Tag::as_compound);
        let own = icon.and_then(|c| c.get("color")).and_then(Tag::as_f64).map(|v| v as i64 as u32 & 0xFF_FFFF);
        // 黑队换成深灰，不然看不见
        let team = || self.team_of(id).and_then(|(_, t)| t.rgb()).map(|c| if c == 0 { 0x30_3030 } else { c });
        let uuid = || {
            let (EntityId::Player(n) | EntityId::Mob(n) | EntityId::Item(n) | EntityId::Thing(n)) = id;
            self.uuid_of(id).unwrap_or([n as i32, 0, 0, 0]).iter().fold(0, |a, b| a ^ b) as u32
        };
        let color = own.or_else(team).unwrap_or_else(|| bright(uuid()));
        (color, icon.and_then(|c| c.get("style")).and_then(Tag::as_str).map_or_else(|| DEFAULT_STYLE.into(), super::full_id))
    }
}

/// `ARGB.setBrightness(color, 0.9)`：色相和饱和度不变，明度换成 0.9。
pub fn bright(c: u32) -> u32 {
    let rgb = [16, 8, 0].map(|s| (c >> s & 255) as f32);
    let max = rgb.into_iter().fold(0.0, f32::max);
    let [r, g, b] = rgb.map(|v| if max == 0.0 { 229.5f32 } else { v / max * 229.5 }.round() as u32);
    r << 16 | g << 8 | b
}

/// 定位栏上一个点画在哪：偏离正前方多少度（右边是正的），在画面的上面、里面还是下面。照 `TrackedWaypoint`。
/// `eye`、`yaw`、`pitch` 是相机，`fov` 是上下的视角，都是度；`at` 是对方的眼睛，超过 332 格时只认方向。
pub fn bearing(eye: DVec3, yaw: f32, pitch: f32, fov: f32, at: DVec3) -> (f64, std::cmp::Ordering) {
    let d = at - eye;
    let angle = (d.z.atan2(d.x).to_degrees() - 90.0 - yaw as f64 + 180.0).rem_euclid(360.0) - 180.0;
    let half = (fov as f64 / 2.0).to_radians().tan();
    let up = if d.length() > FAR {
        // 地平线在画面的哪里
        (pitch as f64).to_radians().tan() / half
    } else {
        let (sin, cos) = (pitch as f64).to_radians().sin_cos();
        let flat = d.x * -(yaw as f64).to_radians().sin() + d.z * (yaw as f64).to_radians().cos();
        let (ahead, above) = (flat * cos - d.y * sin, flat * sin + d.y * cos);
        let y = above / ahead.abs() / half;
        // 在背后又没超出画面高度的：照抄原版，偏下的算上面（那里比的是翻过来的坐标）
        if ahead < 0.0 && y != 0.0 && y.abs() <= 1.0 { -y.signum() * f64::INFINITY } else { y }
    };
    let side = if up > 1.0 {
        std::cmp::Ordering::Greater
    } else if up < -1.0 {
        std::cmp::Ordering::Less
    } else {
        std::cmp::Ordering::Equal
    };
    (angle, side)
}

/// `WaypointTransmitter.isReallyFar`
pub const FAR: f64 = 332.0;

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering::*;

    #[test]
    fn bearing_is_right_positive_and_flags_offscreen() {
        let at = |x, y, z| bearing(DVec3::ZERO, 0.0, 0.0, 70.0, DVec3::new(x, y, z));
        // 朝南（+z）看，西边（-x）在右手
        assert!((at(0.0, 0.0, 10.0).0).abs() < 1e-9);
        assert!((at(-10.0, 0.0, 10.0).0 - 45.0).abs() < 1e-9);
        assert!((at(10.0, 0.0, 10.0).0 + 45.0).abs() < 1e-9);
        assert_eq!((at(0.0, 0.0, 10.0).1, at(0.0, 9.0, 10.0).1, at(0.0, -9.0, 10.0).1), (Equal, Greater, Less));
        // 低头看时正前方的东西在上面
        assert_eq!(bearing(DVec3::ZERO, 0.0, 60.0, 70.0, DVec3::new(0.0, 0.0, 10.0)).1, Greater);
        // 很远的只看地平线
        assert_eq!(bearing(DVec3::ZERO, 0.0, 0.0, 70.0, DVec3::new(0.0, 900.0, 10.0)).1, Equal);
    }

    #[test]
    fn brightness_keeps_hue() {
        assert_eq!((bright(0), bright(0x800000), bright(0x804000)), (0xE6E6E6, 0xE60000, 0xE67300));
    }
}
