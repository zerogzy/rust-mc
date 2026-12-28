//! 场景测试：单人的服务端在自己的线程上（openspec 变更 server-thread，`specs/integrated-server/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。世界是真的超平坦存档，线程是真的，时间也是真的：数刻数的按实际过了
//! 多久算，不按睡了多久。局域网来客走真的 QUIC，只用回环地址，端口由系统分配。

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use game::access::EditWorld;
use game::{Game, Out};
use glam::{DVec3, IVec3};
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::chat::ClientboundSystemChat;
use protocol::game::chunk::{ClientboundChunkBatchFinished, ClientboundLevelGenerator, ServerboundChunkBatchReceived};
use protocol::game::inventory::{ClientboundContainerSetContent, ClientboundSetCursorItem, ContainerInput, ServerboundContainerClick};
use protocol::game::login::ClientboundLogin;
use protocol::game::level::ClientboundSound;
use protocol::game::player::{ClientboundPlayerPosition, PlayerActionAction, ServerboundPlayerAction, ServerboundUseItemOn};
use protocol::game::types::{BlockHitResult, Direction, InteractionHand, ItemStack, SoundHolder};
use protocol::{ClientConnection, ClientEvent, ClientOptions, GameProfile, HANDSHAKE_VERSION, Protocols, Received};
use server::integrated::{Extras, Opening, Speakers, Started};
use server::world::session::{Create, Place};
use server::world::{StoreEdit, save};
use server::{IntegratedServer, Lan, LanOptions, WorldSetup};
use sim::Blocks;
use sim::gamerules::Difficulty;
use sim::hooks::command::Text;
use sim::hooks::{Env, ModDef, Payload, PayloadFlow, PayloadType, Registrar, build};
use sim::item::Stack;
use sim::level::{BlockEntity, kind, slot_count};
use sim::player::GameMode;
use sim::tech::wire::{Conn, Cp, Wire};
use sim::uses::Menu;
use world::chunks::ColumnEdits;
use world::light::ColumnLight;
use world::{BlockId, Identifier};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(60);
const OWNER: &str = "Player";
const GUEST: &str = "Guest";
const HOME: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const VIEW: i32 = 4;

static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

fn nap() {
    std::thread::sleep(Duration::from_millis(1));
}

fn block(name: &str) -> BlockId {
    world::id_of(name).unwrap_or_else(|| panic!("应有 {name}"))
}

/// 放存档的目录，丢掉时删掉（断言失败也算）。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-integrated-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("建不了临时目录");
        TempDir(path)
    }

    /// 从磁盘上另读一次，改过的格子里有没有这种方块。读的是抄出来的一份，不碰开着的。
    fn saved(&self, id: BlockId) -> Result<bool, String> {
        let copy = TempDir::new();
        copy_dir(&self.0.join("World"), &copy.0.join("World")).map_err(|e| e.to_string())?;
        let mut loaded = save::open(&copy.0, "World")?;
        loaded.save.finish();
        Ok(loaded.edits.values().any(|c| c.values().any(|&b| b == id)))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("临时目录删不掉：{}", self.0.display());
    }
}

/// `lock` 开着世界的那个占着，不抄。
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        if e.file_name() == "lock" {
            continue;
        }
        let to = to.join(e.file_name());
        match e.file_type()?.is_dir() {
            true => copy_dir(&e.path(), &to)?,
            false => _ = std::fs::copy(e.path(), to)?,
        }
    }
    Ok(())
}

/// 只收包的客户端：回执传送和区块，别的记下来。
struct Client {
    inner: ClientConnection,
    packets: Vec<Received>,
    reason: Option<String>,
}

impl Client {
    fn new(inner: ClientConnection) -> Client {
        Client { inner, packets: Vec::new(), reason: None }
    }

    fn step(&mut self) {
        self.inner.tick(&mut ());
        let reason = &mut self.reason;
        let mut got: Vec<Received> = Vec::new();
        self.inner.process(&mut got, |got: &mut Vec<Received>, e| match e {
            ClientEvent::Packet(p) => got.push(p),
            ClientEvent::Bundle(all) => got.extend(all),
            ClientEvent::Disconnected { reason: r, .. } => *reason = Some(r.to_string()),
            ClientEvent::Joined { .. } | ClientEvent::Reconfiguring => {}
        });
        for p in &got {
            if let Some(t) = p.get::<ClientboundPlayerPosition>() {
                let [x, y, z] = t.change.position;
                let _ = self.inner.send(protocol::game::player::ServerboundAcceptTeleportation { id: t.id, x, y, z, y_rot: t.change.y_rot, x_rot: t.change.x_rot });
            } else if p.get::<ClientboundChunkBatchFinished>().is_some() {
                let _ = self.inner.send(ServerboundChunkBatchReceived { desired_chunks_per_tick: 64.0 });
            }
        }
        self.packets.append(&mut got);
    }

