//! 经验球验收（任务 7.1）。静物和连拍都由正常画面取图，球来自服务端。
//! 26.3 对照见 review.md 的第 7 组清单。1、3、7、17、2477 点对应图集 0、1、2、3、10；
//! 球正对镜头，宽高 0.3 格，基点加 0.1 格，初始颜色 [127,255,3,128]，绿黄交替。
//! 方块光加 7（最多 15），亮地上的影子半径 0.15、强度 0.75。捡走的副本沿二次曲线
//! 用 3 刻到半眼高；每次拾取声音音量 0.1，音高 0.55～1.25。

use crate::{App, WorldView, options::Act};
use glam::{DVec3, IVec3};
use sim::{orb::Orb, player::GameMode};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub(crate) const WITNESS_VIEW: &str = "orbs-witness";
const WITNESS: &str = "OrbWitness";
const ADDRESS: &str = "RMC_TEST_ORBS_ADDRESS";
const SYNC: &str = "RMC_TEST_ORBS_SYNC";
const ORE: IVec3 = IVec3::new(0, 65, 3);
const VALUES: [i32; 5] = [1, 3, 7, 17, 2477];
const NAMES: [&str; 7] = ["day-normal", "day-near", "night-normal", "night-near", "mining", "flight", "mending"];
const MINING: usize = 4;
const MENDING: usize = 6;
const LIMIT: Duration = Duration::from_secs(45);

pub(crate) type Job = Box<dyn FnOnce(&mut ::game::Game) + Send>;

pub(crate) enum Server<'a> {
    Beside,
    Dedicated { console: &'a Sender<String>, jobs: &'a Sender<Job> },
    Witness,
}

impl Server<'_> {
    fn command(&self, app: &mut App, line: &str) -> Result<(), String> {
        match self {
            Self::Beside => app.say_line(&format!("/{line}")),
            Self::Dedicated { console, .. } => console.send(line.into()).map_err(|_| "服务器停了")?,
            Self::Witness => return Err("旁观客户端不能发准备指令".into()),
        }
        Ok(())
    }

    fn post(&self, app: &App, f: Job) -> Result<(), String> {
        match self {
            Self::Beside => app.camera.local.beside.as_ref().ok_or("服务端不在自己的线程上")?.post(move |g, _| f(g)),
            Self::Dedicated { jobs, .. } => jobs.send(f).map_err(|_| "服务器停了")?,
            Self::Witness => return Err("旁观客户端不能改世界".into()),
        }
        Ok(())
    }
}

pub(crate) struct Witness(Child);

impl Witness {
    pub(crate) fn launch(address: &str, dir: &Path, out: &Path) -> Result<Self, String> {
        let out = out.with_file_name(format!("{}-witness.png", out.file_stem().unwrap_or_default().to_string_lossy()));
        let mut cmd = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
        cmd.env(ADDRESS, address).env(SYNC, dir)
            .args(["--username", WITNESS, "--offscreen", "--ui-test", "multiplayer:orbs-witness", "--out"]).arg(out);
        // 两边用同一套画面、资源和模组参数；测试输出和账号各用自己的。
        let mut args = std::env::args_os().skip(1);
        while let Some(flag) = args.next() {
            match flag.to_str() {
                Some("--game-dir" | "--preset" | "--size" | "--view" | "--lod" | "--jar" | "--mods" | "--config" | "--datapack" | "--shaderpack" | "--fov") => {
                    if let Some(value) = args.next() {
                        cmd.arg(flag).arg(value);
                    }
                }
                Some("--no-java" | "--no-occlusion") => { cmd.arg(flag); }
                _ => {}
            }
        }
        cmd.spawn().map(Self).map_err(|e| format!("旁观客户端起不来：{e}"))
    }

    pub(crate) fn poll(&mut self) -> Result<bool, String> {
        match self.0.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => Ok(true),
            Some(status) => Err(format!("旁观客户端失败：{status}")),
            None => Ok(false),
        }
    }

    pub(crate) fn address() -> Result<String, String> {
        std::env::var(ADDRESS).map_err(|_| "没有旁观客户端的服务器地址".into())
    }
}

pub(crate) fn check_args(args: &crate::Args) -> Result<(), &'static str> {
    if matches!(args.ui_test.as_deref(), Some("beside:orbs" | "multiplayer:orbs" | "multiplayer:orbs-witness")) {
        if !args.offscreen || args.out.is_none() {
            return Err("经验球视图需要 --offscreen 和 --out");
        }
        if args.time.is_some() || args.perspective != 0 {
            return Err("经验球视图自己安排时间和镜头，请省略 --time 和 --perspective");
        }
        if args.ui_test.as_deref() == Some("multiplayer:orbs") && args.user.name.eq_ignore_ascii_case(WITNESS) {
            return Err("OrbWitness 是旁观客户端的名字，请给主客户端换一个名字");
        }
    }
    Ok(())
}

