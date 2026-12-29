//! F3 调试画面（26.3 `DebugScreenOverlay`、`DebugScreenEntryList` 和 `components/debug/`）。
//! 每一项可以常显、只在按了 F3 时显示、关掉，在 F3 + F6 的界面里改（`gui/menu/debug.rs`）。

use crate::gui::{Gui, canvas::Canvas};
use glam::{DVec3, IVec3, Mat4, Vec3};
use sim::Blocks;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use world::{BlockId, blocks::reg};

/// 有哪些项，按名字排好（`Identifier` 的先后）。原版里我们没有对应内容的不列。
pub const ENTRIES: [&str; 16] = [
    CROSSHAIR,
    "biome",
    "day_count",
    "fps",
    "game_version",
    "gpu_utilization",
    "light_levels",
    "looking_at_block_state",
    "looking_at_fluid_state",
    "memory",
    "player_position",
    "player_section_position",
    "player_speed",
    "simple_performance_impactors",
    "system_specs",
    "tps",
];

pub const CROSSHAIR: &str = "3d_crosshair";

/// 看得多远（`DebugEntryLookingAt.RANGE`）。
const RANGE: f64 = 20.0;

/// 不是屏幕上的字，列在「渲染」那一类。
pub fn renders(id: &str) -> bool {
    id == CROSSHAIR
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Status {
    #[serde(rename = "alwaysOn")]
    Always,
    #[serde(rename = "inOverlay")]
    Overlay,
    #[default]
    #[serde(rename = "never")]
    Never,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    Default,
    Performance,
}

impl Profile {
    fn statuses(self) -> BTreeMap<String, Status> {
        use Status::*;
        let list: &[(&str, Status)] = match self {
            Profile::Default => &[
                (CROSSHAIR, Overlay),
                ("game_version", Overlay),
                ("tps", Overlay),
                ("fps", Overlay),
                ("memory", Overlay),
                ("system_specs", Overlay),
                ("player_position", Overlay),
                ("player_section_position", Overlay),
                ("simple_performance_impactors", Overlay),
            ],
            Profile::Performance => &[("tps", Overlay), ("fps", Always), ("gpu_utilization", Overlay), ("memory", Overlay), ("simple_performance_impactors", Overlay)],
        };
        list.iter().map(|&(id, s)| (key(id), s)).collect()
    }
}

fn key(id: &str) -> String {
    format!("minecraft:{id}")
}

/// 游戏目录里的 `debug-profile.json`。
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile: Option<Profile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    custom: Option<BTreeMap<String, Status>>,
}

/// 各项开没开，存在哪。
#[derive(Clone)]
pub struct Entries {
    file: Option<PathBuf>,
    /// 按了 F3。
    pub overlay: bool,
    profile: Option<Profile>,
    all: BTreeMap<String, Status>,
}

impl Entries {
    /// 从 `file` 读；没有、读不懂的用默认的一套。`None` 是只在内存里。
    pub fn load(file: Option<PathBuf>) -> Entries {
        let mut e = Entries { file, overlay: false, profile: Some(Profile::Default), all: Profile::Default.statuses() };
        let Some(f) = e.file.as_ref().filter(|f| f.is_file()) else { return e };
        let saved = std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice::<Saved>(&b).map_err(|e| e.to_string()));
        match saved {
            Ok(Saved { profile: Some(p), .. }) => (e.profile, e.all) = (Some(p), p.statuses()),
            Ok(s) => (e.profile, e.all) = (None, s.custom.unwrap_or_default()),
            Err(why) => world::log::warn(format!("{} 读不了，用默认的：{why}", f.display())),
        }
        e
    }

    pub fn status(&self, id: &str) -> Status {
        self.all.get(&key(id)).copied().unwrap_or_default()
    }

    pub fn uses(&self, p: Profile) -> bool {
        self.profile == Some(p)
    }

    pub fn set(&mut self, id: &str, s: Status) {
        self.profile = None;
        self.all.insert(key(id), s);
        self.save();
    }

    pub fn choose(&mut self, p: Profile) {
        (self.profile, self.all) = (Some(p), p.statuses());
        self.save();
    }

    /// 现在显示不显示。
    pub fn on(&self, id: &str) -> bool {
        match self.status(id) {
            Status::Always => true,
            Status::Overlay => self.overlay,
            Status::Never => false,
        }
    }

    pub fn any(&self) -> bool {
        ENTRIES.iter().any(|id| self.on(id))
    }

    fn save(&self) {
        let Some(f) = &self.file else { return };
        let s = Saved { profile: self.profile, custom: self.profile.is_none().then(|| self.all.clone()) };
        let r = serde_json::to_vec(&s).map_err(std::io::Error::other).and_then(|b| std::fs::write(f, b));
        if let Err(e) = r {
            world::log::warn(format!("{} 没存上：{e}", f.display()));
        }
    }
}

