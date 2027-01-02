//! 多人界面试玩视图（openspec 变更 multiplayer-screens），`--ui-test multiplayer:<哪一个>`：
//!
//! - `add`：列表页点「添加服务器」，填名字和地址，截图。
//! - `list`：接着加好一个开着的和一个没开的，等查完状态，选中第一个，鼠标指着它的图标，截图。
//! - `delete`：接着点删除，截确认页。
//! - `direct`：列表页点「直接连接」，填地址，截图。
//! - `connecting`：直接连接一个不出声的地址，截连接页。
//! - `joined`：直接连接开着的服务器，进了它的世界、画出来了，截图。
//! - `closed`：接着服务器关掉，截断开页。
//! - `hud`（openspec 变更 net-scoreboard）：进了世界以后，服务器控制台设好侧边栏、血条、十几格宽的世界边界，截图。
//! - `mobs`：进了世界以后，服务器放下几种动物，看它们掉头、走路，连拍（`herd_view.rs`）。
//! - `orbs`：两个客户端看同一批经验球，分别截图和连拍。
//! - `pack`（openspec 变更 server-resource-pack）：直接连接要装资源包的服务器，截确认页。
//! - `packed`：接着答应，下载、换上、进世界，地面是红的，截图。
//! - `edit`：在列表页打开添加页，把「服务器资源包」换到启用，截图。
//! - `refused`：直接连接开着白名单的服务器，截断开页。
//! - `far`（openspec 变更 remote-far）：直接连接一个原版地形、给种子的服务器，等远景画齐，截图。要官方 jar。
//! - `lan`（openspec 变更 open-to-lan）：听到局域网里的一个世界，选中它，截列表页。广播只在本机回环地址上发。
//!
//! 服务器是真的专用服务器，在本机自己起，端口由系统分配。文件都在临时目录（`rmc-test-` 开头），做完就删。
//! 出过错时截完图以退出码 1 退出。

use std::io::{Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use server::dedicated::{DedicatedServer, Tuning, WorldSetup};
use server::lan_ping::{Announcer, Detector, Ping};
use crate::front::Quit;
use winit::event::{Ime, WindowEvent};

use crate::App;
use crate::gui::menu::dialog::Answer;
use crate::gui::menu::{Do, Field, Page};
use crate::multiplayer::{Link, ListenLan};
use crate::orbs_view::{self, Witness};

const VIEWS: [&str; 17] = ["mobs","pack", "packed", "edit", "add", "list", "delete", "direct", "connecting", "joined", "closed", "refused", "far", "sketch", "lan", "hud", "orbs"];
/// 看远处的两个：服务器给种子的，和不给的。
const FAR: [&str; 2] = ["far", "sketch"];
/// `hud` 视图里服务器控制台做的。
const HUD: [&str; 11] = [
    "scoreboard objectives add kills dummy \"击杀榜\"",
    "scoreboard objectives setdisplay sidebar kills",
    "scoreboard players set Alice kills 12",
    "scoreboard players set Bob kills 7",
    "scoreboard players set Carol kills 3",
    "bossbar add rmc:boss \"末影龙\"",
    "bossbar set rmc:boss color pink",
    "bossbar set rmc:boss value 65",
    "bossbar set rmc:boss players @a",
    "execute at @p run worldborder center ~ ~",
    "worldborder set 12",
];
/// 两步之间等几帧。
const WAIT: u32 = 15;
/// 一步最多试多少帧。
const LIMIT: u32 = 60_000;

pub(crate) struct MultiplayerPlay {
    what: String,
    step: u32,
    wait: u32,
    tried: u32,
    host: Option<Host>,
    witness: Option<Witness>,
    pub(crate) errors: u32,
}

pub(crate) fn is_view(what: Option<&str>) -> bool {
    what.is_some_and(|m| m.starts_with("multiplayer:"))
}

/// 只给一个文件的网站，在回环地址上。
pub(crate) struct WebFile {
    pub url: String,
    /// 被要过几次。
    pub asked: Arc<AtomicU32>,
    /// 每次的请求行和请求头。
    pub heads: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl WebFile {
    /// `status` 是 `200 OK` 这样的；`length` 是说自己多长，不写照实说。
    pub(crate) fn start(status: &'static str, body: Vec<u8>, length: Option<u64>) -> std::io::Result<WebFile> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let url = format!("http://{}/pack.zip", listener.local_addr()?);
        let (asked, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        let heads = Arc::<Mutex<Vec<String>>>::default();
        let (count, stopped, log) = (asked.clone(), stop.clone(), heads.clone());
        let thread = std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                let Ok((mut c, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(2));
                    continue;
                };
                count.fetch_add(1, Ordering::Relaxed);
                // 对方中途走了就算了
                let _ = (|| {
                    c.set_nonblocking(false)?;
                    c.set_read_timeout(Some(Duration::from_secs(5)))?;
                    let (mut got, mut buf) = (Vec::new(), [0; 1024]);
                    while !got.ends_with(b"\r\n\r\n") {
                        match c.read(&mut buf)? {
                            0 => break,
                            n => got.extend_from_slice(&buf[..n]),
                        }
                    }
                    log.lock().unwrap_or_else(|e| e.into_inner()).push(String::from_utf8_lossy(&got).into_owned());
                    let length = length.unwrap_or(body.len() as u64);
                    write!(c, "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n")?;
                    c.write_all(&body)
                })();
            }
        });
        Ok(WebFile { url, asked, heads, stop, thread: Some(thread) })
    }
}