impl Drop for Witness {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[derive(Clone, Copy)]
enum Step {
    Setup,
    Ready,
    Film,
    Verify,
    Finish,
}

pub(crate) struct Film {
    sync: Option<PathBuf>,
    witness: bool,
    stage: usize,
    step: Step,
    since: Instant,
    teleport: i32,
    start: u64,
    last: u64,
    shots: usize,
    pending: Option<PathBuf>,
    saving: Vec<JoinHandle<Result<(), String>>>,
    attacking: bool,
    saw_orb: bool,
    saw_pickup: Option<u64>,
    saw_stack: bool,
    collector: u32,
    xp: i32,
    truth: Option<Receiver<Option<(u64, i32, u16)>>>,
    sampled: Option<(u64, i32, u16)>,
}

impl Film {
    pub(crate) fn takes(&self) -> bool {
        self.pending.is_some()
    }

    fn marker(&self, name: &str) -> Option<PathBuf> {
        self.sync.as_ref().map(|dir| dir.join(format!("orbs-{}-{name}", self.stage)))
    }

    fn marked(&self, name: &str) -> bool {
        self.marker(name).is_none_or(|p| p.is_file())
    }

    fn mark(&self, name: &str) -> Result<(), String> {
        if let Some(p) = self.marker(name) {
            // 只看文件是否出现，不在文件里传数据。
            std::fs::File::create(&p).map_err(|e| format!("不能写 {}：{e}", p.display()))?;
        }
        Ok(())
    }

    fn shot(&mut self, app: &mut App, now: u64) -> Result<(), String> {
        let out = app.args.out.as_ref().ok_or("经验球视图需要 --out")?;
        let stem = out.file_stem().unwrap_or_default().to_string_lossy();
        let suffix = NAMES[self.stage];
        let suffix = if self.stage < MINING { suffix.into() } else { format!("{suffix}-{:02}", self.shots + 1) };
        self.pending = Some(out.with_file_name(format!("{stem}-{suffix}.png")));
        self.last = now;
        app.renderer.as_mut().ok_or("没有画面")?.want_shot();
        Ok(())
    }

    fn pose(&self) -> (DVec3, f32, f32) {
        if self.stage < MINING {
            if self.stage % 2 == 0 {
                if self.witness { (DVec3::new(2.5, 64.0, 1.5), 15.95, 12.0) } else { (DVec3::new(0.5, 64.0, 1.5), 0.0, 12.0) }
            } else {
                if self.witness { (DVec3::new(2.5, 64.0, 5.5), 33.69, 23.0) } else { (DVec3::new(0.5, 64.0, 5.5), 0.0, 27.0) }
            }
        } else if self.witness {
            (DVec3::new(4.5, 64.0, 2.5), 90.0, 14.0)
        } else {
            (DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0)
        }
    }

    fn setup(&mut self, app: &mut App, server: &Server<'_>) -> Result<bool, String> {
        if self.witness {
            return Ok(self.marked("setup"));
        }
        let target = if self.sync.is_some() { "@a[name=!OrbWitness]" } else { "@s" };
        let command = |app: &mut App, line: &str| server.command(app, line);
        if self.stage == 0 {
            for line in [
                "difficulty peaceful", "gamerule spawn_mobs false", "gamerule advance_time false", "weather clear",
                "fill -8 63 -3 8 63 12 stone", "fill -8 64 -3 8 68 12 air",
                "fill -3 63 9 3 63 9 glowstone",
            ] {
                command(app, line)?;
            }
        }
        if self.stage <= MINING {
            let time = if matches!(self.stage, 2 | 3) { 18000 } else { 6000 };
            command(app, &format!("time set {time}"))?;
            let (pos, yaw, pitch) = self.pose();
            self.teleport = app.camera.replica.position.last_teleport();
            let (x, y, z) = (pos.x, pos.y, pos.z);
            command(app, &format!("gamemode {} {target}", if self.stage < MINING { "spectator" } else { "survival" }))?;
            command(app, &format!("tp {target} {x} {y} {z} {yaw} {pitch}"))?;
            if self.sync.is_some() {
                command(app, &format!("gamemode spectator {WITNESS}"))?;
                // 两个旁观者不能叠在一个点，否则另一人的头会挡住镜头。
                let (x, z, yaw, pitch) = match self.stage {
                    0 | 2 => (2.5, 1.5, 15.95, 12.0),
                    1 | 3 => (2.5, 5.5, 33.69, 23.0),
                    _ => (4.5, 2.5, 90.0, 14.0),
                };
                command(app, &format!("tp {WITNESS} {x} {y} {z} {yaw} {pitch}"))?;
            }
        }
        if self.stage == MINING {
            command(app, "setblock 0 65 3 minecraft:redstone_ore")?;
            command(app, &format!("item replace entity {target} weapon.mainhand with minecraft:iron_pickaxe"))?;
            server.post(app, Box::new(|g| g.lv.orbs.clear()))?;
        }
        if self.stage == MENDING {
            command(app, &format!("item replace entity {target} weapon.mainhand with minecraft:golden_pickaxe[enchantments={{mending:1}},damage=5]"))?;
        }
        self.mark("setup")?;
        Ok(true)
    }

