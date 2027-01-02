//! 两个客户端通过回环网络连接独立的专用服务器进程。

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use glam::DVec3;
use protocol::ClientOptions;
use serde::{Deserialize, Serialize};
use server::sync::object::Thing;
use server::{DedicatedServer, Tuning, WorldSetup};
use sim::player::{GameMode, Player};
use world::lod::LodStreamer;
use world::stream::Streamer;
use world::terrain_gen::Terrain;
use world::{AIR, id_of};

use crate::WorldEdit;
use crate::camera::Controller;
use crate::multiplayer::{Link, Multiplayer};
use crate::options::Act;
use crate::scenario_chunk_sync::POOLS;
use crate::scenario_remote_world::{LONG, no_spawns};

const CHILD_DIR: &str = "RMC_TEST_EXPERIENCE_ORBS_SERVER";
const REPLY: &str = "RMC-ORB-TEST ";
const ORE: [i32; 3] = [0, 65, 3];
const ALICE: DVec3 = DVec3::new(0.5, 64.0, 0.5);
const BOB: DVec3 = DVec3::new(12.5, 64.0, 0.5);

type Xp = (i32, f32, i32);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let id = std::process::id();
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-{id}-{time}-{serial}-orbs"));
        std::fs::create_dir(&path).expect("创建场景临时目录");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0) {
            eprintln!("删不掉场景临时目录 {}：{err}", self.0.display());
        }
    }
}

fn xp(player: &Player) -> Xp {
    (player.xp.level, player.xp.progress, player.xp.total)
}

#[derive(Debug, Deserialize, Serialize)]
struct Snapshot {
    mined: bool,
    orbs: BTreeMap<u32, (i32, i32)>,
    xp: [Option<Xp>; 2],
}

fn snapshot(server: &mut DedicatedServer) -> Snapshot {
    let mined = server.block(ORE[0], ORE[1], ORE[2]) == Some(AIR);
    let g = server.game_mut();
    let orbs = g.lv.orbs.iter().map(|orb| (orb.key, (orb.value, orb.count))).collect();
    let mut players = [None; 2];
    for id in g.ids() {
        if let Some((name, value)) = g.as_player(id, |g| (g.cmd.me.name.clone(), xp(&g.player))) {
            match name.as_str() {
                "Alice" => players[0] = Some(value),
                "Bob" => players[1] = Some(value),
                _ => {}
            }
        }
    }
    Snapshot { mined, orbs, xp: players }
}

fn reply(value: impl Serialize) {
    // 测试程序可能已经在本行打印了测试名，先换行。
    println!("\n{REPLY}{}", serde_json::to_string(&value).unwrap());
    io::stdout().flush().unwrap();
}

fn serve(dir: &Path) {
    let mut server = DedicatedServer::start(dir, Tuning { log: false, ..Tuning::default() }, WorldSetup::plain()).expect("启动专用服务器");
    no_spawns(&mut server);
    reply(format!("quic://{}", server.quic_addr().expect("QUIC 监听地址")));
    for line in io::stdin().lock().lines() {
        let line = line.expect("读取测试指令");
        match line.as_str() {
            "tick" => {
                server.tick();
                reply(snapshot(&mut server));
            }
            "stop" => break,
            command => reply(server.execute_console(command)),
        }
    }
    server.halt();
    drop(server);
    reply(());
}

struct ServerProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: mpsc::Receiver<String>,
}

impl ServerProcess {
    fn start(dir: &TempDir, name: &str) -> Self {
        let mut child = Command::new(std::env::current_exe().expect("测试程序路径"))
            .args([name, "--exact", "--nocapture"])
            .env(CHILD_DIR, &dir.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("启动专用服务器子进程");
        let stdin = child.stdin.take().expect("子进程的输入");
        let reader = BufReader::new(child.stdout.take().expect("子进程的输出"));
        let (send, stdout) = mpsc::channel();
        std::thread::spawn(move || {
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if let Some(data) = line.strip_prefix(REPLY)
                    && send.send(data.to_owned()).is_err()
                {
                    break;
                }
            }
        });
        Self { child, stdin, stdout }
    }

    #[track_caller]
    fn read<T: serde::de::DeserializeOwned>(&self) -> T {
        let line = self.stdout.recv_timeout(LONG).expect("等待专用服务器回复");
        serde_json::from_str(&line).expect("读取专用服务器回复")
    }

