//! 单人的服务端在自己的线程上时的试玩（openspec 变更 server-thread 6.2），`--ui-test beside:<哪一个>`，自己带上
//! `--server-thread`：
//!
//! - `world`：命令摆一只箱子、一盏南瓜灯、一根石柱，看方块、光照和远处，截图。
//! - `chest`：接着右键打开箱子，里面有东西，截图。
//! - `dig`：接着低头挖掉脚下一格，人落进坑里，截图。
//! - `reopen`：接着退出世界再打开，箱子和石柱都在，截图。
//! - `far`：接着在视距以外常加载的地方堆一座方塔，取消常加载，等那几列卸掉，远景里看得见，截图。
//! - `lan`：接着用命令对局域网开放，暂停菜单开着世界照走，截图。
//! - `display`：接着召唤三种展示实体，改掉文字的那个，截图（openspec 变更 net-display）。
//! - `posteffect`：再加上反色的后处理效果，截图。
//! - `mobs`：几种动物背对着要去的地方放下，掉头横着走过去，走到面前时截图；逐刻打印步幅、头离身体多少度。
//! - `mobs-turn`：同上，在它们掉头时截图。
//!
//! 命令和点击都走玩家的那条路，只看画面这边有的，不去问服务端（`mobs` 只在放动物时去一次）。世界在临时目录（`rmc-test-` 开头），做完就删。
//! 出过错时截完图以退出码 1 退出。

use crate::App;
use crate::options::Act;
use glam::{DVec3, IVec3};
use sim::mob::Kind;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use world::AIR;

const VIEWS: [&str; 10] = ["world", "chest", "dig", "reopen", "far", "lan", "display", "posteffect", "mobs", "mobs-turn"];
const WORLD: &str = "rmc-test-beside";
/// 一步最多等多久。
const LIMIT: Duration = Duration::from_secs(60);
/// 两步之间隔多久，好让画面跟上。
const GAP: Duration = Duration::from_millis(700);

const CHEST: IVec3 = IVec3::new(0, 65, 3);
const LAMP: IVec3 = IVec3::new(2, 64, 4);
/// 石柱的顶。
const TOP: IVec3 = IVec3::new(-6, 84, 14);
/// 等小地图、远景跟上。
const SETTLE: Duration = Duration::from_secs(4);
/// 视距（8 个区块）以外的方塔。
const FAR: IVec3 = IVec3::new(256, 64, -8);
/// 站在哪一格上挖。
const FLOOR: IVec3 = IVec3::new(0, 63, 0);
/// `mobs` 放哪几种；没装模组的跳过。
const HERD: [&str; 6] = ["cow", "sheep", "chicken", "wolf", "betteranimalsplus:deer", "betteranimalsplus:brownbear"];

pub(crate) struct BesidePlay {
    what: String,
    step: u32,
    since: Instant,
    /// 暂停菜单打开时副本里的世界时间。
    time: i64,
    /// `mobs`：放下的动物，各自头离身体最多几度。
    herd: Vec<(u32, f32)>,
    /// 服务端放好一只说一只的编号。
    told: Option<Receiver<u32>>,
    pub(crate) errors: u32,
}

enum Go {
    Next,
    Again,
    Shot,
}

fn saves() -> PathBuf {
    std::env::temp_dir().join(format!("rmc-test-{}-beside", std::process::id()))
}

pub(crate) fn prepare(a: &mut crate::Args) {
    if a.ui_test.as_deref().is_some_and(|m| m.starts_with("beside:")) {
        a.world = Some(WORLD.into());
        a.server_thread = Some(true);
        if a.ui_test.as_deref() == Some("beside:far") {
            (a.view, a.lod) = (Some(8), Some(5));
        }
        crate::paths::set_saves(saves());
    }
}

