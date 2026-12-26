//! FTB Essentials 的指令（聊天框里打 /xxx）在权威一侧执行（openspec 变更 game-tick D3，原来在 `client` 的 `essentials.rs`）。
//! 数值照整合包里的 ftbessentials.snbt：家最多 1 个、/back 记 10 步冷却 30 秒、/home /spawn /warp 冷却 10 秒、
//! /rtp 500～25000 格冷却 600 秒。只做单人能用的；/tpa、/mute、/nick、/near、/invsee、/kickme 这些要等联机。

use crate::command::{AQUA, GOLD, GRAY, Lines, RED, Tr, WHITE};
use crate::menu::HERE;
use crate::stored::{Ess, Kit, Spot};
use crate::{Game, Out};
use crate::access::EditWorld;
use glam::{DVec3, IVec3};
use sim::item::Stack;
use sim::player::GameMode;
use std::time::Instant;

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
    "anvil", "back", "crafting", "delhome", "delwarp", "enderchest", "extinguish", "feed", "fly", "god", "hat", "heal", "home", "jump", "kit", "listhomes", "listwarps", "playerspawn", "rtp", "sethome", "setwarp", "spawn", "speed", "stonecutter", "trashcan", "warp",
];

/// FTB Library 的 TimeUtils.prettyTimeString。
pub fn pretty(mut s: u64) -> String {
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
pub fn seconds(s: &str) -> Option<i64> {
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

/// /heal
pub fn heal(p: &mut sim::player::Player) {
    p.vitals.health = p.vitals.max_health();
    (p.vitals.food, p.vitals.saturation) = (20, 20.0);
    p.vitals.fire = 0;
    p.vitals.effects.clear();
}

/// 一行指令执行中：攒要说的话。
struct Run<'a, 'b> {
    g: &'a mut Game,
    tr: Tr<'b>,
    lines: Lines,
}

impl Run<'_, '_> {
    fn chat(&mut self, text: impl Into<String>, color: u32) {
        self.lines.push((text.into(), color));
    }

    fn tr_ftb(&self, key: &str, args: &[&str]) -> String {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        (self.tr)(key, &args)
    }

    fn ftb(&mut self, key: &str, args: &[&str], color: u32) {
        let s = self.tr_ftb(key, args);
        self.chat(s, color);
    }

    /// 快捷栏上面的一行（displayClientMessage(…, true)）。
    fn overlay(&mut self, key: &'static str) {
        self.g.out.push(Out::Say(key, Vec::new()));
    }

    fn you(&self) -> &'static str {
        if self.g.client.language.starts_with("zh") { "你" } else { "Player" }
    }

    /// 去世界出生点；没有世界出生点的去原点，落在地面上。
    fn to_world_spawn(&mut self) -> bool {
        let (at, y) = (self.g.home(), self.g.world_spawn.map(|p| p.y as f64));
        self.travel(SPAWN, at.x, y, at.z, None)
    }

    /// WarmupCooldownTeleporter.teleport（预热 0 秒）。to = None：落在地面上。
    fn travel(&mut self, kind: usize, x: f64, y: Option<f64>, z: f64, look: Option<(f32, f32)>) -> bool {
        if let Some(t) = self.g.ess.last[kind] {
            let left = COOL[kind].saturating_sub(t.elapsed().as_secs());
            if left > 0 && self.g.player.mode != GameMode::Creative {
                let s = pretty(left);
                self.ftb("ftbessentials.teleport.on_cooldown", &[&s], WHITE);
                return false;
            }
        }
        self.g.ess.last[kind] = Some(Instant::now());
        if kind == BACK {
            self.g.ess.back.pop();
        } else {
            self.g.remember_back();
        }
        self.g.teleport(x, y, z);
        if let Some((yaw, pitch)) = look {
            let p = &mut self.g.player;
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
            self.ftb("ftbessentials.none", &[], GRAY);
        }
        let at = self.g.player.pos;
        for s in v {
            let d = ((s.pos[0] - at.x).powi(2) + (s.pos[2] - at.z).powi(2)).sqrt() as i64;
            let line = self.tr_ftb("ftbessentials.home.show_home", &[&s.name, &format!("{d}m")]);
            self.chat(line, AQUA);
        }
    }

    /// 打开一个随身的界面（工作台、切石机、铁砧、末影箱、垃圾桶）：容器在这边开好，通知界面打开。
    fn open_here(&mut self, m: sim::uses::Menu, block: &str, label: Option<String>, w: &mut impl EditWorld) {
        let Some(id) = world::id_of(block) else { return };
        self.g.open_menu(m, id, w);
        self.g.out.push(Out::Open { menu: m, state: id, label });
    }

    fn run(&mut self, cmd: &str, w: &mut impl EditWorld) {
        let words: Vec<&str> = cmd.split_whitespace().collect();
        let Some((&name, args)) = words.split_first() else { return };
        let rest = args.join(" ");
        let named = |d: &str| if rest.is_empty() { d.to_string() } else { rest.clone() };
        match name {
            "heal" => heal(&mut self.g.player),
            // ---------- 传送 ----------
            "back" => match self.g.ess.back.last().cloned() {
                None => self.ftb("ftbessentials.teleport.history_empty", &[], RED),
                Some(s) => _ = self.go_spot(BACK, &s),
            },
            "spawn" => _ = self.to_world_spawn(),
            "playerspawn" => match self.g.spawn {
                Some((p, yaw)) => _ = self.travel(SPAWN, p.x as f64 + 0.5, Some(p.y as f64 + 0.6), p.z as f64 + 0.5, Some((yaw, 0.0))),
                None => _ = self.to_world_spawn(),
            },
            "home" => {
                let n = named("home");
                match self.g.ess.homes.iter().find(|h| h.name == n).cloned() {
                    Some(h) => _ = self.go_spot(HOME, &h),
                    None => self.ftb("ftbessentials.home.not_found", &[], WHITE),
                }
            }
            "sethome" => {
                let n = named("home");
                let mut s = self.g.here();
                s.name = n.clone();
                let homes = &mut self.g.ess.homes;
                match homes.iter().position(|h| h.name == n) {
                    Some(i) => homes[i] = s,
                    None if homes.len() >= HOMES => return self.ftb("ftbessentials.home.too_many", &[], WHITE),
                    None => homes.push(s),
                }
                self.ftb("ftbessentials.home.set", &[], WHITE);
            }
            "delhome" => {
                let n = named("home");
                let homes = &mut self.g.ess.homes;
                let before = homes.len();
                homes.retain(|h| h.name != n);
                let key = if homes.len() < before { "ftbessentials.home.deleted" } else { "ftbessentials.home.not_found" };
                self.ftb(key, &[], WHITE);
            }
            "listhomes" => {
                let t = self.tr_ftb("ftbessentials.home.for_player", &[self.you()]);
                let v = self.g.ess.homes.clone();
                self.list(&t, v);
            }
            "warp" | "setwarp" | "delwarp" if rest.is_empty() => {
                let s = self.tr_ftb("command.unknown.argument", &[]);
                self.chat(s, RED)
            }
            "warp" => match self.g.ess.warps.iter().find(|h| h.name == rest).cloned() {
                Some(h) => _ = self.go_spot(WARP, &h),
                None => self.ftb("ftbessentials.warp.not_found", &[], WHITE),
            },
            "setwarp" => {
                let mut s = self.g.here();
                s.name = rest.clone();
                let warps = &mut self.g.ess.warps;
                warps.retain(|w| w.name != rest);
                warps.push(s);
                self.ftb("ftbessentials.warp.set", &[], WHITE);
            }
            "delwarp" => {
                let warps = &mut self.g.ess.warps;
                let before = warps.len();
                warps.retain(|w| w.name != rest);
                let key = if warps.len() < before { "ftbessentials.warp.deleted" } else { "ftbessentials.warp.not_found" };
                self.ftb(key, &[], WHITE);
            }
            "listwarps" => {
                let v = self.g.ess.warps.clone();
                self.list("Warps", v);
            }
            "rtp" => {
                // 500～25000 格外随便一处，落在地面上（下面是水就找最近的陆地，见 Game::teleport）
                if let Some(t) = self.g.ess.last[RTP]
                    && t.elapsed().as_secs() < COOL[RTP]
                    && self.g.player.mode != GameMode::Creative
                {
                    let s = pretty(COOL[RTP] - t.elapsed().as_secs());
                    return self.ftb("ftbessentials.teleport.on_cooldown", &[&s], WHITE);
                }
                self.ftb("ftbessentials.rtp.looking", &[], WHITE);
                let (a, b) = (roll() as f64, roll() as f64);
                let dist = 500.0 + a * (25000.0 - 500.0);
                let angle = b * std::f64::consts::TAU;
                let p = self.g.player.pos;
                let (x, z) = ((p.x + angle.cos() * dist).floor(), (p.z + angle.sin() * dist).floor());
                if self.travel(RTP, x + 0.5, None, z + 0.5, None) {
                    let at = format!(" @ [x {}, z {}]", x as i64, z as i64);
                    self.ftb("ftbessentials.rtp.found", &["1", &at], WHITE);
                }
            }
            "jump" => {
                // 看着的方块上面第一处站得下的地方
                let p = &self.g.player;
                let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
                let range = (self.g.client.view_distance as f64 * 16.0).max(64.0);
                let Some(h) = sim::collide::pick_block(&*w, eye, p.look_vector().as_dvec3(), range) else {
                    let s = self.tr_ftb("ftbessentials.kit.not_looking_at_block", &[]);
                    return self.ftb("ftbessentials.jump.failed", &[&s], RED);
                };
                let empty = |q: IVec3| sim::collide::solid_boxes(w.block(q.x, q.y, q.z)).is_empty();
                let mut q = h.pos + IVec3::Y;
                while !(empty(q + IVec3::Y) && empty(q + IVec3::Y * 2)) && q.y < w.height().end() {
                    q.y += 2;
                }
                self.g.remember_back();
                self.g.teleport(q.x as f64 + 0.5, Some(q.y as f64), q.z as f64 + 0.5);
            }
            // ---------- 作弊 ----------
            "feed" => {
                let v = &mut self.g.player.vitals;
                (v.food, v.saturation) = (20, 20.0);
            }
            "extinguish" => self.g.player.vitals.fire = 0,
            "fly" => {
                let e = &mut self.g.ess;
                e.fly = !e.fly;
                let on = e.fly;
                let p = &mut self.g.player;
                p.wings = on;
                if !on && p.mode == GameMode::Survival {
                    p.flying = false;
                }
                self.overlay(if on { "ftbessentials.flight.enabled" } else { "ftbessentials.flight.disabled" });
            }
            "god" => {
                let e = &mut self.g.ess;
                e.god = !e.god;
                let on = e.god;
                self.g.player.god = on;
                self.overlay(if on { "ftbessentials.god_mode.enabled" } else { "ftbessentials.god_mode.disabled" });
            }
            "speed" => {
                if let Some(n) = args.first().and_then(|s| s.parse::<i32>().ok()) {
                    self.g.ess.speed = n.clamp(-100, 2000);
                    self.g.player.set_speed_modifier(world::Identifier::AIR, None);
                }
                let you = self.you();
                match self.g.ess.speed {
                    0 => self.ftb("ftbessentials.speed_boost.none", &[you], WHITE),
                    n => self.ftb("ftbessentials.speed_boost", &[you, "minecraft:generic.movement_speed", &n.to_string()], WHITE),
                }
            }
            "hat" => {
                // 头上那格和手上的对调
                let inv = &mut self.g.inv;
                let k = inv.selected;
                std::mem::swap(&mut inv.items[k], &mut inv.armor[3]);
            }
            // ---------- 随身界面 ----------
            "crafting" => self.open_here(sim::uses::Menu::Craft(HERE), "crafting_table", None, w),
            "stonecutter" => self.open_here(sim::uses::Menu::Cutter(HERE), "stonecutter", None, w),
            "anvil" => self.open_here(sim::uses::Menu::Anvil(HERE), "anvil", None, w),
            "enderchest" => self.open_here(sim::uses::Menu::Ender(HERE), "ender_chest", None, w),
            "trashcan" => {
                let t = self.tr_ftb("sidebar_button.ftbessentials.trash_can", &[]);
                self.open_here(sim::uses::Menu::Chest(HERE, None), "chest", Some(t), w);
            }
            "kit" => self.kit(args),
            _ => {}
        }
    }

    fn kit(&mut self, args: &[&str]) {
        let sub = args.first().copied().unwrap_or("");
        let name = args.get(1).map(|s| s.to_string()).unwrap_or_default();
        let find = |e: &Ess| e.kits.iter().position(|k| k.name == name);
        let (pack, unpack) = self.g.codec;
        match sub {
            "create_from_player_inv" | "create_from_player_hotbar" if !name.is_empty() => {
                if find(&self.g.ess).is_some() {
                    return self.ftb("ftbessentials.kit.already_exists", &[&name], RED);
                }
                let inv = &self.g.inv;
                let n = if sub.ends_with("hotbar") { 9 } else { 36 };
                let items: Vec<_> = inv.items[..n].iter().filter_map(|&s| pack(s)).collect();
                if items.is_empty() {
                    return self.ftb("ftbessentials.kit.no_items", &[], RED);
                }
                let cooldown = args.get(2).and_then(|s| seconds(s)).unwrap_or(0);
                self.g.ess.kits.push(Kit { name: name.clone(), items, cooldown, auto: false });
                self.ftb("ftbessentials.kit.created", &[&name], WHITE);
            }
            "delete" => match find(&self.g.ess) {
                Some(i) => {
                    self.g.ess.kits.remove(i);
                    self.ftb("ftbessentials.kit.deleted", &[&name], WHITE);
                }
                None => self.ftb("ftbessentials.kit.no_such_kit", &[&name], RED),
            },
            "list" => {
                let n = self.g.ess.kits.len().to_string();
                self.ftb("ftbessentials.kit.count", &[&n], GOLD);
                let names: Vec<String> = self.g.ess.kits.iter().map(|k| k.name.clone()).collect();
                for k in names {
                    self.chat(format!("• {k}"), AQUA);
                }
            }
            "show" => {
                let Some(i) = find(&self.g.ess) else { return self.ftb("ftbessentials.kit.no_such_kit", &[&name], RED) };
                let k = self.g.ess.kits[i].clone();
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
                    let Some(s) = unpack(&Some(it.clone())) else { continue };
                    let n = crate::command::item_name_in(&self.g.cmd.words, s.id);
                    self.chat(format!("• {} x {n}", s.count), AQUA);
                }
            }
            "cooldown" => {
                let Some(i) = find(&self.g.ess) else { return self.ftb("ftbessentials.kit.no_such_kit", &[&name], RED) };
                let Some(c) = args.get(2).and_then(|s| if *s == "-1" { Some(-1) } else { seconds(s) }) else {
                    return self.ftb("ftbessentials.duration.expected_format", &[], RED);
                };
                self.g.ess.kits[i].cooldown = c;
                self.ftb("ftbessentials.kit.cooldown_modified", &[&name, &c.to_string()], WHITE);
            }
            "set_autogrant" => {
                let Some(i) = find(&self.g.ess) else { return self.ftb("ftbessentials.kit.no_such_kit", &[&name], RED) };
                let on = args.get(2).is_none_or(|s| *s == "true");
                self.g.ess.kits[i].auto = on;
                self.ftb("ftbessentials.kit.autogrant_modified", &[&name, &on.to_string()], WHITE);
            }
            "give" => {
                // /kit give [@s] <名字>
                let name = args.iter().skip(1).find(|s| !s.starts_with('@')).map(|s| s.to_string()).unwrap_or_default();
                let Some(i) = self.g.ess.kits.iter().position(|k| k.name == name) else {
                    return self.ftb("ftbessentials.kit.no_such_kit", &[&name], RED);
                };
                let k = self.g.ess.kits[i].clone();
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                if let Some(&(_, t)) = self.g.ess.taken.iter().find(|t| t.0 == name) {
                    if k.cooldown == -1 {
                        return self.ftb("ftbessentials.kit.one_time_only", &[&name, "你"], RED);
                    }
                    let left = (t + k.cooldown as u64).saturating_sub(now);
                    if left > 0 {
                        return self.ftb("ftbessentials.kit.on_cooldown", &[&name, &pretty(left)], RED);
                    }
                }
                let stacks: Vec<Stack> = k.items.iter().filter_map(|it| unpack(&Some(it.clone()))).collect();
                let free = self.g.inv.items.iter().filter(|s| s.is_none()).count();
                if free < stacks.len() {
                    return self.ftb("ftbessentials.kit.not_enough_space", &[], RED);
                }
                for s in stacks {
                    self.g.inv.add(s, false);
                }
                self.g.ess.taken.retain(|t| t.0 != name);
                self.g.ess.taken.push((name.clone(), now));
                self.ftb("ftbessentials.kit.gave_to_players", &[&name, "你"], WHITE);
            }
            _ => {
                let s = self.tr_ftb("command.unknown.argument", &[]);
                self.chat(s, RED);
            }
        }
    }
}