    fn ask<T: serde::de::DeserializeOwned>(&mut self, line: &str) -> T {
        writeln!(self.stdin, "{line}").expect("向专用服务器发指令");
        self.stdin.flush().unwrap();
        self.read()
    }

    fn command(&mut self, line: &str) -> Vec<String> {
        self.ask(line)
    }

    fn tick(&mut self) -> Snapshot {
        self.ask("tick")
    }

    fn stop(mut self) {
        self.ask::<()>("stop");
        let status = until("专用服务器没有退出", || self.child.try_wait().expect("检查专用服务器退出状态"));
        assert!(status.success(), "专用服务器测试进程失败：{status}");
    }
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Client {
    c: Controller,
    st: Streamer,
    lod: LodStreamer,
    fx: crate::fx::Fx,
    _online: Multiplayer,
}

impl Client {
    fn join(server: &mut ServerProcess, address: &str, home: &TempDir, name: &str) -> Self {
        let mut online = Multiplayer::new(home.0.clone());
        let mut options = ClientOptions::new(name);
        options.information.view_distance = 4;
        online.join(address, options);
        let end = Instant::now() + LONG;
        let session = loop {
            server.tick();
            online.poll();
            if let Some(session) = online.take_ready() {
                break session;
            }
            if let Link::Failed(err) = &online.link {
                panic!("{name} 连接失败：{err:?}");
            }
            assert!(Instant::now() < end, "{name} 一直进不了世界");
            std::thread::yield_now();
        };
        let height = session.replica.chunk.height().expect("接到了世界高度");
        let view = session.replica.chunk.radius.max(2);
        let st = Streamer::receiver(Arc::new(Terrain::elsewhere(height).unwrap()), view, POOLS.clone());
        let lod = LodStreamer::new(Arc::new(Terrain::flat()), ((view - 1) * 16) as f32, 0, POOLS.clone());
        let mut c = Controller::new(DVec3::new(0.5, 150.0, 0.5), GameMode::Survival);
        c.join(session.connection, session.replica);
        let fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
        Self { c, st, lod, fx, _online: online }
    }

    fn frame(&mut self) {
        // 和普通远端游戏一样，收区块、走客户端的一刻、应用收到的背包。
        self.st.update_data(self.c.column(), (0.0, 0.0));
        let changes = self.c.local.chunks(&mut self.st.store, &mut self.c.replica);
        self.st.receive(changes);
        self.c.frame(0.05, &mut WorldEdit(&mut self.st, &self.lod), &mut self.fx);
        self.c.remote_menus();
        assert!(self.c.replica.lost.is_none(), "客户端断开：{:?}", self.c.replica.lost);
        assert!(self.c.replica.chunk.fault.is_none(), "区块同步失败：{:?}", self.c.replica.chunk.fault);
    }

    fn receive(&mut self) {
        crate::replica::deliver(&mut self.c.local.connection, &mut self.c.replica);
        self.c.replica.objects.settle(false);
        self.c.local.shadow(&mut self.c.game, &mut self.c.replica);
        assert!(self.c.replica.lost.is_none(), "客户端断开：{:?}", self.c.replica.lost);
    }

    fn orbs(&self) -> BTreeMap<u32, i32> {
        self.c.replica.objects.iter().filter_map(|(key, thing)| match thing {
            Thing::Orb(orb) => {
                assert_eq!(orb.key, key, "副本里的球保留同步编号");
                Some((key, orb.value))
            }
            _ => None,
        }).collect()
    }
}

#[track_caller]
fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + LONG;
    loop {
        if let Some(done) = check() {
            return done;
        }
        assert!(Instant::now() < end, "{what}");
        std::thread::yield_now();
    }
}