    fn ready(&mut self, app: &App) -> bool {
        let (pos, yaw, pitch) = self.pose();
        let c = &app.camera;
        let p = &c.game.player;
        let time = c.replica.level.clock.now().rem_euclid(24000.0);
        let night = matches!(self.stage, 2 | 3);
        let start = if night { 18000.0 } else { 6000.0 };
        let mode = if self.stage < MINING || self.witness { GameMode::Spectator } else { GameMode::Survival };
        let yaw_error = (p.y_rot - yaw + 180.0).rem_euclid(360.0) - 180.0;
        if p.pos.distance(pos) > 0.15 || yaw_error.abs() > 1.0 || (p.x_rot - pitch).abs() > 1.0
            || p.mode != mode || (mode == GameMode::Survival && !p.on_ground) || !(start..start + 100.0).contains(&time)
            || app.streamer.block(0, 63, 4) != Some(world::STONE)
            || !app.meshes_landed()
            || (!self.witness && self.stage <= MINING && c.replica.position.last_teleport() == self.teleport)
        {
            return false;
        }
        if self.stage < MINING {
            return true;
        }
        if !c.game.lv.orbs.is_empty() {
            return false;
        }
        let stack = if self.witness {
            let Some(p) = c.replica.entities.people.list().iter().find(|p| p.player.pos.distance(DVec3::new(0.5, 64.0, 0.5)) < 0.5) else { return false };
            self.collector = p.id;
            p.inv.selected_stack()
        } else {
            self.collector = c.game.id;
            c.game.inv.selected_stack()
        };
        match self.stage {
            MINING => app.streamer.block(ORE.x, ORE.y, ORE.z).is_some_and(|b| world::blocks::reg().block(b).name.starts_with("redstone_ore"))
                && stack.is_some_and(|s| s.name() == "iron_pickaxe"),
            MENDING => stack.is_some_and(|s| s.name() == "golden_pickaxe" && s.damage == 5),
            _ => true,
        }
    }

    fn trigger(&mut self, app: &mut App, server: &Server<'_>) -> Result<bool, String> {
        if self.witness {
            if !self.marked("ready") {
                self.mark("ready")?;
            }
            if !self.marked("go") {
                return Ok(false);
            }
        } else {
            if !self.marked("ready") {
                return Ok(false);
            }
            if self.stage == MINING {
                let hit = app.camera.frame_hit(&WorldView(&app.streamer)).map(|h| h.pos);
                if hit != Some(ORE) {
                    return Err(format!("准星指着 {hit:?}，应指着红石矿 {ORE}"));
                }
            }
            self.mark("go")?;
            match self.stage {
                0 => server.post(app, Box::new(|g| {
                    for (i, value) in VALUES.into_iter().enumerate() {
                        g.lv.add_orb(Orb::new(DVec3::new(-1.5 + i as f64, 64.0, 8.5), DVec3::ZERO, value));
                    }
                }))?,
                MINING => {
                    app.bind_event(app.options.bind(Act::Attack), true, false);
                    self.attacking = true;
                }
                5 | MENDING => {
                    let count = if self.stage == MENDING { 2 } else { 1 };
                    server.post(app, Box::new(move |g| {
                        let mut orb = Orb::new(DVec3::new(0.5, 64.8, 5.5), DVec3::ZERO, 7);
                        orb.count = count;
                        g.lv.add_orb(orb);
                    }))?;
                }
                _ => {}
            }
        }
        self.xp = app.camera.game.player.xp.total;
        self.start = app.camera.game.ticks;
        Ok(true)
    }