/// 画面上要写的数，每帧现取。
pub struct Facts<'a> {
    pub fps: f32,
    /// None = 不限。
    pub limit: Option<u32>,
    pub present_mode: &'a str,
    pub refresh: u32,
    /// 显卡一帧花的毫秒。
    pub gpu_ms: f32,
    pub window: (u32, u32),
    pub density: f64,
    pub gpu: &'a str,
    pub gpu_vendor: &'a str,
    pub gpu_type: &'a str,
    pub driver: &'a str,
    pub memory: Memory,
    /// 自己进程里的服务端一刻花的毫秒；None = 连着别人的。
    pub tick_ms: Option<f32>,
    pub tick_target: f32,
    pub sprinting: bool,
    pub frozen: bool,
    pub stepping: bool,
    /// 每秒发、收多少条。
    pub traffic: [f32; 2],
    pub pos: DVec3,
    pub speed: f64,
    pub y_rot: f32,
    pub x_rot: f32,
    pub forced: usize,
    pub clouds: &'a str,
    pub filtering: &'a str,
    pub day: i64,
    pub biome: Option<String>,
    /// 天光、方块光。
    pub light: (u8, u8),
    pub raw_light: u8,
    pub block: Option<(IVec3, BlockId)>,
    pub fluid: Option<(IVec3, BlockId)>,
}