impl Game {
    /// 执行一行写死的指令（不带 `/`）。
    pub(crate) fn essentials(&mut self, cmd: &str, w: &mut impl EditWorld, tr: Tr) -> Lines {
        let mut r = Run { g: self, tr, lines: Vec::new() };
        r.run(cmd, w);
        r.lines
    }

    fn here(&self) -> Spot {
        let p = &self.player;
        Spot { name: String::new(), pos: p.pos.to_array(), yaw: p.y_rot, pitch: p.x_rot }
    }

    /// 记一步 /back（FTBEPlayerData.addTeleportHistory）。
    pub fn remember_back(&mut self) {
        let s = self.here();
        let b = &mut self.ess.back;
        b.push(s);
        if b.len() > BACKS {
            b.remove(0);
        }
    }

    /// 进世界时发自动发放、还没领过的套件（FTB 在玩家登录时发）。
    pub fn grant_kits(&mut self, tr: Tr) -> Lines {
        let due: Vec<String> = self.ess.kits.iter().filter(|k| k.auto && !self.ess.taken.iter().any(|t| t.0 == k.name)).map(|k| k.name.clone()).collect();
        let mut r = Run { g: self, tr, lines: Vec::new() };
        for n in due {
            r.kit(&["give", &n]);
        }
        r.lines
    }
}

/// /rtp 用的骰子（0..1）：xorshift，自己的一路。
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
