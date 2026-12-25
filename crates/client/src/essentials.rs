//! FTB Essentials 的指令（聊天框里打 /xxx）。数值照整合包里的 ftbessentials.snbt：
//! 家最多 1 个、/back 记 10 步冷却 30 秒、/home /spawn /warp 冷却 10 秒、/rtp 500～25000 格冷却 600 秒。
//! 只做单人能用的；/tpa、/mute、/nick、/near、/invsee、/kickme 这些要等联机。

use crate::gui::chat::{AQUA, GOLD, RED, WHITE};
use crate::inventory::Stack;
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use sim::player::GameMode;
use std::time::Instant;

/// 一个能回去的地方。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Spot {
    pub name: String,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Kit {
    pub name: String,
    pub items: Vec<crate::save::Item>,
    /// 秒；-1 = 只能领一次。
    pub cooldown: i64,
    pub auto: bool,
}

/// 存在世界里的：家、路径点、/back 的记录、开关、套件。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Ess {
    pub homes: Vec<Spot>,
    pub warps: Vec<Spot>,
    pub back: Vec<Spot>,
    pub god: bool,
    pub fly: bool,
    /// /speed 的百分比。
    pub speed: i32,
    pub kits: Vec<Kit>,
    /// 套件上次领的时间（Unix 秒，FTB 也是按现实时间算）。
    pub taken: Vec<(String, u64)>,
    /// 各种传送上次用的时候（back、home、spawn、rtp、warp）。不存。
    #[serde(skip)]
    last: [Option<Instant>; 5],
}

impl Ess {
    pub fn is_empty(&self) -> bool {
        let mut a = self.clone();
        a.last = Default::default();
        a == Ess::default()
    }
}

const BACK: usize = 0;
const HOME: usize = 1;
const SPAWN: usize = 2;
const RTP: usize = 3;
const WARP: usize = 4;
/// 冷却（秒）。
const COOL: [u64; 5] = [30, 10, 10, 600, 10];
const HOMES: usize = 1;
const BACKS: usize = 10;

pub const COMMANDS: &[&str] = &[
    "anvil", "back", "crafting", "delhome", "delwarp", "enderchest", "extinguish", "feed", "fly", "god", "hat", "heal", "help", "home", "jump", "kit", "listhomes", "listwarps", "playerspawn", "rtp", "sethome", "setwarp", "spawn", "speed", "stonecutter", "trashcan", "warp",
];

const KIT: &[&str] = &["create_from_player_inv", "create_from_player_hotbar", "delete", "give", "list", "show", "cooldown", "set_autogrant"];

/// 补全候选：before = 已经打完的前几个词（不带 /）。
pub fn hints(before: &str, ess: &Ess) -> Vec<String> {
    let words: Vec<&str> = before.split_whitespace().collect();
    let names = |v: &[Spot]| v.iter().map(|s| s.name.clone()).collect();
    match words.as_slice() {
        [] => COMMANDS.iter().map(|s| s.to_string()).collect(),
        ["home" | "delhome" | "sethome"] => names(&ess.homes),
        ["warp" | "delwarp"] => names(&ess.warps),
        ["kit"] => KIT.iter().map(|s| s.to_string()).collect(),
        ["kit", "give" | "delete" | "show" | "cooldown" | "set_autogrant"] => ess.kits.iter().map(|k| k.name.clone()).collect(),
        _ => Vec::new(),
    }
}

/// FTB Library 的 TimeUtils.prettyTimeString。
fn pretty(mut s: u64) -> String {
    let mut out = Vec::new();
    for (n, u) in [(86400, "d"), (3600, "h"), (60, "m")] {
        if s >= n {
            out.push(format!("{}{u}", s / n));
            s %= n;
        }
    }
    if s > 0 || out.is_empty() {
        out.push(format!("{s}s"));
    }
    out.join(" ")
}