fn wrap(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// 一个方块状态的几行：位置、名字、各属性。
fn state_lines(title: &str, p: IVec3, name: &str, id: Option<BlockId>) -> Vec<String> {
    let mut out = vec![format!("§n{title}: {}, {}, {}", p.x, p.y, p.z), name.into()];
    let Some(id) = id else { return out };
    for p in &reg().block(id).props {
        let v = reg().get(id, p.name).unwrap_or_default();
        let color = match v {
            "true" => "§a",
            "false" => "§c",
            _ => "",
        };
        out.push(format!("{}: {color}{v}", p.name));
    }
    out
}

impl crate::App {
    /// 这一帧 F3 要写的字；什么都不用写时是 None。
    pub(crate) fn debug_lines(&mut self) -> Option<[Vec<String>; 2]> {
        // 藏着界面时不画，有界面开着时照画
        if !self.in_world || self.hide_gui && self.menu.is_none() && !self.screen_open() {
            return None;
        }
        let e = &self.gui.as_ref()?.f3;
        if !e.any() {
            return None;
        }
        let (info, size) = self.renderer.as_ref().map(|r| (&r.info, r.extent()))?;
        let limit = self.frame_limit();
        let window = self.window.as_ref()?;
        let c = &self.camera;
        let stats = c.local.connection.handle().transport().stats();
        let (memory, traffic) = self.f3_meter.read(Instant::now(), [stats.messages_sent, stats.messages_received]);
        let pos = c.camera_feet();
        let feet = pos.floor().as_ivec3();
        let (y_rot, x_rot) = c.facing();
        let view = crate::WorldView(&self.streamer);
        let (eye, cam) = c.camera(&view);
        let look = cam.view.transpose().transform_vector3(Vec3::NEG_Z).as_dvec3();
        let [status, forced] = c.local.beside.as_ref().map_or([None, None], |b| b.load().map(Some));
        let light = self.streamer.light_at(feet.x, feet.y, feet.z);
        let rate = &c.replica.level.tick_rate;
        let f = Facts {
            fps: self.fps_shown,
            limit,
            present_mode: &info.present_mode.to_lowercase(),
            refresh: window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).map_or(0, |r| (r as f32 / 1000.0).round() as u32),
            gpu_ms: self.gpu_shown,
            window: size,
            density: window.scale_factor(),
            gpu: &info.gpu,
            gpu_vendor: info.vendor,
            gpu_type: info.kind,
            driver: &info.driver,
            memory,
            tick_ms: status.map(|n| n as f32 / 1e6),
            tick_target: rate.millis_per_tick(),
            // 冲刺副本不知道
            sprinting: c.game.lv.tick.is_sprinting(),
            frozen: rate.is_frozen(),
            stepping: rate.is_stepping(),
            traffic,
            pos,
            speed: (c.game.player.pos - c.game.player.old_pos).length(),
            y_rot,
            x_rot,
            forced: forced.unwrap_or(0) as usize,
            clouds: match self.options.clouds {
                crate::options::CloudStatus::Off => "",
                crate::options::CloudStatus::Fast => "fast-clouds ",
                crate::options::CloudStatus::Fancy => "fancy-clouds ",
            },
            filtering: "None",
            day: (c.replica.level.clock.now() / 24000.0).floor() as i64,
            biome: self.streamer.biome_at(feet).map(|b| b.name().to_owned()),
            light,
            raw_light: light.0.max(light.1),
            block: e.on("looking_at_block_state").then(|| sim::collide::pick_block(&view, eye, look, RANGE)).flatten().map(|h| (h.pos, view.block(h.pos.x, h.pos.y, h.pos.z))),
            fluid: e.on("looking_at_fluid_state").then(|| sim::collide::pick_fluid(&view, eye, look, RANGE, false)).flatten().map(|h| (h.pos, view.block(h.pos.x, h.pos.y, h.pos.z))),
        };
        let name = |a| crate::options::bind_name(self.options.bind(a), &|k| self.gui.as_ref().map_or(k.to_string(), |g| g.tr(k)));
        Some(sides(e, &f, &format!("{}+{}", name(crate::options::Act::Stats), name(crate::options::Act::DebugOptions))))
    }
}

/// 收各项写的字，再分到左右两边（`DebugScreenOverlay.extractRenderState`）。
#[derive(Default)]
struct Sheet {
    left: Vec<String>,
    right: Vec<String>,
    lines: Vec<String>,
    groups: Vec<(&'static str, Vec<String>)>,
}

impl Sheet {
    /// 最要紧的：哪边短放哪边。
    fn first(&mut self, l: String) {
        if self.left.len() > self.right.len() { &mut self.right } else { &mut self.left }.push(l);
    }

    fn group(&mut self, id: &'static str, l: impl IntoIterator<Item = String>) {
        match self.groups.iter_mut().find(|g| g.0 == id) {
            Some(g) => g.1.extend(l),
            None => self.groups.push((id, l.into_iter().collect())),
        }
    }