    fn has<T: 'static>(&self) -> bool {
        self.packets.iter().any(|p| p.get::<T>().is_some())
    }
}

/// 房主的客户端照 `login` 里说的算地平线和虚空变暗。
#[test]
fn 告诉房主是超平坦() {
    let r = Rig::new();
    let login = r.c.packets.iter().find_map(|p| p.get::<ClientboundLogin>()).unwrap();
    assert!(login.common_player_spawn_info.is_flat);
}

/// 先丢服务端（存完档）再丢目录。
struct Rig {
    s: IntegratedServer,
    c: Client,
    extras: Receiver<Extras>,
    /// 递过来的每一份光照，按列；后来的在后面。
    lights: HashMap<(i32, i32), Vec<Arc<ColumnLight>>>,
    tops: Vec<(i32, i32, i32, BlockId)>,
    edits: HashMap<(i32, i32), Arc<ColumnEdits>>,
    payloads: Vec<(usize, i32)>,
    /// 递过来的每一张电线网里有几根。
    wires: Vec<usize>,
    speakers: Option<Speakers>,
    _ears: UdpSocket,
    dir: TempDir,
}

fn opening(dir: &TempDir, ears: &UdpSocket) -> Opening {
    let me = GameProfile::offline(OWNER);
    let mut lan = LanOptions::new(me.clone(), "World".into());
    (lan.ip, lan.announce) = (HOME, ears.local_addr().unwrap());
    Opening {
        setup: WorldSetup::plain(),
        saves: Some(dir.0.clone()),
        dir_name: "World".into(),
        new: Create { name: "World".into(), seed: 42, mode: GameMode::Creative, allow_commands: true, preset: "minecraft:flat".into(), settings: None },
        extra_packs: Vec::new(),
        debug: None,
        place: Place::Last,
        time: Some(6000.0),
        view: VIEW,
        sim_radius: VIEW,
        far: 1024,
        me,
        client: Arc::default(),
        lan: Some(Lan::new(lan)),
    }
}

impl Rig {
    fn new() -> Rig {
        Rig::open(TempDir::new())
    }

    /// 开世界，等房主站到地上。
    fn open(dir: TempDir) -> Rig {
        Rig::open_with(dir, WorldSetup::plain())
    }

    fn open_with(dir: TempDir, setup: WorldSetup) -> Rig {
        let ears = UdpSocket::bind((HOME, 0)).unwrap();
        let Started { server, connection, extras, .. } = IntegratedServer::start(Opening { setup, ..opening(&dir, &ears) }).unwrap_or_else(|e| panic!("开不了：{e}"));
        let mut r = Rig { s: server, c: Client::new(connection), extras, lights: HashMap::new(), tops: Vec::new(), edits: HashMap::new(), payloads: Vec::new(), wires: Vec::new(), speakers: None, _ears: ears, dir };
        r.with(|g, _| g.lv.difficulty = Difficulty::Peaceful);
        r.wait("房主进到世界里", |r| r.c.has::<ClientboundLogin>() && r.c.has::<ClientboundPlayerPosition>() && r.with(|g, w| g.ready(&*w) && w.lit()));
        r
    }