impl Drop for WebFile {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// 一个资源包：草方块的顶面和侧面、泥土都是纯红的。
pub(crate) fn red_pack() -> Vec<u8> {
    let mut png = Vec::new();
    let mut e = png::Encoder::new(&mut png, 16, 16);
    e.set_color(png::ColorType::Rgba);
    e.write_header().and_then(|mut w| w.write_image_data(&[255, 0, 0, 255].repeat(256))).expect("写在内存里");
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let mut put = |name: &str, data: &[u8]| {
        z.start_file(name, zip::write::SimpleFileOptions::default()).expect("写在内存里");
        z.write_all(data).expect("写在内存里");
    };
    put("pack.mcmeta", br#"{"pack":{"description":"rmc-test","min_format":97,"max_format":97}}"#);
    for name in ["grass_block_top", "grass_block_side", "dirt"] {
        put(&format!("assets/minecraft/textures/block/{name}.png"), &png);
    }
    z.finish().expect("写在内存里").into_inner()
}

pub(crate) type Job = orbs_view::Job;

/// 在自己的线程上跑的专用服务器，和一个收了不回的端口。
pub(crate) struct Host {
    dir: PathBuf,
    pub(crate) address: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// 在服务器控制台打一行。
    pub(crate) console: Sender<String>,
    /// 在服务器的线程上改它的世界，控制台做不到的用。
    pub(crate) jobs: Sender<Job>,
    silent: UdpSocket,
    announcer: Option<Announcer>,
    /// 放资源包的。
    _web: Option<WebFile>,
}

impl Host {
    /// 照局域网里的世界那样广播自己，返回听它的办法。
    fn announce(&mut self) -> std::io::Result<ListenLan> {
        let socket = UdpSocket::bind("127.0.0.1:0")?;
        let port = self.address.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(0);
        let ping = Ping { motd: "Alice - 新的世界".into(), port, version: protocol::GAME_VERSION.into() };
        self.announcer = Some(Announcer::start(&ping, socket.local_addr()?)?);
        Ok(Box::new(move || Detector::listen(socket.try_clone()?)))
    }

    pub(crate) fn start(what: &str) -> Result<Host, String> {
        let (whitelist, far) = (what == "refused", FAR.contains(&what));
        let world = if far {
            format!("level-type=minecraft:normal\nlevel-seed=20261227\nrmc-share-seed={}\nview-distance=6\ngamemode=creative", what == "far")
        } else if what == "orbs" {
            "level-type=rmc:thick_flat\ngamemode=survival\nspawn-protection=0".into()
        } else {
            "level-type=minecraft:flat".into()
        };
        // 两边装的东西一样，才给得了种子
        let paced = matches!(what, "mobs" | "item-data" | "orbs");
        let setup = if far || paced { WorldSetup { hooks: crate::hooks::shared(), jar: crate::paths::jar(), ..WorldSetup::plain() } } else { WorldSetup::plain() };
        let dir = std::env::temp_dir().join(format!("rmc-test-{}-multiplayer-server", std::process::id()));
        let error = |e: &dyn std::fmt::Display| format!("服务器起不来：{e}");
        std::fs::create_dir_all(&dir).map_err(|e| error(&e))?;
        let web = matches!(what, "pack" | "packed").then(|| WebFile::start("200 OK", red_pack(), None)).transpose().map_err(|e| error(&e))?;
        let pack = web.as_ref().map_or_else(String::new, |w| {
            format!("resource-pack={}\nresource-pack-prompt={{\"text\":\"把地面换成红的，测试用\",\"color\":\"aqua\"}}\n", w.url)
        });
        let transfers = if what == "item-data" { "accepts-transfers=true\n" } else { "" };
        let text = format!(
            "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=-1\nonline-mode=false\n{world}\nmax-players=20\nmotd=rust-mc 测试服务器\\n第二行说明\nwhite-list={whitelist}\n{pack}{transfers}"
        );
        std::fs::write(dir.join("server.properties"), text).map_err(|e| error(&e))?;
        std::fs::write(dir.join("server-icon.png"), icon()?).map_err(|e| error(&e))?;
        let mut server = DedicatedServer::start(&dir, Tuning::default(), setup).map_err(|e| error(&e))?;
        let address = format!("quic://{}", server.quic_addr().ok_or("没有听 QUIC")?);
        let stop = Arc::new(AtomicBool::new(false));
        let asked = stop.clone();
        let mut next = std::time::Instant::now();
        let (console, lines) = channel::<String>();
        let (jobs, orders) = channel::<Job>();
        let thread = std::thread::spawn(move || {
            while !asked.load(Ordering::Relaxed) {
                for line in lines.try_iter() {
                    println!("控制台 {line}：{}", server.execute_console(&line).join("；"));
                }
                orders.try_iter().for_each(|f| f(server.game_mut()));
                server.tick();
                // 连拍要和真的一样一秒 20 刻，快了客户端一直在追
                next = (next + Duration::from_millis(50)).max(std::time::Instant::now());
                std::thread::sleep(if paced { next.saturating_duration_since(std::time::Instant::now()) } else { Duration::from_millis(20) });
            }
            server.halt();
        });
        let silent = UdpSocket::bind("127.0.0.1:0").map_err(|e| error(&e))?;
        Ok(Host { dir, address, stop, thread: Some(thread), console, jobs, silent, announcer: None, _web: web })
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }

    fn silent(&self) -> String {
        self.silent.local_addr().map_or_else(|_| String::new(), |a| format!("quic://{a}"))
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.halt();
        if let Err(e) = std::fs::remove_dir_all(&self.dir) {
            eprintln!("多人试玩：临时目录没删掉：{e}");
        }
    }
}

/// 64×64 的图标：四块颜色。
fn icon() -> Result<Vec<u8>, String> {
    let pixels: Vec<u8> = (0..64 * 64u32)
        .flat_map(|i| match (i % 64 < 32, i / 64 < 32) {
            (true, true) => [220, 80, 60, 255],
            (false, true) => [240, 200, 70, 255],
            (true, false) => [70, 150, 230, 255],
            (false, false) => [80, 190, 110, 255],
        })
        .collect();
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 64, 64);
    e.set_color(png::ColorType::Rgba);
    e.write_header().and_then(|mut w| w.write_image_data(&pixels)).map_err(|e| e.to_string())?;
    Ok(out)
}

/// 这一步做完以后。
enum Go {
    Next,
    /// 还没等到，下一帧再试。
    Again,
    Shot,
}

impl App {
    pub(crate) fn multiplayer_play_start(&mut self) {
        let Some(what) = self.args.ui_test.as_deref().and_then(|m| m.strip_prefix("multiplayer:")) else { return };
        let mut p = MultiplayerPlay { what: what.into(), step: 0, wait: WAIT, tried: 0, host: None, witness: None, errors: 0 };
        if what == orbs_view::WITNESS_VIEW {
            self.multiplayer_play = Some(p);
            return;
        }
        let host = if VIEWS.contains(&what) { Host::start(what) } else { Err(format!("没有 {what}，只有 {VIEWS:?}")) };
        match host {
            Ok(h) => p.host = Some(h),
            Err(e) => {
                eprintln!("多人试玩：{e}");
                (p.what, p.errors) = (String::new(), 1);
            }
        }
        self.multiplayer_play = Some(p);
    }