    fn entry(&mut self, id: &str, f: &Facts) {
        let feet = f.pos.floor().as_ivec3();
        match id {
            "game_version" => self.first(format!("Minecraft 26.3 (rust-mc {}/rust-mc)", env!("CARGO_PKG_VERSION"))),
            "fps" => {
                let limit = f.limit.map_or("inf".into(), |l| l.to_string());
                self.first(format!("{} fps T: {limit} ({}) @{}Hz", f.fps as i32, f.present_mode, f.refresh));
            }
            "tps" => {
                let state = match (f.tick_ms.is_some() && f.sprinting, f.stepping, f.frozen) {
                    (true, ..) => " (sprinting)",
                    (_, true, _) => " (frozen - stepping)",
                    (_, _, true) => " (frozen)",
                    _ => "",
                };
                let [tx, rx] = f.traffic;
                self.lines.push(match f.tick_ms {
                    Some(ms) => {
                        let target = if f.sprinting { "-".into() } else { format!("{:.1}", f.tick_target) };
                        format!("Integrated server @ {ms:.1}/{target} ms{state}, {tx:.0} tx, {rx:.0} rx")
                    }
                    None => format!("\"rust-mc\" server{state}, {tx:.0} tx, {rx:.0} rx"),
                });
            }
            "memory" => {
                let m = &f.memory;
                let (max, mib) = (m.max.max(1), |b: u64| b / 1024 / 1024);
                self.group(
                    "memory",
                    [
                        format!("Mem: {:2}% {:03}/{:03}MiB", m.used * 100 / max, mib(m.used), mib(m.max)),
                        format!("Allocation rate: {:03}MiB/s", m.rate / 1024 / 1024),
                        format!("Allocated: {:2}% {:03}MiB", m.total * 100 / max, mib(m.total)),
                    ],
                );
            }
            "system_specs" => {
                let (w, h) = f.window;
                self.group(
                    "system",
                    [
                        format!("CPU: {}", cpu()),
                        format!("Display: {w}x{h} ({})", f.gpu_vendor),
                        format!("Window: {:.0}x{:.0} ({:.2}x pixel density)", w as f64 / f.density, h as f64 / f.density, f.density),
                        format!("{}{}", f.gpu, f.gpu_type),
                        format!("Vulkan {}", f.driver),
                    ],
                );
            }
            "player_position" => {
                let (cx, cz) = (feet.x >> 4, feet.z >> 4);
                // 南 0、西 1、北 2、东 3
                let (dir, toward) = [("south", "Towards positive Z"), ("west", "Towards negative X"), ("north", "Towards negative Z"), ("east", "Towards positive X")]
                    [((f.y_rot / 90.0 + 0.5).floor() as i32 & 3) as usize];
                self.group(
                    "position",
                    [
                        format!("XYZ: {:.3} / {:.5} / {:.3}", f.pos.x, f.pos.y, f.pos.z),
                        format!("Block: {} {} {}", feet.x, feet.y, feet.z),
                        format!("Chunk: {cx} {} {cz} [{} {} in r.{}.{}.mca]", feet.y >> 4, cx & 31, cz & 31, cx >> 5, cz >> 5),
                        format!("Facing: {dir} ({toward}) ({:.1} / {:.1})", wrap(f.y_rot), wrap(f.x_rot)),
                        format!("minecraft:overworld FC: {}", f.forced),
                    ],
                );
            }
            "player_section_position" => self.group("position", [format!("Section-relative: {:02} {:02} {:02}", feet.x & 15, feet.y & 15, feet.z & 15)]),
            "player_speed" => self.group("position", [format!("Speed: {:.3} blocks/tick", f.speed)]),
            "simple_performance_impactors" => {
                self.lines.extend([format!("{}B: 2", f.clouds), format!("Filtering: {}", f.filtering), "Terrain Rendering: multidrawindirect".into()]);
            }
            "gpu_utilization" => {
                let used = f.gpu_ms * f.fps / 10.0;
                self.lines.push(if used > 100.0 { "GPU: §c100%".into() } else { format!("GPU: {used:.0}%") });
            }
            "day_count" => self.lines.push(format!("Day #{}", f.day)),
            "biome" => self.lines.extend(f.biome.as_ref().map(|b| format!("Biome: {b}"))),
            "light_levels" => self.group("light", [format!("Client Light: {} ({} sky, {} block)", f.raw_light, f.light.0, f.light.1)]),
            "looking_at_block_state" => {
                let l = f.block.map(|(p, id)| state_lines("Targeted Block", p, &reg().block(id).ident.to_string(), Some(id)));
                self.group("looking_at_block", l.unwrap_or_default());
            }
            "looking_at_fluid_state" => {
                let l = f.fluid.map(|(p, id)| match sim::fluid::fluid_of(id) {
                    Some(k) => {
                        let mut l = state_lines("Targeted Fluid", p, &fluid_name(id, k.kind, k.source), None);
                        l.push(format!("falling: {}", if k.falling { "§atrue" } else { "§cfalse" }));
                        if !k.source {
                            l.push(format!("level: {}", k.amount));
                        }
                        l
                    }
                    None => state_lines("Targeted Fluid", p, "minecraft:empty", None),
                });
                self.group("looking_at_fluid", l.unwrap_or_default());
            }
            _ => {}
        }
    }