    #[track_caller]
    fn with<R: Send + 'static>(&self, f: impl FnOnce(&mut Game, &mut StoreEdit) -> R + Send + 'static) -> R {
        self.s.with(f).expect("服务端的线程还在")
    }

    #[track_caller]
    fn wait(&mut self, what: &str, mut done: impl FnMut(&mut Rig) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            self.c.step();
            self.take_extras();
            self.s.wake();
            if done(self) {
                return;
            }
            assert!(Instant::now() < end, "等不到：{what}；断开的原因：{:?}", self.c.reason);
            nap();
        }
    }

    fn take_extras(&mut self) {
        for e in self.extras.try_iter() {
            for l in e.lights {
                self.lights.entry(l.col).or_default().push(l.light);
            }
            self.tops.extend(e.tops);
            self.edits.extend(e.edits);
            self.speakers = e.speakers.or(self.speakers.take());
            self.wires.extend(e.wires.map(|n| n.iter().count()));
            self.payloads.extend(e.payloads.iter().map(|(kind, v)| (*kind, *v.downcast_ref::<i32>().unwrap())));
        }
    }

    /// 递过来的最新一份光照里，这一格的方块光。
    fn glow(&self, [x, y, z]: [i32; 3]) -> Option<u16> {
        let light = self.lights.get(&(x >> 4, z >> 4))?.last()?;
        Some(light.get((x & 15) as usize, y, (z & 15) as usize) & 15)
    }

    /// 世界走到第几刻了，那边报数时是什么时候。
    fn clock(&self) -> (u64, Instant) {
        self.with(|g, _| (g.lv.time, Instant::now()))
    }

    fn put(&self, at: [i32; 3], name: &'static str) {
        assert!(self.with(move |_, w| w.apply(&[(at, block(name))])), "前提：{name} 放得下");
    }
}

/// 从 `a` 到 `b` 走的刻数，是按 `rate` 该走的几倍。
fn pace(a: (u64, Instant), b: (u64, Instant), rate: f64) -> f64 {
    (b.0 - a.0) as f64 / (b.1 - a.1).as_secs_f64() / rate
}

// integrated-server / 世界在自己的线程上走 / 不出帧也走
#[test]
fn 不出帧也走() {
    let r = Rig::new();
    let a = r.clock();
    std::thread::sleep(Duration::from_secs(1));
    let p = pace(a, r.clock(), 20.0);
    assert!((0.75..=1.25).contains(&p), "是每秒 20 刻的 {p:.2} 倍");
}

// integrated-server / 世界在自己的线程上走 / 客户端不等世界
#[test]
fn 客户端不等世界() {
    let mut r = Rig::new();
    let busy = Arc::new(AtomicBool::new(false));
    let (s, c, b) = (&r.s, &mut r.c, busy.clone());
    let quickest = std::thread::scope(|scope| {
        scope.spawn(move || {
            s.with(move |_, _| {
                b.store(true, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(200));
                b.store(false, Ordering::SeqCst);
            })
        });
        let end = Instant::now() + LONG;
        while !busy.load(Ordering::SeqCst) {
            assert!(Instant::now() < end, "那一段一直没有跑");
            std::hint::spin_loop();
        }
        let mut quickest = None;
        while busy.load(Ordering::SeqCst) {
            let t = Instant::now();
            c.step();
            s.wake();
            // 收完那边还忙着才算：收的时候没有等它
            if busy.load(Ordering::SeqCst) {
                quickest = Some(quickest.unwrap_or(Duration::MAX).min(t.elapsed()));
            }
        }
        quickest
    });
    assert!(quickest.is_some_and(|t| t < Duration::from_millis(20)), "收一次包要 {quickest:?}");
}

// integrated-server / 世界在自己的线程上走 / 刻速
#[test]
fn 刻速() {
    let r = Rig::new();
    r.with(|g, _| g.lv.tick.set_rate(100.0));
    let a = r.clock();
    std::thread::sleep(Duration::from_secs(1));
    let p = pace(a, r.clock(), 100.0);
    assert!((0.75..=1.25).contains(&p), "是每秒 100 刻的 {p:.2} 倍");
}

// integrated-server / 世界在自己的线程上走 / 冲刺完了说结果
#[test]
fn 冲刺完了说结果() {
    let mut r = Rig::new();
    let said = |r: &Rig| r.c.packets.iter().filter_map(|p| p.get::<ClientboundSystemChat>()).filter(|c| format!("{:?}", c.content).contains("commands.tick.sprint.report")).count();
    assert_eq!(said(&r), 0, "前提：还没冲刺过");
    let time = r.with(|g, _| {
        g.lv.tick.request_sprint(200);
        g.lv.time as i64
    });
    r.wait("结果说在聊天栏里", |r| said(r) > 0);
    assert!(r.with(|g, _| g.lv.time as i64) >= time + 200, "200 刻都走了");
    assert_eq!(said(&r), 1, "只说一次");
}