    /// 每帧调：到时候了走一步。
    pub(crate) fn multiplayer_play(&mut self, el: &Quit) {
        let Some(mut p) = self.multiplayer_play.take() else { return };
        if self.renderer.is_some() && !self.shot_asked {
            if p.wait > 0 {
                p.wait -= 1;
            } else {
                p.tried += 1;
                let r = match self.multiplayer_step(el, &mut p) {
                    Ok(Go::Again) if p.tried > LIMIT => Err("等不到".into()),
                    r => r,
                };
                match r {
                    Ok(Go::Again) => {}
                    Ok(Go::Next) => (p.step, p.wait, p.tried) = (p.step + 1, WAIT, 0),
                    Ok(Go::Shot) => self.multiplayer_shot(&mut p),
                    Err(e) => {
                        eprintln!("多人试玩 {} 第 {} 步：{e}", p.what, p.step);
                        p.errors += 1;
                        self.multiplayer_shot(&mut p);
                    }
                }
            }
        }
        self.multiplayer_play = Some(p);
    }

    fn multiplayer_shot(&mut self, p: &mut MultiplayerPlay) {
        println!("多人试玩 {} 做完，出错 {} 处", p.what, p.errors);
        if p.what == "orbs" {
            drop(p.witness.take());
            if p.errors > 0 {
                drop(p.host.take());
            }
        }
        self.shot_asked = true;
        let d = crate::test_file("");
        if d.exists()
            && let Err(e) = std::fs::remove_dir_all(&d)
        {
            eprintln!("多人试玩：临时目录没删掉：{e}");
        }
        if let Some(r) = self.renderer.as_mut() {
            r.want_shot();
        }
    }