    /// 左边、右边从上到下的每一行，空的是空一行。
    fn sides(self) -> [Vec<String>; 2] {
        let Sheet { mut left, mut right, lines, groups } = self;
        for side in [&mut left, &mut right] {
            if !side.is_empty() {
                side.push(String::new());
            }
        }
        if !lines.is_empty() {
            let mid = lines.len().div_ceil(2);
            for (side, part) in [(&mut left, &lines[..mid]), (&mut right, &lines[mid..])] {
                if !part.is_empty() {
                    side.extend_from_slice(part);
                    side.push(String::new());
                }
            }
        }
        let mid = groups.len().div_ceil(2);
        for (i, (_, l)) in groups.into_iter().enumerate().filter(|g| !g.1.1.is_empty()) {
            let side = if i < mid { &mut left } else { &mut right };
            side.extend(l);
            side.push(String::new());
        }
        [left, right]
    }
}

/// `kind` 是流体的编号：1 水、2 岩浆，模组的写它的方块。
fn fluid_name(id: BlockId, kind: u8, source: bool) -> String {
    let flowing = if source { "" } else { "flowing_" };
    match kind {
        1 => format!("minecraft:{flowing}water"),
        2 => format!("minecraft:{flowing}lava"),
        _ => reg().block(id).ident.to_string(),
    }
}

/// 左右两边的字。`edit` 是按了 F3 时最后一行里写的键名。
pub fn sides(e: &Entries, f: &Facts, edit: &str) -> [Vec<String>; 2] {
    let mut s = Sheet::default();
    for id in ENTRIES.iter().filter(|id| e.on(id)) {
        s.entry(id, f);
    }
    let mut out = s.sides();
    if e.overlay {
        out[0].extend([String::new(), format!("To edit: press [{edit}]")]);
    }
    out
}

/// 画两边的字；先画全部的底，再画字。
pub fn draw(g: &mut Gui, cv: &mut Canvas, sides: &[Vec<String>; 2], scale: i32) {
    let std = g.scale;
    let (w, h) = ((g.size.0 * std as f32) as u32, (g.size.1 * std as f32) as u32);
    let max = crate::gui::canvas::gui_scale(0, w, h);
    let new = match scale {
        -1 => std,
        0 => max / 2,
        n => max.min(n as u32),
    };
    let mut width = g.size.0;
    let old = cv.xf;
    if new > 0 && new < std {
        cv.xf = Some(glam::Affine2::from_scale(glam::Vec2::splat(new as f32 / std as f32)));
        width = (w / new) as f32;
    }
    let mut rows = Vec::new();
    for (right, side) in [false, true].into_iter().zip(sides) {
        for (i, l) in side.iter().enumerate().filter(|l| !l.1.is_empty()) {
            let tw = g.font.width_fmt(l, &mut g.atlas, false);
            let x = if right { width - 2.0 - tw } else { 2.0 };
            rows.push((l, x, 2.0 + 9.0 * i as f32, tw));
        }
    }
    for &(_, x, y, tw) in &rows {
        cv.fill(x - 1.0, y - 1.0, x + tw + 1.0, y + 8.0, 0x9050_5050);
    }
    for (l, x, y, _) in rows {
        g.font.draw_fmt(cv, &mut g.atlas, l, x, y, 0xFFE0_E0E0, false, false);
    }
    cv.xf = old;
}

/// 三色准星（`DebugCrosshairRenderer`）：红 X、绿 Y、蓝 Z，从屏幕中间指向各轴的正方向，黑边。
pub fn crosshair(cv: &mut Canvas, size: (f32, f32), scale: u32, y_rot: f32, x_rot: f32, fov: f32) {
    let s = 0.01 * scale as f32;
    let m = Mat4::from_translation(Vec3::NEG_Z) * Mat4::from_rotation_x(x_rot.to_radians()) * Mat4::from_rotation_y(y_rot.to_radians()) * Mat4::from_scale(Vec3::new(-s, s, -s));
    let (cx, cy) = (size.0 / 2.0, size.1 / 2.0);
    let focal = cy / (fov.to_radians() / 2.0).tan();
    let project = |p: Vec3| {
        let v = m.transform_point3(p);
        (cx - v.x * focal / v.z, cy + v.y * focal / v.z)
    };
    // 远的先画
    let mut axes = [(Vec3::X, 0xFFFF_0000), (Vec3::Y, 0xFF00_FF00), (Vec3::Z, 0xFF7F_7FFF)];
    axes.sort_by(|a, b| m.transform_point3(a.0).z.total_cmp(&m.transform_point3(b.0).z));
    for (half, black) in [(2.0, true), (1.0, false)] {
        let half = half / scale as f32;
        for (axis, color) in axes {
            let (a, b) = (project(Vec3::ZERO), project(axis));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy);
            // 正对着看的那根缩成一个点
            let (ux, uy) = if len > 1e-3 { (dx / len, dy / len) } else { (1.0, 0.0) };
            let (nx, ny) = (-uy * half, ux * half);
            let end = if len > 1e-3 { b } else { (a.0 + half, a.1) };
            cv.poly([(a.0 + nx, a.1 + ny), (end.0 + nx, end.1 + ny), (end.0 - nx, end.1 - ny), (a.0 - nx, a.1 - ny)], if black { 0xFF00_0000 } else { color });
        }
    }
}