// integrated-server / 世界在自己的线程上走 / 开不了
#[test]
fn 开不了() {
    let dir = TempDir::new();
    std::fs::create_dir_all(dir.0.join("World")).unwrap();
    std::fs::write(dir.0.join("World").join("world.json"), "不是 JSON").unwrap();
    let ears = UdpSocket::bind((HOME, 0)).unwrap();
    // `start` 返回之前等线程结束了
    let Err(why) = IntegratedServer::start(opening(&dir, &ears)) else { panic!("坏的存档不该打得开") };
    assert!(why.contains("world.json"), "要说明是哪个文件：{why}");
    assert_eq!(std::fs::read(dir.0.join("World").join("world.json")).unwrap(), "不是 JSON".as_bytes(), "坏的文件不该动");
}

// integrated-server / 两刻之间办包 / 点格子
// net-inventory / 点击由服务端结算 / 在自己的线程上不等下一刻
#[test]
fn 点格子() {
    let mut r = Rig::new();
    let at = IVec3::new(0, 66, 2);
    let menu = r.with(move |g, w| {
        let id = block("chest");
        w.apply(&[(at.to_array(), id)]);
        let mut items = vec![None; slot_count(id)];
        items[0] = Stack::named("stone", 64);
        g.lv.restore(at, kind(id), BlockEntity { items, ..Default::default() });
        g.place(DVec3::new(0.5, 66.0, 0.5), 0.0, 0.0);
        g.open_menu(Menu::Chest(at, None), id, w);
        g.lv.tick.set_rate(1.0);
        g.menu.id
    });
    assert_ne!(menu, 0, "前提：打开了");
    // 箱子的内容在走完一刻时发，收到就点：下一刻在一秒以后
    let content = |r: &Rig| r.c.packets.iter().rev().filter_map(|p| p.get::<ClientboundContainerSetContent>()).find(|c| c.container_id == menu).map(|c| c.state_id);
    r.wait("收到箱子的内容", |r| content(r).is_some());
    // 编号旧了会整份重发，不是单格
    let state_id = content(&r).unwrap();
    r.c.packets.clear();
    let t = Instant::now();
    let click = ServerboundContainerClick { container_id: menu, state_id, slot_num: 0, button_num: 0, container_input: ContainerInput::Pickup, changed_slots: Vec::new(), carried_item: ItemStack::EMPTY };
    r.c.inner.send(click).unwrap_or_else(|e| panic!("发不出去：{e:?}"));
    r.s.wake();
    while !r.c.has::<ClientboundSetCursorItem>() {
        r.c.step();
        assert!(t.elapsed() < Duration::from_millis(200), "等了 {:?} 还没有结果", t.elapsed());
        nap();
    }
    let (slot, carried) = r.with(move |g, _| (g.lv.entities[&at].items[0], g.inv.carried));
    assert_eq!((slot, carried), (None, Stack::named("stone", 64)));
}

// integrated-server / 暂停 / 停住再接着走
#[test]
fn 停住再接着走() {
    let r = Rig::new();
    r.s.pause(true);
    let stopped = r.clock().0;
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(r.clock().0, stopped, "停着时不走");
    r.s.pause(false);
    let a = r.clock();
    std::thread::sleep(Duration::from_millis(300));
    let b = r.clock();
    let due = (b.1 - a.1).as_secs_f64() * 20.0;
    assert!(b.0 > a.0, "接着走");
    assert!((b.0 - a.0) as f64 <= due + 2.0, "走了 {} 刻，该走 {due:.1} 刻，停着的不该补", b.0 - a.0);
}