/// 世界关了以后删临时目录。
pub(crate) fn clean() {
    if saves().exists()
        && let Err(e) = std::fs::remove_dir_all(saves())
    {
        eprintln!("线程试玩：临时目录 {} 没删掉：{e}", saves().display());
    }
}

impl App {
    pub(crate) fn beside_play_start(&mut self) {
        let Some(what) = self.args.ui_test.as_deref().and_then(|m| m.strip_prefix("beside:")) else { return };
        let mut p = BesidePlay { what: what.into(), step: 0, since: Instant::now(), time: 0, herd: Vec::new(), told: None, errors: 0 };
        if !VIEWS.contains(&what) {
            eprintln!("线程试玩：没有 {what}，只有 {VIEWS:?}");
            p.errors = 1;
        }
        self.beside_play = Some(p);
    }

    /// 每帧调：到时候了走一步。
    pub(crate) fn beside_play(&mut self) {
        let Some(mut p) = self.beside_play.take() else { return };
        if self.renderer.is_some() && !self.shot_asked && self.load_done.is_some() && p.since.elapsed() >= GAP {
            let go = if p.errors > 0 { Ok(Go::Shot) } else { self.beside_step(&mut p) };
            let go = match go {
                Ok(Go::Again) if p.since.elapsed() > LIMIT => Err("等不到".into()),
                go => go,
            };
            match go {
                Ok(Go::Again) => {}
                Ok(Go::Next) => (p.step, p.since) = (p.step + 1, Instant::now()),
                Ok(Go::Shot) => self.beside_shot(&p),
                Err(e) => {
                    eprintln!("线程试玩 {} 第 {} 步：{e}", p.what, p.step);
                    p.errors += 1;
                    self.beside_shot(&p);
                }
            }
        }
        self.beside_play = Some(p);
    }

    fn beside_shot(&mut self, p: &BesidePlay) {
        println!("线程试玩 {} 做完，出错 {} 处", p.what, p.errors);
        self.shot_asked = true;
        if let Some(r) = self.renderer.as_mut() {
            r.want_shot();
        }
    }

    fn beside_key(&mut self, a: Act) {
        self.bind_event(self.options.bind(a), true, false);
        self.bind_event(self.options.bind(a), false, false);
    }