/// 字节数。原版写的是 Java 堆；我们没有堆，写进程的：在用的内存、整台机器的内存、向系统要的。
#[derive(Clone, Copy, Default)]
pub struct Memory {
    pub used: u64,
    pub max: u64,
    pub total: u64,
    /// 每秒多要多少。
    pub rate: i64,
}

/// 隔半秒量一次内存和收发条数。
#[derive(Default)]
pub struct Meter {
    at: Option<Instant>,
    memory: Memory,
    messages: [u64; 2],
    traffic: [f32; 2],
}

impl Meter {
    /// `messages` 是连上以来发、收了多少条。
    pub fn read(&mut self, now: Instant, messages: [u64; 2]) -> (Memory, [f32; 2]) {
        let past = self.at.map(|t| now.duration_since(t));
        if past.is_none_or(|p| p >= Duration::from_millis(500)) {
            let mut m = measure();
            if let Some(p) = past {
                // 还了内存的这一段不算，照旧写上一次的（原版在垃圾回收过的那一段也这样）
                m.rate = rate(self.memory, m.used, p);
                // 换了连接会变小
                self.traffic = [0, 1].map(|i| messages[i].saturating_sub(self.messages[i]) as f32 / p.as_secs_f32());
            }
            (self.at, self.memory, self.messages) = (Some(now), m, messages);
        }
        (self.memory, self.traffic)
    }
}

fn rate(last: Memory, used: u64, past: Duration) -> i64 {
    used.checked_sub(last.used).map_or(last.rate, |more| (more as f64 / past.as_secs_f64()) as i64)
}