// integrated-server / 暂停 / 停的时候存盘
#[test]
fn 停的时候存盘() {
    let mut r = Rig::new();
    // 新建的世界马上存一次，后台在写：这时抄，列出来的 `.tmp` 会改了名找不到。`world.json` 最后写，有了它就都写完了
    r.wait("新建的世界存好", |r| r.dir.0.join("World").join("world.json").exists());
    assert_eq!(r.dir.saved(block("gold_block")), Ok(false), "前提：还没有");
    r.put([1, 70, 1], "gold_block");
    r.s.pause(true);
    // 后台在写，抄到一半的读不出来，再抄；自动存要 20 秒，等不到那时候
    let end = Instant::now() + Duration::from_secs(10);
    while r.dir.saved(block("gold_block")) != Ok(true) {
        assert!(Instant::now() < end, "停下以后没有存");
        r.c.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

// integrated-server / 暂停 / 开放着
#[test]
fn 开放着() {
    let r = Rig::new();
    r.with(|g, _| g.publish(0)).expect("应能开放");
    r.s.pause(true);
    let a = r.clock().0;
    std::thread::sleep(Duration::from_millis(500));
    assert!(r.clock().0 > a + 3, "开放着不停");
}

// integrated-server / 关闭时先存完 / 关了再开
#[test]
fn 关了再开() {
    let r = Rig::new();
    r.put([1, 70, 1], "gold_block");
    let at = DVec3::new(6.5, 66.0, -3.5);
    r.with(move |g, _| {
        g.player.flying = true;
        g.place(at, 30.0, 10.0);
        g.inv.items[3] = Stack::named("diamond", 5);
    });
    let Rig { s, dir, .. } = r;
    s.close();
    assert_eq!(dir.saved(block("gold_block")), Ok(true), "返回时已经写完");

    let r = Rig::open(dir);
    let (pos, item) = r.with(|g, _| (g.player.pos, g.inv.items[3]));
    assert!((pos - at).length() < 1e-6, "在 {pos}");
    assert_eq!(item, Stack::named("diamond", 5));
    assert_eq!(r.with(|_, w| w.block(1, 70, 1)), block("gold_block"));
}

// integrated-server / 关闭时先存完 / 有来客
#[test]
fn 有来客() {
    let mut r = Rig::new();
    let port = r.with(|g, _| g.publish(0)).expect("应能开放");
    let address = Address { scheme: Scheme::Quic, host: HOME.to_string(), port, path: "".into() };
    let mut config = ClientConfig::new(HANDSHAKE_VERSION);
    config.quic_timeout = LONG;
    let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
    let connection = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果").unwrap_or_else(|e| panic!("来客连不上：{e}"));
    let mut guest = Client::new(ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), ClientOptions::new(GUEST)));
    r.wait("来客进到世界里", |r| {
        guest.step();
        assert_eq!(guest.reason, None, "没进世界就断开了");
        guest.has::<ClientboundLogin>() && r.with(|g, _| g.ids().len()) == 2
    });
    // 他凭这个画远景；本地玩家的地形直接递过去，不用发
    r.wait("来客拿到地形是怎么来的", |_| {
        guest.step();
        guest.has::<ClientboundLevelGenerator>()
    });
    assert!(!r.c.has::<ClientboundLevelGenerator>());

    let Rig { s, dir, .. } = r;
    s.close();
    let end = Instant::now() + LONG;
    while guest.reason.is_none() {
        assert!(Instant::now() < end, "来客一直没有断开");
        guest.step();
        nap();
    }
    assert_eq!(guest.reason.as_deref(), Some("multiplayer.disconnect.server_shutdown"));
    let mut loaded = save::open(&dir.0, "World").unwrap();
    assert!(loaded.save.player(GameProfile::offline(GUEST).id).unwrap().is_some(), "他的存档写好了");
    loaded.save.finish();
    UdpSocket::bind((HOME, port)).expect("端口放掉了");
}

// integrated-server / 单人的光照和远景 / 同一份光照。两刻之间改的方块也要重算
#[test]
fn 同一份光照() {
    let mut r = Rig::new();
    let same = |r: &Rig| {
        let theirs = r.with(|_, w| w.lights().column(0, 0)).expect("前提：服务端算好了");
        r.lights.get(&(0, 0)).and_then(|all| all.last()).is_some_and(|mine| Arc::ptr_eq(mine, &theirs))
    };
    r.wait("脚下这一列的光照递过来", |r| r.lights.contains_key(&(0, 0)));
    assert!(same(&r), "是服务端的那一份");
    let near = [5, 80, 6];
    assert_eq!(r.glow(near), Some(0), "前提：原来没有光源");

    r.with(|g, _| g.lv.tick.set_rate(1.0));
    r.put([5, 80, 5], "jack_o_lantern");
    r.wait("放了南瓜灯以后的光照",|r| r.glow(near) == Some(14));
    assert!(same(&r), "还是服务端的那一份");
}