    fn record(&mut self, app: &mut App, server: &Server<'_>) -> Result<bool, String> {
        app.camera.replica.chat.lines.clear();
        let now = app.camera.game.ticks;
        let orbs = &app.camera.game.lv.orbs;
        if self.stage < MINING {
            if self.shots == 1 {
                return Ok(true);
            }
            if now.saturating_sub(self.start) >= 35 && !self.takes() && orbs.len() == VALUES.len()
                && VALUES.iter().all(|value| orbs.iter().any(|o| o.value == *value && o.pos.y < 64.025))
            {
                self.shot(app, now)?;
            }
            return Ok(false);
        }
        self.saw_orb |= !orbs.is_empty();
        for copy in &app.fx.orb_copies {
            if copy.by != self.collector {
                return Err(format!("球飞向了 {}，应飞向 {}", copy.by, self.collector));
            }
            if self.saw_pickup.is_none() {
                println!("经验球 {}：第 {now} 刻，{} 捡走 {} 点", NAMES[self.stage], copy.by, copy.orb.value);
                self.saw_pickup = Some(now);
            }
            self.saw_stack |= orbs.iter().any(|o| o.key == copy.orb.key);
        }
        if self.attacking && app.streamer.block(ORE.x, ORE.y, ORE.z) == Some(world::AIR) {
            app.bind_event(app.options.bind(Act::Attack), false, false);
            // 挖完切到背面第三人称，让飞到半眼高的球和经验条同框。
            app.bind_event(app.options.bind(Act::Perspective), true, false);
            app.bind_event(app.options.bind(Act::Perspective), false, false);
            self.attacking = false;
        }
        let elapsed = now.saturating_sub(self.start);
        let gap = now.saturating_sub(self.last);
        let capture = match self.shots {
            0 => self.stage == MINING || elapsed >= 4,
            1..=2 => gap >= if self.stage == MINING { 4 } else { 5 },
            3 => self.saw_orb && gap >= if self.stage == MINING { 2 } else { 6 },
            4 => elapsed >= 14 && gap >= if self.stage == MINING { 3 } else { 7 },
            5 => self.saw_pickup.is_some() && !app.fx.orb_copies.is_empty() && gap >= 1,
            6 => gap >= 2,
            7 => gap >= 4 && self.settled(app) && self.verify(app, server)?,
            _ => return Ok(true),
        };
        if capture && !self.takes() {
            let c = &app.camera.game;
            println!("经验球 {} 第 {now} 刻：{} 个球，{} 个拾取副本，{} 点经验，{} 级进度 {:.3}，手持 {:?}",
                NAMES[self.stage], c.lv.orbs.len(), app.fx.orb_copies.len(), c.player.xp.total, c.player.xp.level, c.player.xp.progress,
                c.inv.selected_stack().map(|s| (s.name(), s.damage)));
            self.shot(app, now)?;
        }
        Ok(false)
    }

    /// 最后一张要等正式的经验条和装备更新齐，让耐久和剩下的经验都能看见。
    fn settled(&self, app: &App) -> bool {
        let c = &app.camera.game;
        if !c.lv.orbs.is_empty() {
            return false;
        }
        if self.witness {
            return self.stage != MENDING || app.camera.replica.entities.people.list().iter().any(|p|
                p.id == self.collector && p.inv.selected_stack().is_some_and(|s| s.name() == "golden_pickaxe" && s.damage == 0));
        }
        let xp = c.player.xp.total - self.xp;
        let expected = match self.stage { MINING => 1..=5, MENDING => 12..=12, _ => 7..=7 };
        let damage = c.inv.selected_stack().map(|s| s.damage);
        expected.contains(&xp) && (self.stage != MENDING || damage == Some(0))
    }