#[cfg(windows)]
fn measure() -> Memory {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut p = PROCESS_MEMORY_COUNTERS { cb: size, ..Default::default() };
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: 两个结构都在栈上，大小按各自的字段填好了
    unsafe {
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut p, size);
        GlobalMemoryStatusEx(&mut m);
    }
    Memory { used: p.WorkingSetSize as u64, max: m.ullTotalPhys, total: p.PagefileUsage as u64, rate: 0 }
}

#[cfg(not(windows))]
fn measure() -> Memory {
    Memory::default()
}

/// 几个线程、什么处理器。
fn cpu() -> &'static str {
    static NAME: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let n = std::thread::available_parallelism().map_or(0, |n| n.get());
        format!("{n}x {}", brand().split_whitespace().collect::<Vec<_>>().join(" "))
    });
    &NAME
}

#[cfg(target_arch = "x86_64")]
fn brand() -> String {
    use std::arch::x86_64::__cpuid;
    if __cpuid(0x8000_0000).eax < 0x8000_0004 {
        return "<unknown>".into();
    }
    let bytes: Vec<u8> = (0x8000_0002..=0x8000_0004u32).map(|i| __cpuid(i)).flat_map(|r| [r.eax, r.ebx, r.ecx, r.edx]).flat_map(u32::to_le_bytes).take_while(|b| *b != 0).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(not(target_arch = "x86_64"))]