// integrated-server / 单人的光照和远景 / 远处看得到改动
#[test]
fn 远处看得到改动() {
    let mut r = Rig::new();
    let list: Vec<_> = (66..86).map(|y| ([3, y, 3], block("stone"))).collect();
    assert!(r.with(move |_, w| w.apply(&list)), "前提：石柱放得下");
    r.wait("石柱的地表变化", |r| r.tops.contains(&(3, 3, 85, block("stone"))));
    // 地图画的是改动本身
    let known = |r: &Rig| r.edits.get(&(0, 0)).is_some_and(|e| e.values().filter(|&&b| b == block("stone")).count() == 20);
    r.wait("这一列的改动", |r| known(r));

    let Rig { s, dir, .. } = r;
    s.close();
    let mut r = Rig::open(dir);
    assert!(known(&r), "再开时一开始就给");
    r.wait("存档里的石柱的地表变化", |r| r.tops.contains(&(3, 3, 85, block("stone"))));
}

// integrated-server / 单人的电线 / 接上和拆掉一根
#[test]
fn 接上和拆掉一根() {
    let mut r = Rig::new();
    assert!(r.wires.is_empty(), "一根都没有，不用递");
    let end = |x| Cp::new(IVec3::new(x, 70, 0), 0);
    let wire = r.with(move |g, _| g.lv.wirenet.add(Conn::new(Wire::Copper, end(0), end(5), DVec3::splat(0.5), DVec3::splat(0.5))));
    r.wait("有一根的网", |r| !r.wires.is_empty());
    assert_eq!(r.wires, [1]);
    // 没变的几刻里收不到
    let (from, _) = r.clock();
    r.wait("再走 5 刻", |r| r.clock().0 >= from + 5);
    assert_eq!(r.wires, [1]);
    assert!(r.with(move |g, _| g.lv.wirenet.remove(wire).is_some()), "前提：拆得掉");
    r.wait("没有线的网", |r| r.wires.len() > 1);
    assert_eq!(r.wires, [1, 0]);
}

static PING: OnceLock<Payload<i32>> = OnceLock::new();
/// 服务端的处理器在哪个线程上收到了什么。
static HEARD: Mutex<Vec<(i32, Option<String>)>> = Mutex::new(Vec::new());

fn init_ping(r: &mut Registrar) {
    let t = PayloadType {
        name: Identifier::AIR,
        version: "1".into(),
        optional: true,
        at_once: false,
        flow: PayloadFlow::Both,
        encode: Arc::new(|_| Err("同进程的不该编码".into())),
        decode: Arc::new(|_| Err("同进程的不该解码".into())),
        on_server: Some(Box::new(|v, _, _| HEARD.lock().unwrap().push((*v.downcast_ref::<i32>().unwrap(), std::thread::current().name().map(String::from))))),
        on_client: Some(Box::new(|_| {})),
    };
    let _ = PING.set(r.payload_type("ping", t));
}

static PINGS: ModDef = ModDef { id: "rmc_test_ping", deps: &[], init: init_ping };

// integrated-server / 模组的消息 / 两个方向
#[test]
fn 模组的消息() {
    let hooks = Arc::new(build(&[&PINGS], &Env::default()).unwrap());
    let mut r = Rig::open_with(TempDir::new(), WorldSetup { hooks, ..WorldSetup::plain() });
    let ping = PING.get().unwrap();
    ping.send_to_server(7);
    r.wait("服务端收到", |_| !HEARD.lock().unwrap().is_empty());
    assert_eq!(*HEARD.lock().unwrap(), [(7, Some("server".to_string()))], "在服务端的线程上处理");
    r.with(|_, _| PING.get().unwrap().send_to_all_players(8));
    r.wait("递给客户端", |r| !r.payloads.is_empty());
    assert_eq!(r.payloads, [(0, 8)]);
}

/// 快捷栏上方收到过的话。
fn overlays(r: &Rig) -> Vec<String> {
    r.c.packets.iter().filter_map(|p| p.get::<ClientboundSystemChat>()).filter(|c| c.overlay).filter_map(|c| c.content.key().map(String::from)).collect()
}

/// 站在 (0, 66, 0)，前面 (0, 66, 2) 放一个方块，手里拿着 `held`。
fn facing(r: &Rig, name: &'static str, held: Stack) -> [i32; 3] {
    let at = [0, 66, 2];
    r.put(at, name);
    r.put([0, 65, 0], "stone");
    r.with(move |g, _| {
        g.player.mode = GameMode::Survival;
        g.place(DVec3::new(0.5, 66.0, 0.5), 0.0, 0.0);
        (g.inv.selected, g.inv.items[0]) = (0, Some(held));
    });
    at
}