/// "10" / "10s" / "5m" / "2h" / "1d" / "1w" → 秒（DurationInfo）。
fn seconds(s: &str) -> Option<i64> {
    let (n, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len()));
    let n: i64 = n.parse().ok()?;
    Some(n * match unit {
        "" | "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86400,
        "w" => 604800,
        _ => return None,
    })
}

/// /heal
pub fn heal(p: &mut sim::player::Player) {
    p.vitals.health = p.vitals.max_health();
    (p.vitals.food, p.vitals.saturation) = (20, 20.0);
    p.vitals.fire = 0;
    p.vitals.effects.clear();
}

impl crate::App {
    fn chat(&mut self, text: impl Into<String>, color: u32) {
        let now = self.camera.game.ticks;
        if let Some(g) = self.gui.as_mut() {
            g.chat.add(text, color, now);
        }
    }

    fn tr_ftb(&self, key: &str, args: &[&str]) -> String {
        crate::commands::fill(self.gui.as_ref().map_or(key.to_string(), |g| g.tr(key)), args)
    }

    fn ftb(&mut self, key: &str, args: &[&str], color: u32) {
        let s = self.tr_ftb(key, args);
        self.chat(s, color);
    }

    /// 快捷栏上面的一行（displayClientMessage(…, true)）。
    fn overlay(&mut self, key: &str) {
        let s = self.tr_ftb(key, &[]);
        if let Some(g) = self.gui.as_mut() {
            g.message = (s, 60);
        }
    }

    fn here(&self) -> Spot {
        let p = &self.camera.game.player;
        Spot { name: String::new(), pos: p.pos.to_array(), yaw: p.y_rot, pitch: p.x_rot }
    }

    /// 记一步 /back（FTBEPlayerData.addTeleportHistory）。
    pub fn remember_back(&mut self) {
        let s = self.here();
        let b = &mut self.camera.game.ess.back;
        b.push(s);
        if b.len() > BACKS {
            b.remove(0);
        }
    }

    /// WarmupCooldownTeleporter.teleport（预热 0 秒）。to = None：落在地面上。
    fn travel(&mut self, kind: usize, x: f64, y: Option<f64>, z: f64, look: Option<(f32, f32)>) -> bool {
        if let Some(t) = self.camera.game.ess.last[kind] {
            let left = COOL[kind].saturating_sub(t.elapsed().as_secs());
            if left > 0 && self.camera.game.player.mode != GameMode::Creative {
                let s = pretty(left);
                self.ftb("ftbessentials.teleport.on_cooldown", &[&s], WHITE);
                return false;
            }
        }
        self.camera.game.ess.last[kind] = Some(Instant::now());
        if kind == BACK {
            self.camera.game.ess.back.pop();
        } else {
            self.remember_back();
        }
        self.camera.game.teleport(x, y, z);
        if let Some((yaw, pitch)) = look {
            let p = &mut self.camera.game.player;
            (p.y_rot, p.x_rot) = (yaw, pitch);
        }
        true
    }

    fn go_spot(&mut self, kind: usize, s: &Spot) -> bool {
        self.travel(kind, s.pos[0], Some(s.pos[1]), s.pos[2], Some((s.yaw, s.pitch)))
    }

    fn list(&mut self, title: &str, v: Vec<Spot>) {
        self.chat(title, GOLD);
        self.chat("---", GOLD);
        if v.is_empty() {
            self.ftb("ftbessentials.none", &[], GRAY_LIST);
        }
        let at = self.camera.game.player.pos;
        for s in v {
            let d = ((s.pos[0] - at.x).powi(2) + (s.pos[2] - at.z).powi(2)).sqrt() as i64;
            let line = self.tr_ftb("ftbessentials.home.show_home", &[&s.name, &format!("{d}m")]);
            self.chat(line, AQUA);
        }
    }