    fn type_in(&mut self, el: &Quit, field: Field, text: &str) -> Result<(), String> {
        self.click_do(el, Do::Field(field))?;
        self.window_event(el,WindowEvent::Ime(Ime::Commit(text.into())));
        Ok(())
    }

    /// 等连接走到某一步：`want` 说这一步对不对，别的结果是错。
    fn wait_link(&self, want: impl Fn(&Link) -> bool) -> Result<Go, String> {
        let Some(mp) = self.gui.as_ref().and_then(|g| g.multiplayer.as_ref()) else { return Err("没有多人游戏".into()) };
        match &mp.link {
            l if want(l) => Ok(Go::Next),
            // 在服务器的世界里
            Link::None if mp.playing => Ok(Go::Again),
            Link::Failed(f) => Err(format!("断开了：{}", f.reason)),
            Link::None => Err("没有在连".into()),
            _ => Ok(Go::Again),
        }
    }

    fn multiplayer_step(&mut self, el: &Quit, p: &mut MultiplayerPlay) -> Result<Go, String> {
        if p.what == orbs_view::WITNESS_VIEW {
            return match p.step {
                0 => self.click_do(el, Do::Open(Page::Servers)).map(|_| Go::Next),
                1 => self.click_do(el, Do::Open(Page::Direct)).map(|_| Go::Next),
                2 => self.type_in(el, Field::ServerIp, &Witness::address()?).map(|_| Go::Next),
                3 => self.click_do(el, Do::DirectJoin).map(|_| Go::Next),
                _ if self.in_world && self.camera.remote() && self.load_done.is_some() => {
                    self.orbs_step(orbs_view::Server::Witness, None).map(|done| if done { Go::Shot } else { Go::Again })
                }
                _ => self.wait_link(|_| false),
            };
        }
        let Some(host) = &mut p.host else { return Ok(Go::Shot) };
        let view = p.what.as_str();
        if p.step == 0 {
            if view == "lan" {
                let listen = host.announce().map_err(|e| format!("广播不了：{e}"))?;
                self.gui.as_mut().and_then(|g| g.multiplayer.as_mut()).ok_or("没有多人游戏")?.listen_lan = Some(listen);
            }
            self.click_do(el, Do::Open(Page::Servers))?;
            return Ok(Go::Next);
        }
        if view == "lan" {
            let found = self.gui.as_ref().and_then(|g| g.multiplayer.as_ref()).map_or(0, |mp| mp.lan.len());
            match p.step {
                1 if found == 0 => return Ok(Go::Again),
                1 => {}
                2 => self.click_do(el, Do::Lan(0))?,
                _ => return Ok(Go::Shot),
            }
            return Ok(Go::Next);
        }
        if view == "edit" {
            match p.step {
                1 => self.click_do(el, Do::Open(Page::AddServer))?,
                2 => self.type_in(el, Field::ServerIp, "play.example.test")?,
                3 => self.click_do(el, Do::ServerPacks)?,
                _ => return Ok(Go::Shot),
            }
            return Ok(Go::Next);
        }
        if matches!(view, "add" | "list" | "delete") {
            let second = if p.step > 4 { 4 } else { 0 };
            match p.step - second {
                1 => {
                    self.expect(Page::Servers.id())?;
                    self.click_do(el, Do::Open(Page::AddServer))?;
                }
                2 => self.type_in(el, Field::ServerName, if second == 0 { "测试服务器" } else { "关着的服务器" })?,
                3 => self.type_in(el, Field::ServerIp, &if second == 0 { host.address.clone() } else { host.silent() })?,
                4 if view == "add" => return Ok(Go::Shot),
                4 => self.click_do(el, Do::SaveServer)?,
                5 => {
                    let mp = self.gui.as_ref().and_then(|g| g.multiplayer.as_ref()).ok_or("没有多人游戏")?;
                    if mp.status(0).is_none() || mp.status(1).is_none() {
                        return Ok(Go::Again);
                    }
                }
                6 => self.click_do(el, Do::Server(0))?,
                7 if view == "list" => return Ok(Go::Shot),
                7 => self.click_do(el, Do::Open(Page::DeleteServer))?,
                _ => return Ok(Go::Shot),
            }
            return Ok(Go::Next);
        }
        match p.step {
            1 => self.click_do(el, Do::Open(Page::Direct))?,
            2 => self.type_in(el, Field::ServerIp, &if view == "connecting" { host.silent() } else { host.address.clone() })?,
            3 if view == "direct" => return Ok(Go::Shot),
            3 => self.click_do(el, Do::DirectJoin)?,
            4 if view == "connecting" => {
                self.expect(Page::Connecting.id())?;
                return Ok(Go::Shot);
            }
            4 if matches!(view, "pack" | "packed") => {
                if self.menu.as_ref().is_none_or(|m| m.page() != Page::ServerPack) {
                    return self.wait_link(|_| false);
                }
                if view == "pack" {
                    return Ok(Go::Shot);
                }
                self.click_do(el, Do::Answer(Answer::Yes))?;
            }
            5 if view == "packed" => {
                if !(self.in_world && self.camera.remote() && self.load_done.is_some() && self.meshes_landed()) {
                    return self.wait_link(|_| false);
                }
                let above = &assets::packs::active().above;
                if above.len() != 1 {
                    return Err(format!("服务器的包没有装上：{above:?}"));
                }
                host.console.send("execute as @a at @s run tp @s ~ ~ ~ 0 40".into()).map_err(|_| "服务器停了")?;
            }
            4 if view == "refused" => return self.wait_link(|l| matches!(l, Link::Failed(_))),
            // 进了服务器的世界，看得见的都画出来了
            4 if self.in_world && self.camera.remote() && self.load_done.is_some() => {}
            4 => return self.wait_link(|_| false),
            5 if view == "orbs" => {
                let out = self.args.out.as_ref().ok_or("经验球视图需要 --out")?;
                p.witness = Some(Witness::launch(&host.address, &host.dir, out)?);
            }
            6 if view == "orbs" => {
                let done = p.witness.as_mut().ok_or("没有旁观客户端")?.poll()?;
                if !host.dir.join("orbs-online").is_file() {
                    return if done { Err("旁观客户端提前退出".into()) } else { Ok(Go::Again) };
                }
                let server = orbs_view::Server::Dedicated { console: &host.console, jobs: &host.jobs };
                return Ok(if self.orbs_step(server, Some(&host.dir))? && done { Go::Shot } else { Go::Again });
            }
            5 if view == "hud" => {
                for line in HUD {
                    host.console.send(line.into()).map_err(|_| "服务器没了")?;
                }
            }
            5 if view == "mobs" => {
                for line in ["time set noon", "difficulty peaceful", "execute as @a at @s run tp @s 0.5 ~ 0.5 180 12"] {
                    host.console.send(line.into()).map_err(|_| "服务器停了")?;
                }
            }
            6 if view == "mobs" => {
                let me = &self.camera.game.player;
                if !me.on_ground || (me.pos.x - 0.5).abs() > 0.1 || (me.pos.z - 0.5).abs() > 0.1 || (me.x_rot - 12.0).abs() > 0.1 {
                    return self.wait_link(|_| false);
                }
                let y = me.pos.y.round();
                let tell = self.herd_start();
                host.jobs.send(Box::new(move |g| crate::herd_view::place(g, y, &tell))).map_err(|_| "服务器停了")?;
            }
            7 if view == "mobs" => {
                if !self.herd_step()? {
                    return self.wait_link(|_| false);
                }
            }
            // 走不同的通道，不保证先后，都到了才截
            6 if view == "hud" => {
                let hud = &self.camera.replica.hud;
                let rows = hud.board.sidebar("").map_or(0, |s| s.lines.len());
                if self.camera.game.lv.border.size() != 12.0 || hud.bars.is_empty() || rows != 3 {
                    return self.wait_link(|_| false);
                }
            }
            // 地形要在后台建，比进世界晚
            5 if FAR.contains(&view) => {
                if let Some(why) = self.camera.replica.generator.refused() {
                    return Err(format!("自己生成不了地形：{why}"));
                }
                if !(if view == "far" { self.far.own() } else { self.far.ready() }) {
                    return Ok(Go::Again);
                }
                // 到高处往远处看
                for line in ["gamemode spectator @a", "execute as @a at @s run tp @s ~ 150 ~ 200 15"] {
                    host.console.send(line.into()).map_err(|_| "服务器停了")?;
                }
            }
            6 if FAR.contains(&view) => {
                let there = self.camera.game.player.pos.y > 140.0;
                if !there || self.lod.tile_count() == 0 || !self.lod.settled() || self.lod.gaps() || !self.meshes_landed() {
                    return Ok(Go::Again);
                }
                println!("远景 {} 块瓦片，最远 {:.0} 格", self.lod.tile_count(), self.lod_reach());
            }
            5 if view == "closed" => host.halt(),
            6 if view == "closed" => return self.wait_link(|l| matches!(l, Link::Failed(_))),
            _ => return Ok(Go::Shot),
        }
        Ok(Go::Next)
    }
}