    fn seen(&self, p: IVec3) -> &'static str {
        self.streamer.block(p.x, p.y, p.z).map_or("没加载", |b| world::blocks::reg().block(b).name)
    }

    fn beside_step(&mut self, p: &mut BesidePlay) -> Result<Go, String> {
        if self.camera.local.beside.is_none() {
            return Err("服务端不在自己的线程上".into());
        }
        let ready = |app: &App| app.seen(CHEST) == "chest" && app.seen(LAMP) == "jack_o_lantern" && app.seen(TOP) == "stone";
        match (p.step, p.what.as_str()) {
            (0, _) => {
                if !self.camera.game.player.on_ground && !self.camera.game.player.flying {
                    return Ok(Go::Again);
                }
                for line in [
                    "/gamemode creative".into(),
                    "/difficulty peaceful".into(),
                    "/time set 13000".into(),
                    format!("/setblock {} {} {} stone", CHEST.x, CHEST.y - 1, CHEST.z),
                    format!("/setblock {} {} {} chest[facing=north]", CHEST.x, CHEST.y, CHEST.z),
                    format!("/item replace block {} {} {} container.4 with diamond 5", CHEST.x, CHEST.y, CHEST.z),
                    format!("/setblock {} {} {} jack_o_lantern[facing=north]", LAMP.x, LAMP.y, LAMP.z),
                    format!("/fill {} 64 {} {} {} {} stone", TOP.x, TOP.z, TOP.x, TOP.y, TOP.z),
                    "/item replace entity @s hotbar.0 with stone 8".into(),
                    // 眼睛高 1.62，平看就是箱子那一格
                    "/tp @s 0.5 64 0.5 0 5".into(),
                ] {
                    self.say_line(&line);
                }
                Ok(Go::Next)
            }
            (1, _) => {
                let at = self.camera.game.player.pos;
                if !ready(self) || at.distance(glam::DVec3::new(0.5, 64.0, 0.5)) > 0.1 {
                    return Ok(Go::Again);
                }
                println!("线程试玩：摆好的都看见了，人在 {at:.1}");
                Ok(Go::Next)
            }
            // 光照跟上了再截
            (2, "world") => Ok(Go::Shot),
            (2, "chest") => {
                self.beside_key(Act::Use);
                Ok(Go::Next)
            }
            (3, "chest") => match self.gui.as_ref().is_some_and(|g| g.screen.is_some()) {
                true => Ok(Go::Next),
                false => Ok(Go::Again),
            },
            (2, "dig") => {
                self.camera.game.player.x_rot = 90.0;
                Ok(Go::Next)
            }
            (3, "dig") => {
                if self.seen(FLOOR) == "air" {
                    return Err("前提：脚下应有地面".into());
                }
                self.beside_key(Act::Attack);
                Ok(Go::Next)
            }
            (4, "dig") => {
                if self.streamer.block(FLOOR.x, FLOOR.y, FLOOR.z) != Some(AIR) || !self.camera.game.player.on_ground {
                    return Ok(Go::Again);
                }
                println!("线程试玩：挖掉了脚下一格，落到 {:.1}", self.camera.game.player.pos);
                self.camera.game.player.x_rot = 20.0;
                Ok(Go::Next)
            }
            (2, "reopen") => {
                self.close_world();
                self.open_world(WORLD, None);
                if !self.in_world {
                    return Err("存档打不开".into());
                }
                Ok(Go::Next)
            }
            (3, "reopen") => match ready(self) {
                true => Ok(Go::Next),
                false => Ok(Go::Again),
            },
            // 小地图的改动要攒一会儿才重画
            (4, "reopen") if p.since.elapsed() < SETTLE => Ok(Go::Again),
            (2, "far") => {
                self.say_line(&format!("/forceload add {} {} {} {}", FAR.x, FAR.z, FAR.x + 15, FAR.z + 15));
                self.say_line("/time set noon");
                self.say_line("/tp @s 0.5 90 0.5 -90 5");
                Ok(Go::Next)
            }
            // 没有来客时，服务端加载着的列全给本地玩家，常加载的也在内
            (3, "far") if self.seen(FAR) == "没加载" => Ok(Go::Again),
            (3, "far") => {
                self.say_line(&format!("/fill {} 64 {} {} 124 {} oak_planks", FAR.x, FAR.z, FAR.x + 15, FAR.z + 15));
                Ok(Go::Next)
            }
            (4, "far") if self.seen(FAR) != "oak_planks" => Ok(Go::Again),
            (4, "far") => {
                self.say_line("/forceload remove all");
                Ok(Go::Next)
            }
            // 这几列卸掉以后，塔只能是远景画的
            (5, "far") if self.seen(FAR) != "没加载" => Ok(Go::Again),
            (5, "far") => Ok(Go::Next),
            (6, "far") if p.since.elapsed() < SETTLE => Ok(Go::Again),
            (2, "display" | "posteffect") => {
                for line in [
                    "/time set noon",
                    "/summon text_display 1.5 66 5 {text:{text:\"没改过\",color:red},billboard:\"center\"}",
                    "/summon item_display -1.5 66 5 {item:{id:\"minecraft:diamond_sword\",count:1},billboard:\"center\"}",
                    "/summon block_display 3 64 5 {block_state:\"minecraft:diamond_block\"}",
                    "/data merge entity @e[type=text_display,limit=1] {text:{text:\"改过的字\",color:gold}}",
                ] {
                    self.say_line(line);
                }
                if p.what == "posteffect" {
                    self.say_line("/posteffect add @s minecraft:invert");
                }
                Ok(Go::Next)
            }
            (3, "display" | "posteffect") => {
                let shown = &self.camera.replica.display;
                let effects = (p.what == "posteffect") as usize;
                match self.camera.game.cmd.engine.things().len() == 3 && shown.effects.len() == effects {
                    true => Ok(Go::Next),
                    false => Ok(Go::Again),
                }
            }
            (2, "mobs" | "mobs-turn") => self.beside_herd(p),
            (2, "lan") => {
                self.say_line("/publish");
                Ok(Go::Next)
            }
            (3, "lan") => {
                let Some(port) = self.camera.game.lan.port() else { return Ok(Go::Again) };
                println!("线程试玩：开放在 {port} 端口");
                self.pause();
                p.time = self.camera.replica.level.game_time;
                Ok(Go::Next)
            }
            (4, "lan") => {
                let now = self.camera.replica.level.game_time;
                if now < p.time + 40 {
                    return Ok(Go::Again);
                }
                println!("线程试玩：菜单开着，世界从 {} 走到 {now}", p.time);
                Ok(Go::Shot)
            }
            _ => Ok(Go::Shot),
        }
    }

    /// `mobs`、`mobs-turn`：第一次放下动物，以后每刻看副本里的。
    fn beside_herd(&mut self, p: &mut BesidePlay) -> Result<Go, String> {
        let now = self.camera.replica.level.game_time;
        if let Some(told) = &p.told {
            // 放好了会说各是几号；画面这边不等它
            p.herd.extend(told.try_iter().map(|id| (id, 0.0)));
        } else {
            for line in ["/time set noon", "/tp @s 0.5 64 0.5 180 12"] {
                self.say_line(line);
            }
            let kinds: Vec<Kind> = HERD.iter().filter_map(|n| Kind::named(n)).collect();
            let from = if p.what == "mobs-turn" { -1.5 } else { -4.5 };
            let Some(b) = &self.camera.local.beside else { return Ok(Go::Again) };
            let (tell, told) = channel();
            b.post(move |g, _| {
                let herd = &mut g.mobs;
                for (i, k) in kinds.into_iter().enumerate() {
                    let at = DVec3::new(from + (i % 2) as f64 * 1.5, 64.0, -3.5 - i as f64 * 1.3);
                    let id = herd.spawn(k, at, false, false);
                    let m = herd.list.last_mut().expect("刚放下的");
                    // 要去东边，先朝西
                    (m.yaw, m.yaw_o, m.head, m.head_o) = (90.0, 90.0, 90.0, 90.0);
                    (m.goal, m.pace) = (Some(at + DVec3::X * 12.0), 1.0);
                    let _ = tell.send(id);
                }
            });
            p.told = Some(told);
        }
        if now == p.time || p.herd.is_empty() {
            return Ok(Go::Again);
        }
        p.time = now;
        let (mut line, mut arrived) = (format!("线程试玩：第 {now} 刻"), false);
        for (i, (id, most)) in p.herd.iter_mut().enumerate() {
            let Some(m) = self.camera.replica.entities.mob(*id) else { continue };
            let off = ((m.head - m.yaw + 180.0).rem_euclid(360.0) - 180.0).abs();
            *most = most.max(off);
            line += &format!("；{} x {:.2} 这刻走 {:.3} 步幅 {:.2} 身体 {:.0} 头偏 {off:.0}", m.kind.spec().name, m.pos.x, m.pos.x - m.old.x, m.stride, m.yaw);
            arrived |= i == 0 && if p.what == "mobs-turn" { (m.yaw - 90.0).abs() > 100.0 } else { m.pos.x > -0.5 };
        }
        println!("{line}");
        if !arrived {
            return Ok(Go::Again);
        }
        println!("线程试玩：头离身体最多（度）{:?}", p.herd.iter().map(|h| h.1.round()).collect::<Vec<_>>());
        Ok(Go::Shot)
    }
}