    /// 打开一个随身的界面（工作台、切石机、铁砧、末影箱、垃圾桶）。
    fn open_here(&mut self, m: sim::uses::Menu, block: &str, label: Option<String>) {
        let Some(g) = self.gui.as_mut() else { return };
        let Some(id) = world::id_of(block) else { return };
        let mut s = crate::gui::screen::Screen::block(m, id, &self.camera.game.lv, g.size, &self.options.recipe_book);
        if let Some(l) = label {
            s.trash(l);
        }
        g.screen = Some(s);
        self.camera.release_all();
        self.set_grab(false);
        self.center_mouse();
        self.update_cursor();
    }

    /// 发出去一句话：/ 开头的是指令。
    pub fn say_line(&mut self, line: &str) {
        let Some(cmd) = line.strip_prefix('/') else {
            let you = if self.options.language.starts_with("zh") { "你" } else { "Player" };
            self.chat(format!("<{you}> {line}"), WHITE);
            return;
        };
        // 模组指令、/help、/heal、不认识的、死着的时候，都在 commands.rs 里办完；剩下的写死的指令接着往下走
        let gui = self.gui.as_ref();
        let tr = |key: &str, args: &[String]| crate::commands::fill(gui.map_or(key.to_string(), |g| g.tr(key)), args);
        if let crate::commands::Reply::Lines(lines) = crate::commands::say(line, &mut self.camera, &mut crate::WorldEdit(&mut self.streamer, &self.lod), &tr) {
            lines.into_iter().for_each(|(s, color)| self.chat(s, color));
            return;
        }
        let words: Vec<&str> = cmd.split_whitespace().collect();
        let Some((&name, args)) = words.split_first() else { return };
        let rest = args.join(" ");
        let named = |d: &str| if rest.is_empty() { d.to_string() } else { rest.clone() };
        match name {
            // ---------- 传送 ----------
            "back" => match self.camera.game.ess.back.last().cloned() {
                None => self.ftb("ftbessentials.teleport.history_empty", &[], RED),
                Some(s) => _ = self.go_spot(BACK, &s),
            },
            "spawn" => _ = self.travel(SPAWN, 0.5, None, 0.5, None),
            "playerspawn" => match self.camera.game.spawn {
                Some((p, yaw)) => _ = self.travel(SPAWN, p.x as f64 + 0.5, Some(p.y as f64 + 0.6), p.z as f64 + 0.5, Some((yaw, 0.0))),
                None => _ = self.travel(SPAWN, 0.5, None, 0.5, None),
            },
            "home" => {
                let n = named("home");
                match self.camera.game.ess.homes.iter().find(|h| h.name == n).cloned() {
                    Some(h) => _ = self.go_spot(HOME, &h),
                    None => self.ftb("ftbessentials.home.not_found", &[], WHITE),
                }
            }
            "sethome" => {
                let n = named("home");
                let mut s = self.here();
                s.name = n.clone();
                let homes = &mut self.camera.game.ess.homes;
                match homes.iter().position(|h| h.name == n) {
                    Some(i) => homes[i] = s,
                    None if homes.len() >= HOMES => return self.ftb("ftbessentials.home.too_many", &[], WHITE),
                    None => homes.push(s),
                }
                self.ftb("ftbessentials.home.set", &[], WHITE);
            }
            "delhome" => {
                let n = named("home");
                let homes = &mut self.camera.game.ess.homes;
                let before = homes.len();
                homes.retain(|h| h.name != n);
                let key = if homes.len() < before { "ftbessentials.home.deleted" } else { "ftbessentials.home.not_found" };
                self.ftb(key, &[], WHITE);
            }
            "listhomes" => {
                let you = if self.options.language.starts_with("zh") { "你" } else { "Player" };
                let t = self.tr_ftb("ftbessentials.home.for_player", &[you]);
                let v = self.camera.game.ess.homes.clone();
                self.list(&t, v);
            }
            "warp" | "setwarp" | "delwarp" if rest.is_empty() => self.chat(self.tr_ftb("command.unknown.argument", &[]), RED),
            "warp" => match self.camera.game.ess.warps.iter().find(|h| h.name == rest).cloned() {
                Some(h) => _ = self.go_spot(WARP, &h),
                None => self.ftb("ftbessentials.warp.not_found", &[], WHITE),
            },
            "setwarp" => {
                let mut s = self.here();
                s.name = rest.clone();
                let warps = &mut self.camera.game.ess.warps;
                warps.retain(|w| w.name != rest);
                warps.push(s);
                self.ftb("ftbessentials.warp.set", &[], WHITE);
            }
            "delwarp" => {
                let warps = &mut self.camera.game.ess.warps;
                let before = warps.len();
                warps.retain(|w| w.name != rest);
                let key = if warps.len() < before { "ftbessentials.warp.deleted" } else { "ftbessentials.warp.not_found" };
                self.ftb(key, &[], WHITE);
            }
            "listwarps" => {
                let v = self.camera.game.ess.warps.clone();
                self.list("Warps", v);
            }
            "rtp" => {
                // 500～25000 格外随便一处，落在地面上（下面是水就找最近的陆地，见 Controller.teleport）
                if let Some(t) = self.camera.game.ess.last[RTP]
                    && t.elapsed().as_secs() < COOL[RTP]
                    && self.camera.game.player.mode != GameMode::Creative
                {
                    let s = pretty(COOL[RTP] - t.elapsed().as_secs());
                    return self.ftb("ftbessentials.teleport.on_cooldown", &[&s], WHITE);
                }
                self.ftb("ftbessentials.rtp.looking", &[], WHITE);
                let (a, b) = (roll() as f64, roll() as f64);
                let dist = 500.0 + a * (25000.0 - 500.0);
                let angle = b * std::f64::consts::TAU;
                let p = self.camera.game.player.pos;
                let (x, z) = ((p.x + angle.cos() * dist).floor(), (p.z + angle.sin() * dist).floor());
                if self.travel(RTP, x + 0.5, None, z + 0.5, None) {
                    let at = format!(" @ [x {}, z {}]", x as i64, z as i64);
                    self.ftb("ftbessentials.rtp.found", &["1", &at], WHITE);
                }
            }
            "jump" => {
                // 看着的方块上面第一处站得下的地方
                let w = crate::WorldView(&self.streamer);
                let p = &self.camera.game.player;
                let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
                let range = (self.options.render_distance as f64 * 16.0).max(64.0);
                let Some(h) = sim::collide::pick_block(&w, eye, p.look_vector().as_dvec3(), range) else {
                    let s = self.tr_ftb("ftbessentials.kit.not_looking_at_block", &[]);
                    return self.ftb("ftbessentials.jump.failed", &[&s], RED);
                };
                let empty = |q: IVec3| sim::collide::solid_boxes(sim::Blocks::block(&w, q.x, q.y, q.z)).is_empty();
                let mut q = h.pos + IVec3::Y;
                while !(empty(q + IVec3::Y) && empty(q + IVec3::Y * 2)) && q.y < sim::Blocks::height(&w).end() {
                    q.y += 2;
                }
                drop(w);
                self.remember_back();
                self.camera.game.teleport(q.x as f64 + 0.5, Some(q.y as f64), q.z as f64 + 0.5);
            }
            // ---------- 作弊 ----------
            "feed" => {
                let v = &mut self.camera.game.player.vitals;
                (v.food, v.saturation) = (20, 20.0);
            }
            "extinguish" => self.camera.game.player.vitals.fire = 0,
            "fly" => {
                let e = &mut self.camera.game.ess;
                e.fly = !e.fly;
                let on = e.fly;
                let p = &mut self.camera.game.player;
                if !on && p.mode == GameMode::Survival {
                    p.flying = false;
                }
                self.overlay(if on { "ftbessentials.flight.enabled" } else { "ftbessentials.flight.disabled" });
            }
            "god" => {
                let e = &mut self.camera.game.ess;
                e.god = !e.god;
                let on = e.god;
                self.overlay(if on { "ftbessentials.god_mode.enabled" } else { "ftbessentials.god_mode.disabled" });
            }
            "speed" => {
                if let Some(n) = args.first().and_then(|s| s.parse::<i32>().ok()) {
                    self.camera.game.ess.speed = n.clamp(-100, 2000);
                }
                let you = if self.options.language.starts_with("zh") { "你" } else { "Player" };
                match self.camera.game.ess.speed {
                    0 => self.ftb("ftbessentials.speed_boost.none", &[you], WHITE),
                    n => self.ftb("ftbessentials.speed_boost", &[you, "minecraft:generic.movement_speed", &n.to_string()], WHITE),
                }
            }
            "hat" => {
                // 头上那格和手上的对调
                let inv = &mut self.camera.game.inv;
                let k = inv.selected;
                std::mem::swap(&mut inv.items[k], &mut inv.armor[3]);
            }
            // ---------- 随身界面 ----------
            "crafting" => self.open_here(sim::uses::Menu::Craft(crate::essentials::HERE), "crafting_table", None),
            "stonecutter" => self.open_here(sim::uses::Menu::Cutter(HERE), "stonecutter", None),
            "anvil" => self.open_here(sim::uses::Menu::Anvil(HERE), "anvil", None),
            "enderchest" => self.open_here(sim::uses::Menu::Ender(HERE), "ender_chest", None),
            "trashcan" => {
                let t = self.tr_ftb("sidebar_button.ftbessentials.trash_can", &[]);
                self.open_here(sim::uses::Menu::Chest(HERE, None), "chest", Some(t));
            }
            "kit" => self.kit(args),
            _ => {}
        }
    }

