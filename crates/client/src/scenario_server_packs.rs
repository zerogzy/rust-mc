//! 能力 multiplayer-screens「服务器的资源包」的场景测试（openspec 变更 server-resource-pack）。
//!
//! 不带界面，直接测 `multiplayer` 模块：真的专用服务器，包从回环地址上的一个小网站下。换贴图那一步由测试代答
//! （要显卡，见 `--ui-test multiplayer:packed --preset 原版`）。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use protocol::ClientOptions;
use server::{DedicatedServer, Tuning, WorldSetup};
use sha1::{Digest, Sha1};

use crate::multiplayer::list::{PackStatus, ServerData};
use crate::multiplayer::{Link, Multiplayer};
use crate::multiplayer_play::{WebFile, red_pack};

const LONG: Duration = Duration::from_secs(20);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("rmc-test-server-packs-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 服务器和一个客户端。字段的次序是丢掉的次序。
struct Pair {
    m: Multiplayer,
    server: DedicatedServer,
    ip: String,
    home: TempDir,
    _dir: TempDir,
}

/// 走到哪算有结果。
#[derive(Debug, PartialEq)]
enum End {
    Asked,
    /// 下好了，等游戏换上。
    Ready,
    Joined,
    Failed(String),
}

impl Pair {
    fn new(properties: &str, packs: PackStatus) -> Pair {
        let (dir, home) = (TempDir::new(), TempDir::new());
        let text = format!("server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=-1\nonline-mode=false\nwhite-list=false\nlevel-type=minecraft:flat\nview-distance=2\n{properties}\n");
        std::fs::write(dir.0.join("server.properties"), text).unwrap();
        let server = DedicatedServer::start(&dir.0, Tuning { log: false, ..Tuning::default() }, WorldSetup::plain()).unwrap_or_else(|e| panic!("{e}"));
        let ip = server.quic_addr().unwrap().to_string();
        let mut m = Multiplayer::new(home.0.clone());
        m.list.add(ServerData { packs, ..ServerData::new("甲", &ip) }, false);
        m.list.save();
        Pair { m, server, ip, home, _dir: dir }
    }

    fn join(&mut self) -> End {
        self.m.join(&self.ip, ClientOptions::new("Alice"));
        self.run()
    }

    #[track_caller]
    fn run(&mut self) -> End {
        let end = Instant::now() + LONG;
        loop {
            assert!(Instant::now() < end, "一直没有结果");
            self.server.tick();
            self.m.poll();
            if self.m.asked_pack().is_some() {
                return End::Asked;
            }
            match &self.m.link {
                Link::Failed(f) => return End::Failed(f.reason.key().unwrap_or("没有键").to_owned()),
                Link::Joined(_) => return End::Joined,
                _ if self.m.wanted_pack().is_some() => return End::Ready,
                _ => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    }

    /// 存盘的那一份里写的。
    fn saved(&self) -> PackStatus {
        Multiplayer::new(self.home.0.clone()).list.find(&self.ip).expect("列表里有它").packs
    }
}

fn web() -> WebFile {
    WebFile::start("200 OK", red_pack(), None).unwrap()
}

fn sha1(data: &[u8]) -> String {
    Sha1::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// 能力 multiplayer-screens / 需求「服务器的资源包」 / 场景「答应装」
#[test]
fn accepted_pack_is_downloaded_once_and_remembered() {
    let web = web();
    let mut p = Pair::new(&format!("resource-pack={}\nresource-pack-sha1={}", web.url, sha1(&red_pack())), PackStatus::Prompt);
    assert_eq!(p.join(), End::Asked);
    assert_eq!(web.asked.load(Ordering::Relaxed), 0, "没答应就不能下");
    p.m.answer_pack(true);
    assert_eq!(p.run(), End::Ready);
    assert!(p.server.online().is_empty(), "没换上之前不进游戏");
    let file = p.m.wanted_pack().unwrap().to_owned();
    assert_eq!(std::fs::read(&file).unwrap(), red_pack());
    assert!(assets::packs::Pack::open(&file).unwrap().is_some(), "下到的包要认得出来");
    p.m.pack_loaded(true);
    // 换上以后 `wanted_pack` 还在，看连接本身
    let end = Instant::now() + LONG;
    while !matches!(p.m.link, Link::Joined(_)) {
        assert!(Instant::now() < end, "没进游戏");
        p.server.tick();
        p.m.poll();
    }
    assert!(p.m.wanted_pack().is_some(), "玩的时候一直装着");
    p.m.leave();
    assert!(p.m.wanted_pack().is_none(), "离开就去掉");

    assert_eq!(p.saved(), PackStatus::Enabled);
    assert_eq!(p.join(), End::Ready, "第二次不问");
    assert_eq!(web.asked.load(Ordering::Relaxed), 1, "缓存里有，不再下");
}

/// 能力 multiplayer-screens / 需求「服务器的资源包」 / 场景「下载时说自己是谁」
///
/// 照 `DownloadedPackSource.createDownloadHeaders`。UUID 是账号的，不是由名字算的那个。
#[test]
fn download_request_carries_the_vanilla_headers() {
    let web = web();
    let mut p = Pair::new(&format!("resource-pack={}", web.url), PackStatus::Enabled);
    let mut options = ClientOptions::new("Alice");
    assert_eq!(options.id, protocol::Uuid::offline_player("Alice"), "没登录账号的由名字算");
    options.id = "0a1b2c3d-0000-4000-8000-00000000002a".parse().unwrap();
    p.m.join(&p.ip, options);
    assert_eq!(p.run(), End::Ready);
    let heads = web.heads.lock().unwrap().clone();
    let [head] = heads.as_slice() else { panic!("只该下一次：{heads:?}") };
    let values = |name: &str| -> Vec<&str> {
        head.lines().filter_map(|l| l.split_once(": ")).filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v).collect()
    };
    for (name, value) in [
        ("X-Minecraft-Username", "Alice"),
        ("X-Minecraft-UUID", "0a1b2c3d00004000800000000000002a"),
        ("X-Minecraft-Version", "26.3"),
        ("X-Minecraft-Version-ID", "26.3"),
        ("X-Minecraft-Pack-Format", "97.1"),
        ("User-Agent", "Minecraft Java/26.3"),
    ] {
        assert_eq!(values(name), [value], "{name}：{head}");
    }
}

/// 能力 multiplayer-screens / 需求「服务器的资源包」 / 场景「不要」
#[test]
fn declining_an_optional_pack_still_joins() {
    let web = web();
    let mut p = Pair::new(&format!("resource-pack={}", web.url), PackStatus::Prompt);
    assert_eq!(p.join(), End::Asked);
    p.m.answer_pack(false);
    assert_eq!(p.run(), End::Joined);
    assert_eq!(p.saved(), PackStatus::Disabled);
    assert_eq!(p.join(), End::Joined, "第二次不问");
    assert_eq!(web.asked.load(Ordering::Relaxed), 0);
}

/// 能力 multiplayer-screens / 需求「服务器的资源包」 / 场景「必须装的不要」
#[test]
fn declining_a_required_pack_disconnects() {
    let web = web();
    // 设成停用的，遇到必须装的也要问
    let mut p = Pair::new(&format!("resource-pack={}\nrequire-resource-pack=true", web.url), PackStatus::Disabled);
    assert_eq!(p.join(), End::Asked);
    p.m.answer_pack(false);
    assert_eq!(p.run(), End::Failed("multiplayer.requiredTexturePrompt.disconnect".into()));
    assert_eq!((p.saved(), web.asked.load(Ordering::Relaxed)), (PackStatus::Disabled, 0));
    p.m.leave();
    for _ in 0..200 {
        p.server.tick();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(p.server.online().is_empty(), "不该进去");
}

/// 能力 multiplayer-screens / 需求「服务器的资源包」 / 场景「装不上」
#[test]
fn a_pack_that_cannot_be_used_does_not_block_joining() {
    let missing = WebFile::start("404 Not Found", Vec::new(), None).unwrap();
    let huge = WebFile::start("200 OK", red_pack(), Some(262_144_001)).unwrap();
    let good = web();
    let cases = [
        ("找不到", missing.url.clone(), String::new()),
        ("太大", huge.url.clone(), String::new()),
        ("内容不对", good.url.clone(), "0".repeat(40)),
        ("不是网址", "file\\:///C\\:/pack.zip".to_owned(), String::new()),
    ];
    for (what, url, hash) in cases {
        let mut p = Pair::new(&format!("resource-pack={url}\nresource-pack-sha1={hash}\nrequire-resource-pack=true"), PackStatus::Enabled);
        assert_eq!(p.join(), End::Joined, "{what}");
        assert!(p.m.wanted_pack().is_none(), "{what}");
        let left: Vec<_> = walk(&p.home.0.join("downloads"));
        assert!(left.is_empty(), "{what}：留下了 {left:?}");
    }
    assert_eq!((missing.asked.load(Ordering::Relaxed), huge.asked.load(Ordering::Relaxed), good.asked.load(Ordering::Relaxed)), (1, 1, 1));

    // 下得到、换不上
    let mut p = Pair::new(&format!("resource-pack={}", good.url), PackStatus::Enabled);
    assert_eq!(p.join(), End::Ready);
    p.m.pack_loaded(false);
    assert_eq!(p.run(), End::Joined);
    assert!(p.m.wanted_pack().is_none());
}

/// 目录下面的全部文件。
fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().is_dir() { out.extend(walk(&e.path())) } else { out.push(e.path()) }
    }
    out
}