// experience-orbs / 联机的经验球 / 专用服务器
#[test]
fn 专用服务器() {
    if let Some(dir) = std::env::var_os(CHILD_DIR) {
        serve(Path::new(&dir));
        return;
    }
    let dir = TempDir::new();
    std::fs::write(
        dir.0.join("server.properties"),
        concat!(
            "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=0\n",
            "online-mode=false\nwhite-list=false\nlevel-type=rmc:thick_flat\n",
            "gamemode=survival\ndifficulty=peaceful\nspawn-protection=0\nview-distance=4\n",
        ),
    )
    .expect("写入专用服务器属性");
    let homes = [TempDir::new(), TempDir::new()];
    let module = module_path!().split_once("::").expect("测试模块名").1;
    let mut server = ServerProcess::start(&dir, &format!("{module}::专用服务器"));
    let address: String = server.read();
    let mut alice = Client::join(&mut server, &address, &homes[0], "Alice");
    let mut bob = Client::join(&mut server, &address, &homes[1], "Bob");

    let teleports = [alice.c.replica.position.last_teleport(), bob.c.replica.position.last_teleport()];
    let alice_tp = server.command("tp Alice 0.5 64 0.5 0 0");
    let bob_tp = server.command("tp Bob 12.5 64 0.5");
    let ore = id_of("redstone_ore").expect("注册了红石矿");
    let set = server.command("setblock 0 65 3 minecraft:redstone_ore");
    let give = server.command("item replace entity Alice weapon.mainhand with minecraft:iron_pickaxe");
    let before = until(&format!("传送、红石矿、铁镐和生存模式没有同步：{alice_tp:?} {bob_tp:?} {set:?} {give:?}"), || {
        let state = server.tick();
        alice.frame();
        bob.frame();
        let placed = [&alice, &bob].into_iter().zip([ALICE, BOB]).zip(teleports).all(|((c, at), old)| {
            c.c.replica.position.last_teleport() != old
                && c.c.game.player.pos.distance(at) < 0.001
                && c.c.game.player.on_ground
                && c.c.game.player.mode == GameMode::Survival
                && c.st.block(ORE[0], ORE[1], ORE[2]) == Some(ore)
        });
        let ready = placed && alice.c.game.inv.selected_stack().is_some_and(|stack| stack.name() == "iron_pickaxe");
        ready.then_some(state)
    });
    assert!(!before.mined);
    let [Some(alice_xp), Some(bob_xp)] = before.xp else { panic!("服务端应有两个玩家：{before:?}") };
    assert_eq!((xp(&alice.c.game.player), xp(&bob.c.game.player)), (alice_xp, bob_xp));
    assert!(before.orbs.is_empty() && alice.orbs().is_empty() && bob.orbs().is_empty(), "挖之前没有球");

    // 开始时离矿石够远，挖掉的那一刻还碰不到球。
    (alice.c.game.player.y_rot, alice.c.game.player.x_rot) = (0.0, 0.0);
    alice.c.act(Act::Attack, true);
    let spawned = until("服务端没有收到并完成挖矿", || {
        alice.frame();
        bob.frame();
        let state = server.tick();
        state.mined.then_some(state)
    });
    alice.c.act(Act::Attack, false);
    let points: i32 = spawned.orbs.values().map(|&(value, count)| value * count).sum();
    assert!((1..=5).contains(&points), "红石矿给 1 到 5 点经验：{spawned:?}");
    assert_eq!(spawned.xp, before.xp, "挖完时还没拾取");
    let expected: BTreeMap<_, _> = spawned.orbs.iter().map(|(&key, &(value, _))| (key, value)).collect();

    // 收到同一批编号和点数之后才让服务端再走刻，免得先拾取后才检查出现。
    until("两边没有看到服务端生成的同一批经验球", || {
        alice.receive();
        bob.receive();
        (alice.orbs() == expected && bob.orbs() == expected).then_some(())
    });
    assert_eq!((xp(&alice.c.game.player), xp(&bob.c.game.player)), (alice_xp, bob_xp), "看见球时经验条还没变");

    // 几格外的球应很快飞过来，必须在 6000 刻的自然消失前因拾取移除。
    let picked = (0..200)
        .find_map(|_| {
            let state = server.tick();
            alice.frame();
            bob.frame();
            assert_eq!(state.xp[1], Some(bob_xp), "Bob 的服务端经验应始终不变");
            assert_eq!(xp(&bob.c.game.player), bob_xp, "Bob 的客户端经验应始终不变");
            let received = state.xp[0].is_some_and(|(_, _, total)| total == alice_xp.2 + points);
            (received && state.orbs.is_empty()).then_some(state)
        })
        .expect("服务端的经验球没有在 200 刻内拾取完");
    assert!(picked.mined, "服务端的矿石已经挖掉");
    until("两边没有收到经验球移除和经验条更新", || {
        alice.receive();
        bob.receive();
        assert_eq!(xp(&bob.c.game.player), bob_xp, "Bob 的客户端经验应始终不变");
        let synced = picked.xp[0] == Some(xp(&alice.c.game.player));
        (synced && alice.orbs().is_empty() && bob.orbs().is_empty()).then_some(())
    });
    drop((alice, bob));
    server.stop();
}