// integrated-server / 只有权威一侧知道的反馈 / 快捷栏上方的提示
#[test]
fn 提示() {
    let mut r = Rig::new();
    r.with(|g, _| {
        g.out.push(Out::Say("block.minecraft.set_spawn", Vec::new()));
        g.hands_on.note = Some(Text::translatable("rmc.test", &[]));
    });
    r.wait("引擎的和模组的都到了", |r| ["block.minecraft.set_spawn", "rmc.test"].iter().all(|k| overlays(r).contains(&k.to_string())));

    // 手里的东西自己说的话
    let at = facing(&r, "pot", Stack::named("stone", 1).unwrap());
    let location = [at[0] as f64 + 0.5, at[1] as f64 + 0.1, at[2] as f64];
    let hit_result = BlockHitResult { block_pos: at, direction: Direction::North, location, inside: false, world_border_hit: false };
    r.c.inner.send(ServerboundUseItemOn { hand: InteractionHand::MainHand, hit_result, sequence: 1 }).unwrap_or_else(|e| panic!("发不出去：{e:?}"));
    r.wait("锅说要先点灶", |r| overlays(r).contains(&"tip.kaleidoscope_cookery.pot.need_lit_stove".to_string()));
}

// integrated-server / 只有权威一侧知道的反馈 / 铲子用坏了
#[test]
fn 用坏的声音() {
    let mut r = Rig::new();
    let shovel = Stack::named("wooden_shovel", 1).unwrap();
    let at = facing(&r, "dirt", Stack { damage: shovel.durability() - 1, ..shovel });
    let dig = |r: &mut Rig, action| {
        let packet = ServerboundPlayerAction { action, pos: at, direction: Direction::North, sequence: 1 };
        r.c.inner.send(packet).unwrap_or_else(|e| panic!("发不出去：{e:?}"));
    };
    dig(&mut r, PlayerActionAction::StartDestroyBlock);
    r.s.wake();
    let from = r.clock().0;
    r.wait("够挖一格土了", |r| r.clock().0 > from + 20);
    dig(&mut r, PlayerActionAction::StopDestroyBlock);
    r.wait("听到铲子坏了", |r| {
        r.c.packets.iter().filter_map(|p| p.get::<ClientboundSound>()).any(|s| matches!(&s.sound, SoundHolder::Direct { location, .. } if location.as_str().ends_with("entity.item.break")))
    });
    assert_eq!(r.with(|g, _| g.inv.items[0]), None, "前提：坏掉了");
}

// integrated-server / 只有权威一侧知道的反馈 / 电脑的声音
#[test]
fn 电脑的声音() {
    let mut r = Rig::new();
    let at = DVec3::new(3.5, 70.0, 4.5);
    let id = r.with(move |g, _| g.lv.cc_pocket_use(&mut Stack::named("system_pocket_computer", 1).unwrap(), at));
    r.wait("说了电脑在哪", |r| r.speakers.as_ref().is_some_and(|s| s.at == [(id, at)]));
    let shared = r.speakers.as_ref().unwrap().shared.clone();
    r.wait("拿到的就是那台电脑的", |_| shared.lock().unwrap().computers.contains_key(&id));
}

// integrated-server / 服务端出错不带走客户端 / 一刻里 panic
#[test]
fn 一刻里出错() {
    let mut r = Rig::new();
    r.put([1, 70, 1], "gold_block");
    r.s.pause(true);
    r.wait("存过一次", |r| r.dir.saved(block("gold_block")) == Ok(true));
    r.put([2, 70, 2], "diamond_block");
    assert_eq!(r.s.with(|_, _| -> () { panic!("测试里故意的") }), None);
    let end = Instant::now() + LONG;
    while r.c.reason.is_none() {
        assert!(Instant::now() < end, "客户端一直没有断开");
        r.c.step();
        nap();
    }
    let why = r.c.reason.clone().unwrap();
    assert!(why.contains("测试里故意的"), "要写明原因：{why}");
    let Rig { s, dir, .. } = r;
    s.close();
    assert_eq!((dir.saved(block("gold_block")), dir.saved(block("diamond_block"))), (Ok(true), Ok(false)), "还是上一次存的");
}