    fn verify(&mut self, app: &App, server: &Server<'_>) -> Result<bool, String> {
        if self.stage < MINING {
            return Ok(true);
        }
        if !self.saw_orb || self.saw_pickup.is_none() || (self.stage == MENDING && !self.saw_stack) {
            return Err("没看齐球出现、拾取副本或叠球剩余部分".into());
        }
        let c = &app.camera.game;
        if self.witness {
            return if c.player.xp.total == self.xp { Ok(true) } else { Err("旁观者的经验变了".into()) };
        }
        let damage = c.inv.selected_stack().map(|s| s.damage);
        // 服务端回调走进程内通道，可能先于同刻的经验包。只采样一次，等副本走完该刻再对账和拍照。
        if let Some((time, total, worn)) = self.sampled {
            if c.lv.time < time {
                return Ok(false);
            }
            if total != c.player.xp.total || Some(worn) != damage {
                return Err(format!("经验或工具耐久不同步：服务端第 {time} 刻 {total} {worn}，客户端第 {} 刻 {} {damage:?}", c.lv.time, c.player.xp.total));
            }
            return Ok(true);
        }
        if let Some(truth) = &self.truth {
            use std::sync::mpsc::TryRecvError;
            return match truth.try_recv() {
                Ok(Some(sample)) => {
                    self.sampled = Some(sample);
                    Ok(false)
                }
                Ok(None) => Err("服务端没有拾取者或手持工具".into()),
                Err(TryRecvError::Empty) => Ok(false),
                Err(TryRecvError::Disconnected) => Err("服务端没有返回拾取结果".into()),
            };
        }
        let (tx, rx) = channel();
        let id = self.collector;
        server.post(app, Box::new(move |g| {
            let seen = g.people().find(|p| p.id == id).and_then(|p| p.inv.selected_stack().map(|s| (g.lv.time, p.player.xp.total, s.damage)));
            let _ = tx.send(seen);
        }))?;
        self.truth = Some(rx);
        Ok(false)
    }

    fn step(&mut self, app: &mut App, server: &Server<'_>) -> Result<bool, String> {
        if self.stage == NAMES.len() {
            return Ok(true);
        }
        if self.since.elapsed() > LIMIT {
            let c = &app.camera;
            return Err(format!("经验球 {} 超时（已拍 {} 张，看到球 {}，看到拾取 {:?}，人在 {}，世界时间 {:.1}）",
                NAMES[self.stage], self.shots, self.saw_orb, self.saw_pickup, c.game.player.pos, c.replica.level.clock.now()));
        }
        let ready = match self.step {
            Step::Setup => self.setup(app, server)?,
            Step::Ready => {
                // 写过 ready 后，球可能先于下一帧的 go 检查到达。
                let ready = if self.witness && self.marked("ready") { true } else { self.ready(app) };
                ready && self.trigger(app, server)?
            }
            Step::Film => self.record(app, server)?,
            Step::Verify => self.verify(app, server)?,
            Step::Finish => {
                if !self.witness && !self.marked("done") {
                    return Ok(false);
                }
                self.stage += 1;
                self.shots = 0;
                self.saw_orb = false;
                self.saw_pickup = None;
                self.saw_stack = false;
                self.truth = None;
                self.sampled = None;
                self.since = Instant::now();
                self.step = Step::Setup;
                return Ok(false);
            }
        };
        if ready {
            self.step = match self.step {
                Step::Setup => Step::Ready,
                Step::Ready => Step::Film,
                Step::Film => Step::Verify,
                Step::Verify => {
                    for job in self.saving.drain(..) {
                        job.join().map_err(|_| "存图的线程崩了")??;
                    }
                    if self.witness {
                        self.mark("done")?;
                    }
                    Step::Finish
                }
                Step::Finish => unreachable!(),
            };
        }
        Ok(false)
    }
}

impl App {
    pub(crate) fn orbs_step(&mut self, server: Server<'_>, sync: Option<&Path>) -> Result<bool, String> {
        let witness = matches!(server, Server::Witness);
        let mut film = if let Some(film) = self.orbs_film.take() {
            film
        } else {
            let sync = if witness {
                let dir = PathBuf::from(std::env::var_os(SYNC).ok_or("没有旁观客户端的同步目录")?);
                std::fs::File::create(dir.join("orbs-online")).map_err(|e| format!("不能通知主客户端：{e}"))?;
                Some(dir)
            } else {
                sync.map(Path::to_path_buf)
            };
            Film {
                sync, witness, stage: 0, step: Step::Setup, since: Instant::now(), teleport: 0, start: 0, last: 0,
                shots: 0, pending: None, saving: Vec::new(), attacking: false, saw_orb: false, saw_pickup: None,
                saw_stack: false, collector: 0, xp: 0, truth: None, sampled: None,
            }
        };
        self.hide_gui = film.stage < MINING;
        let result = film.step(self, &server);
        if result.is_err() {
            if film.attacking {
                self.bind_event(self.options.bind(Act::Attack), false, false);
            }
            film.pending = None;
        }
        self.orbs_film = Some(film);
        result
    }

    pub(crate) fn orbs_shot(&mut self, shot: gfx::Shot) {
        let Some(film) = &mut self.orbs_film else { return };
        let Some(path) = film.pending.take() else { return };
        film.shots += 1;
        film.saving.push(std::thread::spawn(move || {
            crate::write_shot(&path, &shot).map_err(|e| format!("截图 {} 没存上：{e}", path.display()))
        }));
    }
}