fn brand() -> String {
    "<unknown>".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts<'static> {
        Facts {
            fps: 143.9,
            limit: None,
            present_mode: "mailbox",
            refresh: 144,
            gpu_ms: 2.0,
            window: (1920, 1080),
            density: 1.5,
            gpu: "Card",
            gpu_vendor: "Vendor",
            gpu_type: " (dGPU)",
            driver: "1.2",
            memory: Memory { used: 512 << 20, max: 2048 << 20, total: 1024 << 20, rate: 7 << 20 },
            tick_ms: Some(3.21),
            tick_target: 50.0,
            sprinting: false,
            frozen: false,
            stepping: false,
            traffic: [20.0, 31.0],
            pos: DVec3::new(-0.5, 70.0, 530.25),
            speed: 0.1,
            y_rot: 450.0,
            x_rot: 12.34,
            forced: 0,
            clouds: "fancy-clouds ",
            filtering: "None",
            day: 3,
            biome: Some("minecraft:plains".into()),
            light: (15, 7),
            raw_light: 15,
            block: None,
            fluid: None,
        }
    }

    // debug-overlay / 按 F3 / 默认的几行
    #[test]
    fn default_lines() {
        let mut e = Entries::load(None);
        assert!(!e.any(), "没按 F3 什么也没有");
        e.overlay = true;
        let [left, right] = sides(&e, &facts(), "F3+F6");
        let version = format!("Minecraft 26.3 (rust-mc {}/rust-mc)", env!("CARGO_PKG_VERSION"));
        assert_eq!(
            left,
            [
                "143 fps T: inf (mailbox) @144Hz",
                "",
                "fancy-clouds B: 2",
                "Filtering: None",
                "",
                "Mem: 25% 512/2048MiB",
                "Allocation rate: 007MiB/s",
                "Allocated: 50% 1024MiB",
                "",
                "XYZ: -0.500 / 70.00000 / 530.250",
                "Block: -1 70 530",
                "Chunk: -1 4 33 [31 1 in r.-1.1.mca]",
                "Facing: west (Towards negative X) (90.0 / 12.3)",
                "minecraft:overworld FC: 0",
                "Section-relative: 15 06 02",
                "",
                "",
                "To edit: press [F3+F6]",
            ]
        );
        let cpu = format!("CPU: {}", cpu());
        assert_eq!(
            right,
            [
                version.as_str(),
                "",
                "Terrain Rendering: multidrawindirect",
                "Integrated server @ 3.2/50.0 ms, 20 tx, 31 rx",
                "",
                &cpu,
                "Display: 1920x1080 (Vendor)",
                "Window: 1280x720 (1.50x pixel density)",
                "Card (dGPU)",
                "Vulkan 1.2",
                "",
            ]
        );
    }

    // debug-overlay / 按 F3 / 朝向
    #[test]
    fn facing() {
        for (y, want) in [(0.0, "south (Towards positive Z) (0.0"), (90.0, "west (Towards negative X) (90.0"), (180.0, "north (Towards negative Z) (-180.0"), (-90.0, "east (Towards positive X) (-90.0"), (-44.0, "south")] {
            let mut s = Sheet::default();
            s.entry("player_position", &Facts { y_rot: y, ..facts() });
            assert!(s.groups[0].1[3].starts_with(&format!("Facing: {want}")), "{y}：{}", s.groups[0].1[3]);
        }
    }

    // debug-overlay / 看着的方块 / 属性
    #[test]
    fn targeted_block() {
        let id = reg().default_of("oak_stairs").expect("有橡木楼梯");
        let l = state_lines("Targeted Block", IVec3::new(1, -2, 3), "minecraft:oak_stairs", Some(id));
        assert_eq!(l[..2], ["§nTargeted Block: 1, -2, 3", "minecraft:oak_stairs"]);
        assert_eq!(l.len(), 2 + reg().block(id).props.len());
        assert!(l.iter().any(|l| l == "waterlogged: §cfalse"), "{l:?}");
    }

    // 补充：还了内存以后不写负的
    #[test]
    fn allocation_rate_is_never_negative() {
        let last = Memory { used: 100 << 20, rate: 7 << 20, ..Memory::default() };
        assert_eq!(rate(last, 110 << 20, Duration::from_millis(500)), 20 << 20, "半秒多要 10 MiB");
        assert_eq!(rate(last, 100 << 20, Duration::from_millis(500)), 0);
        assert_eq!(rate(last, 60 << 20, Duration::from_millis(500)), 7 << 20, "还了内存，写上一次的");
    }

    // § 码换颜色、加下划线，不画出来也不占宽
    #[test]
    fn codes_are_not_drawn() {
        let mut g = Gui::new(None, None, "en_us");
        g.size = (320.0, 240.0);
        let mut drawn = |l: &str| {
            let mut cv = Canvas::new(1.0, g.atlas.white);
            draw(&mut g, &mut cv, &[vec![], vec![l.into()]], -1);
            (cv.verts.iter().map(|v| v.pos).collect::<Vec<_>>(), cv.verts.iter().map(|v| v.color).collect::<Vec<_>>())
        };
        let (plain, red, line) = (drawn("false"), drawn("§cfalse"), drawn("§nfalse"));
        assert!(!plain.0.is_empty(), "前提：画出了字");
        assert_eq!(red.0, plain.0, "位置和宽都一样");
        assert_ne!(red.1, plain.1, "颜色换了");
        assert!(line.0.len() > plain.0.len() && line.0[..6] == plain.0[..6], "多一条下划线，底一样宽");
    }

    // debug-overlay / 选哪些项 / 存起来
    #[test]
    fn statuses_are_saved() {
        let dir = std::env::temp_dir().join(format!("rmc-test-{}-f3", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("debug-profile.json");
        let mut e = Entries::load(Some(file.clone()));
        assert!(!file.exists(), "没改过不写文件");
        assert!(e.uses(Profile::Default));
        e.set("biome", Status::Always);
        assert!(!e.uses(Profile::Default) && e.on("biome") && !e.on("fps"), "常显的不用按 F3");
        let mut e = Entries::load(Some(file.clone()));
        assert_eq!((e.status("biome"), e.status("fps"), e.status("light_levels")), (Status::Always, Status::Overlay, Status::Never));
        e.choose(Profile::Performance);
        let e = Entries::load(Some(file.clone()));
        assert!(e.uses(Profile::Performance) && e.on("fps") && !e.on("memory"));
        std::fs::write(&file, "{").unwrap();
        assert!(Entries::load(Some(file)).uses(Profile::Default), "读不懂的用默认的");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