    /// 进世界时发自动发放、还没领过的套件（FTB 在玩家登录时发）。
    pub fn grant_kits(&mut self) {
        let due: Vec<String> = self.camera.game.ess.kits.iter().filter(|k| k.auto && !self.camera.game.ess.taken.iter().any(|t| t.0 == k.name)).map(|k| k.name.clone()).collect();
        for n in due {
            self.kit(&["give", &n]);
        }
    }

    fn kit(&mut self, args: &[&str]) {
        let sub = args.first().copied().unwrap_or("");
        let name = args.get(1).map(|s| s.to_string()).unwrap_or_default();
        let find = |e: &Ess| e.kits.iter().position(|k| k.name == name);
        match sub {
            "create_from_player_inv" | "create_from_player_hotbar" if !name.is_empty() => {
                if find(&self.camera.game.ess).is_some() {
                    return self.ftb("ftbessentials.kit.already_exists", &[&name], RED);
                }
                let inv = &self.camera.game.inv;
                let n = if sub.ends_with("hotbar") { 9 } else { 36 };
                let items: Vec<_> = inv.items[..n].iter().filter_map(|&s| crate::save::pack(s)).collect();
                if items.is_empty() {
                    return self.ftb("ftbessentials.kit.no_items", &[], RED);
                }
                let cooldown = args.get(2).and_then(|s| seconds(s)).unwrap_or(0);
                self.camera.game.ess.kits.push(Kit { name: name.clone(), items, cooldown, auto: false });
                self.ftb("ftbessentials.kit.created", &[&name], WHITE);
            }
            "delete" => match find(&self.camera.game.ess) {
                Some(i) => {
                    self.camera.game.ess.kits.remove(i);
                    self.ftb("ftbessentials.kit.deleted", &[&name], WHITE);
                }
                None => self.ftb("ftbessentials.kit.no_such_kit", &[&name], RED),
            },
            "list" => {
                let n = self.camera.game.ess.kits.len().to_string();
                self.ftb("ftbessentials.kit.count", &[&n], GOLD);
                let names: Vec<String> = self.camera.game.ess.kits.iter().map(|k| k.name.clone()).collect();
                for k in names {
                    self.chat(format!("• {k}"), AQUA);
                }
            }
            "show" => {
                let Some(i) = find(&self.camera.game.ess) else { return self.ftb("ftbessentials.kit.no_such_kit", &[&name], RED) };
                let k = self.camera.game.ess.kits[i].clone();
                self.ftb("ftbessentials.kit_name", &[&k.name], GOLD);
                match k.cooldown {
                    -1 => self.ftb("ftbessentials.kit.one_time", &[], WHITE),
                    0 => self.ftb("ftbessentials.kit.cooldown.none", &[], WHITE),
                    c => self.ftb("ftbessentials.kit.cooldown", &[&pretty(c as u64)], WHITE),
                }
                if k.auto {
                    self.ftb("ftbessentials.kit.autogranted", &[], WHITE);
                }
                self.ftb("ftbessentials.kit.items", &[], WHITE);
                for it in &k.items {
                    let Some(s) = crate::save::unpack(&Some(it.clone())) else { continue };
                    let n = self.gui.as_ref().map_or(s.name().to_string(), |g| g.item_name(s.id));
                    self.chat(format!("• {} x {n}", s.count), AQUA);
                }
            }
            "cooldown" => {
                let Some(i) = find(&self.camera.game.ess) else { return self.ftb("ftbessentials.kit.no_such_kit", &[&name], RED) };
                let Some(c) = args.get(2).and_then(|s| if *s == "-1" { Some(-1) } else { seconds(s) }) else {
                    return self.ftb("ftbessentials.duration.expected_format", &[], RED);
                };
                self.camera.game.ess.kits[i].cooldown = c;
                self.ftb("ftbessentials.kit.cooldown_modified", &[&name, &c.to_string()], WHITE);
            }
            "set_autogrant" => {
                let Some(i) = find(&self.camera.game.ess) else { return self.ftb("ftbessentials.kit.no_such_kit", &[&name], RED) };
                let on = args.get(2).is_none_or(|s| *s == "true");
                self.camera.game.ess.kits[i].auto = on;
                self.ftb("ftbessentials.kit.autogrant_modified", &[&name, &on.to_string()], WHITE);
            }
            "give" => {
                // /kit give [@s] <名字>
                let name = args.iter().skip(1).find(|s| !s.starts_with('@')).map(|s| s.to_string()).unwrap_or_default();
                let Some(i) = self.camera.game.ess.kits.iter().position(|k| k.name == name) else {
                    return self.ftb("ftbessentials.kit.no_such_kit", &[&name], RED);
                };
                let k = self.camera.game.ess.kits[i].clone();
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                if let Some(&(_, t)) = self.camera.game.ess.taken.iter().find(|t| t.0 == name) {
                    if k.cooldown == -1 {
                        return self.ftb("ftbessentials.kit.one_time_only", &[&name, "你"], RED);
                    }
                    let left = (t + k.cooldown as u64).saturating_sub(now);
                    if left > 0 {
                        return self.ftb("ftbessentials.kit.on_cooldown", &[&name, &pretty(left)], RED);
                    }
                }
                let stacks: Vec<Stack> = k.items.iter().filter_map(|it| crate::save::unpack(&Some(it.clone()))).collect();
                let free = self.camera.game.inv.items.iter().filter(|s| s.is_none()).count();
                if free < stacks.len() {
                    return self.ftb("ftbessentials.kit.not_enough_space", &[], RED);
                }
                for s in stacks {
                    self.camera.game.inv.add(s, false);
                }
                self.camera.game.ess.taken.retain(|t| t.0 != name);
                self.camera.game.ess.taken.push((name.clone(), now));
                self.ftb("ftbessentials.kit.gave_to_players", &[&name, "你"], WHITE);
            }
            _ => {
                let s = self.tr_ftb("command.unknown.argument", &[]);
                self.chat(s, RED);
            }
        }
    }
}

/// 随身界面用的位置（不是真方块：不检查距离，关掉时东西不往方块里存）。
pub const HERE: IVec3 = IVec3::new(i32::MIN, i32::MIN, i32::MIN);

const GRAY_LIST: u32 = crate::gui::chat::GRAY;

/// /rtp 用的骰子（0..1）：xorshift，和原来借用的 InControl 那个一样，换成自己的一路。
fn roll() -> f32 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEED: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let mut x = SEED.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    (x >> 40) as f32 / (1u64 << 24) as f32
}
