//! 场景测试：多人游戏的几页（openspec 变更 multiplayer-screens，specs/multiplayer-screens/spec.md）。
//!
//! 鼠标点的是界面上真的位置，走 `Menu::mouse_down`、`Menu::key`；服务器是进程里真的专用服务器，走真的 QUIC。
//! 只用回环地址，端口由系统分配。不带界面的那些在 `scenario_multiplayer.rs`。
//! 没有语言文件，译文就是键名。

use super::*;
use crate::multiplayer::connect::Step;
use crate::multiplayer::list::{ServerData, ServerList};
use crate::multiplayer::pinger::Pinged;
use crate::multiplayer::{Link, Multiplayer};
use protocol::Component;
use server::{DedicatedServer, Tuning, WorldSetup};
use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
pub(super) const LONG: Duration = Duration::from_secs(20);
/// 解析不了的地址：不碰网络，马上失败。
const BAD: &str = "a b";

// ---------------------------------------------------------------- 准备

/// 测试自己的临时目录，丢掉就删。要比服务器、界面先建，这样它们先丢。
pub(super) struct TempDir(PathBuf);

impl TempDir {
    pub(super) fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-multiplayer-screens-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    /// 存好了这些服务器的客户端目录：（名字，地址）。
    pub(super) fn with(servers: &[(&str, &str)]) -> TempDir {
        let dir = TempDir::new();
        dir.append(servers);
        dir
    }

    fn list(&self) -> ServerList {
        ServerList::load(self.0.join("servers.json"))
    }

    fn append(&self, servers: &[(&str, &str)]) {
        let mut list = self.list();
        for &(name, ip) in servers {
            list.add(ServerData::new(name, ip), false);
        }
        list.save();
    }

    /// 文件里存着的，按次序。
    pub(super) fn saved(&self) -> Vec<(String, String)> {
        entries(&self.list())
    }

    /// 专用服务器的目录：只听回环上的 QUIC，超平坦（没有官方 jar 只开得了它），视距取最小的，少加载些用不着的。
    fn server(port: u16, white_list: bool) -> TempDir {
        let dir = TempDir::new();
        let text = format!("server-ip=127.0.0.1\nserver-port={port}\nrmc-websocket-port=-1\nonline-mode=false\nwhite-list={white_list}\nlevel-type=minecraft:flat\nview-distance=2\n");
        std::fs::write(dir.0.join("server.properties"), text).unwrap();
        dir
    }

    fn try_start(&self) -> Result<DedicatedServer, server::StartError> {
        DedicatedServer::start(&self.0, Tuning { log: false, ..Tuning::default() }, WorldSetup::plain())
    }

    fn start(&self) -> DedicatedServer {
        self.try_start().unwrap_or_else(|e| panic!("服务器起不来：{e}"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn entries(list: &ServerList) -> Vec<(String, String)> {
    list.servers().iter().map(|s| (s.name.clone(), s.ip.clone())).collect()
}

pub(super) fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter().map(|&(name, ip)| (name.to_owned(), ip.to_owned())).collect()
}

/// 每毫秒看一次，一直不成就失败。
#[track_caller]
pub(super) fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + LONG;
    while !done() {
        assert!(Instant::now() < end, "等不到：{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 一个不出声的地址：套接字占着端口、从不回答。
pub(super) fn silent() -> (UdpSocket, String) {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let address = format!("quic://{}", socket.local_addr().unwrap());
    (socket, address)
}

fn address(server: &DedicatedServer) -> String {
    server.quic_addr().expect("没有听 QUIC").to_string()
}

fn online(server: &DedicatedServer) -> Vec<String> {
    server.online().into_iter().map(|p| p.name).collect()
}

/// 从标题画面开始的界面。
pub(super) struct Ui {
    pub(super) g: Gui,
    pub(super) o: Options,
    pub(super) m: Menu,
}

impl Ui {
    pub(super) fn new(dir: &TempDir) -> Ui {
        let mut g = Gui::new(None, None, "zh_cn");
        g.resize(1280, 720);
        g.multiplayer = Some(Multiplayer::new(dir.0.clone()));
        let o = Options::default();
        let m = Menu::title(&mut g, &o, false);
        Ui { g, o, m }
    }

    /// 已经打开了列表页。
    fn at_list(dir: &TempDir) -> Ui {
        let mut ui = Ui::new(dir);
        ui.click(Do::Open(Page::Servers));
        assert_eq!(ui.page(), Page::Servers);
        ui
    }

    pub(super) fn mp(&self) -> &Multiplayer {
        self.g.multiplayer.as_ref().unwrap()
    }

    /// 一帧：先取网络的结果，再重摆，像 main.rs 的 `dress`。
    pub(super) fn frame(&mut self) {
        self.g.multiplayer.as_mut().unwrap().poll();
        self.m.layout(&mut self.g, &self.o);
    }

    /// 过一帧以后在哪一页。
    pub(super) fn page(&mut self) -> Page {
        self.frame();
        self.m.page()
    }

    /// 控件能不能点；没有这个控件是 `None`。
    pub(super) fn active(&mut self, id: Do) -> Option<bool> {
        self.frame();
        self.m.widgets.iter().find(|w| w.id == id).map(|w| w.active)
    }

    #[track_caller]
    fn rect(&mut self, id: Do) -> [f32; 4] {
        self.frame();
        let page = self.m.page();
        let w = self.m.widgets.iter().find(|w| w.id == id).unwrap_or_else(|| panic!("{page:?} 上没有 {id:?}"));
        assert!(w.active, "{page:?} 上的 {id:?} 是灰的");
        self.m.rect(w)
    }

    pub(super) fn press(&mut self, x: f32, y: f32) {
        self.g.mouse = (x, y);
        // 和上一次隔得久，不算双击
        self.m.last_click = None;
        self.m.mouse_down(&mut self.g, &mut self.o, 0, false);
        self.m.mouse_up();
    }

    #[track_caller]
    pub(super) fn click(&mut self, id: Do) {
        let [x, y, w, h] = self.rect(id);
        self.press(x + w / 2.0, y + h / 2.0);
    }

    /// 点第 `i` 行图标上的一处；图标是 32×32。
    #[track_caller]
    fn click_icon(&mut self, i: usize, dx: f32, dy: f32) {
        let [x, y, ..] = self.rect(Do::Server(i));
        self.press(x + 2.0 + dx, y + 2.0 + dy);
    }

    pub(super) fn key_with(&mut self, code: KeyCode, text: Option<&str>, shift: bool, ctrl: bool) {
        self.m.key(&mut self.g, &mut self.o, code, text, shift, ctrl, false, &mut || None);
    }

    pub(super) fn key(&mut self, code: KeyCode) {
        self.key_with(code, None, false, false);
    }

    /// 在有焦点的框里全选，换成这些字。
    pub(super) fn fill(&mut self, text: &str) {
        self.key_with(KeyCode::KeyA, None, false, true);
        self.key(KeyCode::Backspace);
        for c in text.chars() {
            // 哪个键不要紧，框里认的是字
            self.key_with(KeyCode::KeyZ, Some(&c.to_string()), false, false);
        }
    }

    /// 从列表页走直接连接。
    #[track_caller]
    fn connect(&mut self, address: &str) {
        self.click(Do::Open(Page::Direct));
        self.fill(address);
        self.click(Do::DirectJoin);
    }

    /// 推进服务器和界面，直到连接页换成 `want`。
    #[track_caller]
    fn until(&mut self, server: &mut DedicatedServer, want: Page) {
        wait("连接有结果", || {
            server.tick();
            let page = self.page();
            assert!(page == want || page == Page::Connecting, "走到了 {page:?}：{}", self.text());
            page == want
        });
    }

    /// 页面上的字，接在一起（折行的也接回来）。
    pub(super) fn text(&self) -> String {
        self.m.widgets.iter().filter(|w| matches!(w.kind, Kind::Text(..))).map(|w| w.label.as_str()).collect()
    }

    /// 列表里各行的名字，按次序。
    pub(super) fn names(&self) -> Vec<&str> {
        self.mp().list.servers().iter().map(|s| s.name.as_str()).collect()
    }
}

/// 连服务器时报的是玩家自己的设置，不是协议的默认值（视距默认 2）。
#[test]
fn joining_tells_the_players_own_settings() {
    let mut ui = Ui::new(&TempDir::new());
    (ui.o.render_distance, ui.o.language) = (17, "ja_jp".into());
    let told = super::servers::client_options(&ui.g, &ui.o).information;
    assert_eq!((told.view_distance, told.language.as_str()), (17, "ja_jp"));
    // `HumanoidArm`：0 左手，1 右手
    assert_eq!((told.main_hand, told.particle_status), (1, 0));
    (ui.o.main_hand, ui.o.particles) = (crate::options::MainHand::Left, 2);
    let told = super::servers::client_options(&ui.g, &ui.o).information;
    assert_eq!((told.main_hand, told.particle_status), (0, 2));
}

/// 要选中一行才能点的按钮。
const NEED_ROW: [Do; 3] = [Do::JoinServer, Do::Open(Page::EditServer), Do::Open(Page::DeleteServer)];

// ---------------------------------------------------------------- 列表页

/// 能力 multiplayer-screens / 需求「服务器列表」：从标题画面进来，没选中时加入、编辑、删除是灰的
#[test]
fn buttons_follow_the_selection() {
    let (_socket, ip) = silent();
    let dir = TempDir::with(&[("甲", &ip), ("乙", &ip)]);
    let mut ui = Ui::new(&dir);
    assert_eq!(ui.page(), Page::Title);
    ui.click(Do::Open(Page::Servers));
    assert_eq!(ui.page(), Page::Servers);
    assert_eq!(ui.names(), ["甲", "乙"]);
    for id in NEED_ROW {
        assert_eq!(ui.active(id), Some(false), "还没选中，{id:?} 要是灰的");
    }
    for id in [Do::Open(Page::Direct), Do::Open(Page::AddServer), Do::RefreshServers, Do::Back] {
        assert_eq!(ui.active(id), Some(true), "{id:?} 一直能点");
    }

    ui.click(Do::Server(1));
    assert_eq!(ui.m.server, Some(1));
    for id in NEED_ROW {
        assert_eq!(ui.active(id), Some(true), "选中了，{id:?} 要能点");
    }

    ui.click(Do::Back);
    assert_eq!(ui.page(), Page::Title);
    // 重新打开没有选中的；Esc 也能回去
    ui.click(Do::Open(Page::Servers));
    assert_eq!(ui.active(Do::JoinServer), Some(false));
    ui.key(KeyCode::Escape);
    assert_eq!(ui.page(), Page::Title);
}

/// 能力 multiplayer-screens / 需求「服务器列表」：走界面添加、编辑、删除，列表和文件跟着变，取消不变
#[test]
fn add_edit_and_delete_through_the_screens() {
    let (_a, first) = silent();
    let (_b, second) = silent();
    let dir = TempDir::new();
    let mut ui = Ui::at_list(&dir);
    #[track_caller]
    fn check(ui: &Ui, dir: &TempDir, want: &[(&str, &str)]) {
        assert_eq!(entries(&ui.mp().list), pairs(want), "列表");
        assert_eq!(dir.saved(), pairs(want), "servers.json");
    }

    // 添加：先在名字框里打字，再点地址框
    ui.click(Do::Open(Page::AddServer));
    assert_eq!(ui.page(), Page::AddServer);
    ui.fill("甲");
    assert_eq!(ui.active(Do::SaveServer), Some(false), "地址是空的");
    ui.click(Do::Field(Field::ServerIp));
    ui.fill(BAD);
    assert_eq!(ui.active(Do::SaveServer), Some(false), "地址不合法");
    ui.fill(&first);
    assert_eq!(ui.active(Do::SaveServer), Some(true));
    // 取消不变
    ui.click(Do::Back);
    assert_eq!(ui.page(), Page::Servers);
    check(&ui, &dir, &[]);

    // 上次没存的字不留着
    ui.click(Do::Open(Page::AddServer));
    ui.frame();
    assert_eq!((ui.m.server_name.text(), ui.m.server_ip.text()), (String::new(), String::new()));
    ui.fill("甲");
    ui.click(Do::Field(Field::ServerIp));
    ui.fill(&first);
    ui.click(Do::SaveServer);
    assert_eq!(ui.page(), Page::Servers);
    check(&ui, &dir, &[("甲", &first)]);

    // 编辑：框里是原来的
    ui.click(Do::Server(0));
    ui.click(Do::Open(Page::EditServer));
    assert_eq!(ui.page(), Page::EditServer);
    assert_eq!((ui.m.server_name.text(), ui.m.server_ip.text()), ("甲".to_owned(), first.clone()));
    ui.fill("乙");
    ui.key(KeyCode::Escape);
    assert_eq!(ui.page(), Page::Servers);
    check(&ui, &dir, &[("甲", &first)]);

    ui.click(Do::Open(Page::EditServer));
    ui.fill("乙");
    ui.click(Do::Field(Field::ServerIp));
    ui.fill("");
    assert_eq!(ui.active(Do::SaveServer), Some(false), "地址清空了");
    ui.fill(&second);
    ui.click(Do::SaveServer);
    assert_eq!(ui.page(), Page::Servers);
    check(&ui, &dir, &[("乙", &second)]);
    assert_eq!(ui.m.server, Some(0), "编辑完还选着它");

    // 删除要确认
    ui.click(Do::Open(Page::DeleteServer));
    assert_eq!(ui.page(), Page::DeleteServer);
    assert!(ui.text().contains("selectServer.deleteQuestion"), "{}", ui.text());
    ui.click(Do::Back);
    assert_eq!(ui.page(), Page::Servers);
    check(&ui, &dir, &[("乙", &second)]);
    ui.click(Do::Open(Page::DeleteServer));
    ui.click(Do::DeleteServer);
    assert_eq!(ui.page(), Page::Servers);
    check(&ui, &dir, &[]);
    for id in NEED_ROW {
        assert_eq!(ui.active(id), Some(false), "删掉以后没有选中的，{id:?} 要是灰的");
    }
}

/// 名字空着时存成默认的名字，照 `ManageServerScreen.onAdd`
#[test]
fn empty_name_becomes_the_default_name() {
    let (_socket, ip) = silent();
    let dir = TempDir::new();
    let mut ui = Ui::at_list(&dir);
    ui.click(Do::Open(Page::AddServer));
    ui.click(Do::Field(Field::ServerIp));
    ui.fill(&ip);
    ui.click(Do::SaveServer);
    assert_eq!(dir.saved(), pairs(&[("selectServer.defaultName", &ip)]));
}

/// 能力 multiplayer-screens / 需求「服务器列表」：Shift+上下换位置，选中的跟着走
#[test]
fn shift_arrows_move_the_selected_row() {
    let (_socket, ip) = silent();
    let dir = TempDir::with(&[("甲", &ip), ("乙", &ip), ("丙", &ip)]);
    let mut ui = Ui::at_list(&dir);
    ui.click(Do::Server(1));
    for (code, order, at) in [
        (KeyCode::ArrowUp, ["乙", "甲", "丙"], 0),
        (KeyCode::ArrowDown, ["甲", "乙", "丙"], 1),
        (KeyCode::ArrowDown, ["甲", "丙", "乙"], 2),
    ] {
        ui.key_with(code, None, true, false);
        assert_eq!(ui.names(), order, "{code:?}");
        assert_eq!(ui.m.server, Some(at), "{code:?}：选中的还是「乙」");
        assert_eq!(dir.saved(), entries(&ui.mp().list), "{code:?}：要存进文件");
    }
    // 到头了次序不动。原版这时当成普通的方向键，选中的会变，这里只看次序
    for (row, code) in [(2, KeyCode::ArrowDown), (0, KeyCode::ArrowUp)] {
        ui.click(Do::Server(row));
        ui.key_with(code, None, true, false);
        assert_eq!(ui.names(), ["甲", "丙", "乙"], "第 {row} 行按 {code:?}");
    }
}

/// 能力 multiplayer-screens / 需求「服务器列表」：点图标左上角上移、左下角下移，第一行、最后一行到头
#[test]
fn icon_corners_move_the_row() {
    const UP: (f32, f32) = (8.0, 8.0);
    const DOWN: (f32, f32) = (8.0, 24.0);
    let (_socket, ip) = silent();
    let dir = TempDir::with(&[("甲", &ip), ("乙", &ip), ("丙", &ip)]);
    let mut ui = Ui::at_list(&dir);
    ui.click(Do::Server(1));
    for (row, (dx, dy), order, at) in [
        (1, UP, ["乙", "甲", "丙"], 0),
        // 第一行没有上移，点了只是选中
        (0, UP, ["乙", "甲", "丙"], 0),
        (0, DOWN, ["甲", "乙", "丙"], 1),
        (1, DOWN, ["甲", "丙", "乙"], 2),
        // 最后一行没有下移
        (2, DOWN, ["甲", "丙", "乙"], 2),
        // 没有选中的那一行：次序不动，改选它
        (0, UP, ["甲", "丙", "乙"], 0),
    ] {
        ui.click_icon(row, dx, dy);
        assert_eq!(ui.names(), order, "点第 {row} 行的 ({dx}, {dy})");
        assert_eq!(ui.m.server, Some(at), "点第 {row} 行的 ({dx}, {dy})：选中的");
        assert_eq!(dir.saved(), entries(&ui.mp().list), "要存进文件");
        assert_eq!(ui.page(), Page::Servers, "图标左半边不是加入");
    }
}

/// 点箭头移动没有选中的一行，移完选中的是它，照 `ContainerEventHandler.mouseClicked`、`AbstractSelectionList.setFocused`
#[test]
fn moving_a_row_by_its_icon_selects_it() {
    let (_socket, ip) = silent();
    let dir = TempDir::with(&[("甲", &ip), ("乙", &ip)]);
    let mut ui = Ui::at_list(&dir);
    ui.click_icon(0, 8.0, 24.0);
    assert_eq!(ui.names(), ["乙", "甲"]);
    assert_eq!(ui.m.server, Some(1), "选中刚移动的「甲」");
}

/// 能力 multiplayer-screens / 需求「服务器状态」：F5 重读文件、重新查一遍
#[test]
fn f5_refreshes() {
    let dir = TempDir::with(&[("甲", BAD)]);
    let mut ui = Ui::at_list(&dir);
    wait("查完", || {
        ui.frame();
        ui.mp().status(0).is_some()
    });
    ui.click(Do::Server(0));
    dir.append(&[("乙", BAD)]);
    assert_eq!(ui.names(), ["甲"], "前提：不刷新看不到");

    ui.key(KeyCode::F5);
    assert_eq!(ui.names(), ["甲", "乙"]);
    assert_eq!(ui.m.server, None, "照原版是新开的一页，没有选中的");
    // 这中间没有取过结果
    assert!(ui.mp().status(0).is_none(), "要重新查：{:?}", ui.mp().status(0));
    wait("又查完", || {
        ui.frame();
        ui.mp().status(0).is_some() && ui.mp().status(1).is_some()
    });
}

/// 能力 multiplayer-screens / 需求「服务器状态」 / 场景「关掉列表页」
#[test]
fn leaving_the_list_stops_the_queries() {
    let (home, dir) = (TempDir::server(0, false), TempDir::new());
    let mut server = home.start();
    dir.append(&[("甲", &address(&server))]);
    let mut ui = Ui::at_list(&dir);
    let start = Instant::now();
    wait("查到状态", || {
        server.tick();
        ui.frame();
        ui.mp().status(0).is_some()
    });
    let took = start.elapsed();
    assert!(matches!(ui.mp().status(0), Some(Pinged::Successful { .. })), "{:?}", ui.mp().status(0));
    ui.click(Do::Back);
    assert_eq!(ui.page(), Page::Title);
    assert!(ui.mp().status(0).is_none(), "关掉以后不留着结果");

    // 没查完就关：服务器照常回答，等够刚才查完一次的几倍，也没有结果进来
    ui.click(Do::Open(Page::Servers));
    assert_eq!(ui.page(), Page::Servers);
    ui.click(Do::Back);
    assert_eq!(ui.page(), Page::Title);
    let end = Instant::now() + (took * 5).clamp(Duration::from_millis(300), Duration::from_secs(3));
    while Instant::now() < end {
        server.tick();
        ui.frame();
        assert!(ui.mp().status(0).is_none(), "关掉以后又来了结果：{:?}", ui.mp().status(0));
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 7 个不出声的服务器：前 5 个占满查询的位子，后 2 个排着。
struct Queue {
    sockets: Vec<UdpSocket>,
    dir: TempDir,
}

impl Queue {
    fn new() -> Queue {
        let (sockets, ips): (Vec<_>, Vec<_>) = (0..7).map(|_| silent()).unzip();
        sockets.iter().for_each(|s| s.set_nonblocking(true).unwrap());
        let rows: Vec<(&str, &str)> = ips.iter().map(|ip| ("不出声", ip.as_str())).collect();
        Queue { dir: TempDir::with(&rows), sockets }
    }

    /// 打开列表页，等前 5 个都有人来连。
    fn open(&self) -> Ui {
        let mut ui = Ui::at_list(&self.dir);
        for (i, socket) in self.sockets[..5].iter().enumerate() {
            wait(&format!("第 {i} 个收到包"), || {
                ui.frame();
                heard(socket)
            });
        }
        assert!(!self.sockets[5..].iter().any(heard), "前提：后面的还排着");
        ui
    }
}

/// 收到过包没有；看一次取走一个。
fn heard(socket: &UdpSocket) -> bool {
    socket.recv_from(&mut [0; 2048]).is_ok()
}

/// 能力 multiplayer-screens / 需求「服务器状态」 / 场景「关掉列表页」：排着没开始的不再去连
///
/// 等多久由对照定：晚开的另一个列表页不关，轮到它排着的那些时，先开的这个早该轮到了。
/// 要 3 秒：占着位子的等 QUIC 的时限。
#[test]
fn leaving_the_list_drops_the_queued_queries() {
    let (closed, control) = (Queue::new(), Queue::new());
    let mut ui = closed.open();
    ui.click(Do::Back);
    assert_eq!(ui.page(), Page::Title);

    let mut other = control.open();
    for socket in &control.sockets[5..] {
        wait("对照里排着的轮到了", || {
            ui.frame();
            other.frame();
            heard(socket)
        });
    }
    for (i, socket) in closed.sockets.iter().enumerate().skip(5) {
        assert!(!heard(socket), "列表页关了，还去连排着的第 {i} 个");
    }
}

// ---------------------------------------------------------------- 连接

/// 能力 multiplayer-screens / 需求「连接服务器」 / 场景「取消」：取消、看完断开的原因，回来列表还是原来那样，没查完的接着查
#[test]
fn coming_back_keeps_the_statuses_and_the_selection() {
    let (home, slow_home, dir) = (TempDir::server(0, false), TempDir::server(0, false), TempDir::new());
    let (mut server, mut slow) = (home.start(), slow_home.start());
    dir.append(&[("开着", &address(&server)), ("地址不对", BAD), ("没回答", &address(&slow))]);
    let mut ui = Ui::at_list(&dir);
    wait("前两个查完", || {
        server.tick();
        ui.frame();
        ui.mp().status(0).is_some() && ui.mp().status(1).is_some()
    });

    // 加入第 0 个，还没连上就取消；加入第 1 个，马上失败，看完原因返回
    for (row, page) in [(0, Page::Connecting), (1, Page::Disconnected)] {
        ui.click(Do::Server(row));
        ui.click(Do::JoinServer);
        assert_eq!(ui.page(), page);
        ui.click(Do::LeaveServer);
        // 只过一帧，两个服务器也都没有推进：重新查的话这时不会有结果
        assert_eq!(ui.page(), Page::Servers);
        assert!(matches!(ui.mp().status(0), Some(Pinged::Successful { .. })), "{page:?}：{:?}", ui.mp().status(0));
        assert!(matches!(ui.mp().status(1), Some(Pinged::Unreachable(_))), "{page:?}：{:?}", ui.mp().status(1));
        assert_eq!(ui.m.server, Some(row), "{page:?}：选中的那行还在");
        assert_eq!(ui.active(Do::JoinServer), Some(true), "{page:?}");
        assert!(ui.mp().status(2).is_none(), "前提：第 2 个一直没查完：{:?}", ui.mp().status(2));
    }

    // 去连接时作废了，回来又排上，服务器回答了就有结果
    wait("没查完的接着查完", || {
        slow.tick();
        ui.frame();
        ui.mp().status(2).is_some()
    });
    assert!(matches!(ui.mp().status(2), Some(Pinged::Successful { .. })), "{:?}", ui.mp().status(2));
}

/// 能力 multiplayer-screens / 需求「连接服务器」 / 场景「取消」：各种加入的办法都到连接页，Esc 不管用，取消回到列表页
#[test]
fn cancelling_goes_back_to_the_list() {
    let (_socket, ip) = silent();
    let dir = TempDir::with(&[("甲", &ip)]);
    let mut ui = Ui::at_list(&dir);
    for way in ["按钮", "回车", "图标右半边", "直接连接"] {
        match way {
            "按钮" => {
                ui.click(Do::Server(0));
                ui.click(Do::JoinServer);
            }
            "回车" => {
                ui.click(Do::Server(0));
                ui.key(KeyCode::Enter);
            }
            "图标右半边" => ui.click_icon(0, 24.0, 16.0),
            _ => ui.connect(&ip),
        }
        assert_eq!(ui.page(), Page::Connecting, "{way}");
        assert!(ui.text().contains(Step::Connecting.key()), "{way}：要写着进行到哪一步：{}", ui.text());
        ui.key(KeyCode::Escape);
        assert_eq!(ui.page(), Page::Connecting, "{way}：Esc 关不掉连接页");
        assert!(matches!(ui.mp().link, Link::Connecting(..)), "{way}：Esc 不该断开");

        ui.click(Do::LeaveServer);
        assert_eq!(ui.page(), Page::Servers, "{way}：取消要回到列表页");
        assert!(matches!(ui.mp().link, Link::None), "{way}：取消了就不连了");
    }
}

/// 能力 multiplayer-screens / 需求「连接服务器」：断开页 Esc 关不掉，点返回回到列表页
#[test]
fn disconnected_page_ignores_escape() {
    let dir = TempDir::with(&[("甲", BAD)]);
    let mut ui = Ui::at_list(&dir);
    ui.click(Do::Server(0));
    ui.click(Do::JoinServer);
    assert_eq!(ui.page(), Page::Disconnected);
    ui.key(KeyCode::Escape);
    assert_eq!(ui.page(), Page::Disconnected);
    assert!(ui.text().contains("connect.failed"), "{}", ui.text());
    assert_eq!(ui.active(Do::ForgetCertificate), None, "和证书没关系");
    ui.click(Do::LeaveServer);
    assert_eq!(ui.page(), Page::Servers);
}

/// 能力 multiplayer-screens / 需求「连接服务器」：直接连接的框里按回车等于点加入，只在地址合法时
#[test]
fn enter_joins_only_with_a_valid_address() {
    let (_socket, ip) = silent();
    let dir = TempDir::new();
    let mut ui = Ui::at_list(&dir);
    for enter in [KeyCode::Enter, KeyCode::NumpadEnter] {
        ui.click(Do::Open(Page::Direct));
        for text in ["", BAD] {
            ui.fill(text);
            assert_eq!(ui.active(Do::DirectJoin), Some(false), "「{text}」");
            ui.key(enter);
            assert_eq!(ui.page(), Page::Direct, "「{text}」按 {enter:?} 不该有反应");
        }
        ui.fill(&ip);
        assert_eq!(ui.active(Do::DirectJoin), Some(true));
        ui.key(enter);
        assert_eq!(ui.page(), Page::Connecting, "{enter:?}");
        ui.click(Do::LeaveServer);
        assert_eq!(ui.page(), Page::Servers);
    }
}

/// 能力 multiplayer-screens / 需求「连接服务器」 / 场景「走完登录」：从直接连接到已连上，再断开
#[test]
fn login_through_the_screens() {
    let (home, dir) = (TempDir::server(0, false), TempDir::new());
    let mut server = home.start();
    let ip = address(&server);
    let mut ui = Ui::at_list(&dir);
    ui.click(Do::Open(Page::Direct));
    ui.fill(&ip);
    ui.m.cmds.clear();
    ui.click(Do::DirectJoin);
    assert_eq!(ui.o.last_mp_ip, ip);
    assert!(ui.m.cmds.iter().any(|c| matches!(c, Cmd::Save)), "记住的地址要存进设置");

    ui.until(&mut server, Page::Joined);
    wait("服务器的在线名单里有这个人", || {
        server.tick();
        ui.frame();
        online(&server) == [sim::hooks::command::PLAYER_NAME]
    });
    assert_eq!(ui.page(), Page::Joined);

    ui.click(Do::LeaveServer);
    assert_eq!(ui.page(), Page::Servers);
    wait("服务器那边人走了", || {
        server.tick();
        ui.frame();
        online(&server).is_empty()
    });
    // 再打开直接连接，框里是上次的地址
    ui.click(Do::Open(Page::Direct));
    ui.frame();
    assert_eq!(ui.m.server_ip.text(), ip);
}

/// 不加入就离开直接连接页，填的地址也记着，照 `DirectJoinServerScreen.removed`
#[test]
fn leaving_direct_connect_remembers_the_address() {
    let dir = TempDir::new();
    let mut ui = Ui::at_list(&dir);
    ui.click(Do::Open(Page::Direct));
    ui.fill("play.example.test");
    ui.click(Do::Back);
    assert_eq!(ui.page(), Page::Servers);
    assert_eq!(ui.o.last_mp_ip, "play.example.test");
}

/// 能力 multiplayer-screens / 需求「连接服务器」 / 场景「被拒绝」：断开页写着服务器给的原因
#[test]
fn refusal_is_shown_on_the_disconnected_page() {
    let (home, dir) = (TempDir::server(0, true), TempDir::new());
    let mut server = home.start();
    let mut ui = Ui::at_list(&dir);
    ui.connect(&address(&server));
    ui.until(&mut server, Page::Disconnected);
    let text = ui.text();
    assert!(text.contains("connect.failed"), "标题：{text}");
    assert!(text.contains("multiplayer.disconnect.not_whitelisted"), "原因：{text}");
    assert_eq!(ui.active(Do::ForgetCertificate), None, "和证书没关系，没有「忘掉旧指纹」");
    ui.click(Do::LeaveServer);
    assert_eq!(ui.page(), Page::Servers);
    assert!(online(&server).is_empty());
}

/// 能力 multiplayer-screens / 需求「连接服务器」 / 场景「证书变了」：在断开页忘掉旧指纹，再连能连上
#[test]
fn forgetting_the_old_fingerprint_lets_the_player_in() {
    let (old_home, dir) = (TempDir::server(0, false), TempDir::new());
    let mut old = old_home.start();
    let ip = address(&old);
    let port = old.quic_addr().unwrap().port();
    let old_print = old.fingerprint();
    let mut ui = Ui::at_list(&dir);
    ui.connect(&ip);
    ui.until(&mut old, Page::Joined);
    ui.click(Do::LeaveServer);
    assert_eq!(ui.page(), Page::Servers);
    drop(old);

    // 同一个端口上换一个服务器；端口放出来要一小会儿
    let new_home = TempDir::server(port, false);
    let mut started = None;
    wait("新的服务器在原来的端口上起来", || {
        started = new_home.try_start().ok();
        started.is_some()
    });
    let mut new = started.unwrap();
    let new_print = new.fingerprint();
    assert_ne!(old_print, new_print, "前提：换了证书");

    // 不忘掉的话，再连还是一样
    for _ in 0..2 {
        ui.connect(&ip);
        ui.until(&mut new, Page::Disconnected);
        let text = ui.text();
        assert!(text.contains(&old_print) && text.contains(&new_print), "要写出新旧两个指纹：{text}");
        assert_eq!(ui.active(Do::ForgetCertificate), Some(true));
        ui.click(Do::LeaveServer);
        assert_eq!(ui.page(), Page::Servers);
    }

    ui.connect(&ip);
    ui.until(&mut new, Page::Disconnected);
    ui.click(Do::ForgetCertificate);
    assert_eq!(ui.page(), Page::Servers, "忘掉以后由玩家自己再连");
    assert!(online(&new).is_empty(), "不该自己连上");
    ui.connect(&ip);
    ui.until(&mut new, Page::Joined);
    ui.click(Do::LeaveServer);
}

// ---------------------------------------------------------------- 服务器叫换到别处

impl Ui {
    /// 正在玩的服务器叫换到这里去：照 `App::check_lost`、`App::close_world` 的次序换菜单。
    fn transfer(&mut self, host: &str, port: u16) {
        Menu::transfer(&mut self.g, &self.o, host, port);
        self.m = Menu::left_server(&mut self.g, &self.o);
    }

    /// 断开页写着转服没成的标题，和 `link` 里的原因；点返回回到列表页。
    #[track_caller]
    fn check_transfer_failed(&mut self) {
        assert_eq!(self.page(), Page::Disconnected);
        let Link::Failed(f) = &self.mp().link else { panic!("前提：没连上") };
        let reason = f.reason.to_string();
        assert!(!reason.trim().is_empty(), "要有原因");
        // 折行时去掉了空格
        let squeeze = |s: &str| s.split_whitespace().collect::<String>();
        let text = self.text();
        assert_eq!(squeeze(&text), squeeze(&format!("connect.failed.transfer{reason}")), "标题和原因");
        self.click(Do::LeaveServer);
        assert_eq!(self.page(), Page::Servers);
    }
}

/// 能力 server-transfer / 需求「照服务器说的换过去」 / 场景「那边连不上」：先是连接页，连不上换成断开页
///
/// 要几秒：先等 QUIC 的时限，再试 WebSocket。
#[test]
fn transfer_shows_connecting_then_the_failure() {
    let (socket, _) = silent();
    let dir = TempDir::new();
    let mut ui = Ui::new(&dir);
    ui.transfer("127.0.0.1", socket.local_addr().unwrap().port());
    assert_eq!(ui.page(), Page::Connecting);
    assert!(ui.text().contains(Step::Connecting.key()), "要写着进行到哪一步：{}", ui.text());
    wait("连不上", || ui.page() != Page::Connecting);
    ui.check_transfer_failed();
}

/// 能力 server-transfer / 需求「照服务器说的换过去」：地址不对，马上就是断开页
#[test]
fn transfer_to_a_bad_address_shows_the_failure_at_once() {
    let dir = TempDir::new();
    let mut ui = Ui::new(&dir);
    ui.transfer(BAD, 25565);
    ui.check_transfer_failed();
}

// ---------------------------------------------------------------- 启动器传来的账号

const ALICE: protocol::Uuid = protocol::Uuid(0x1111_2222_3333_4444_8555_6666_7777_8888);

/// 有一个角色 Alice 的假账号服务器，验证账号的服务器的目录，启动器会传来的账号。
fn accounts() -> (account::fake::FakeServer, TempDir, crate::user::LaunchUser) {
    use account::fake::{FakeProfile, FakeServer};
    let (mail, password) = ("alice@example.test", "right-password");
    let fake = FakeServer::start();
    fake.add_user(mail, password, vec![FakeProfile::new(ALICE, "Alice")]);
    let home = TempDir::server(0, false);
    let file = home.0.join("server.properties");
    let text = std::fs::read_to_string(&file).unwrap().replace("online-mode=false", "online-mode=true");
    std::fs::write(&file, format!("{text}rmc-account-server={}\n", fake.root())).unwrap();
    let session = account::Api::at_root(&fake.root()).unwrap().authenticate(mail, &account::Secret::new(password), None).expect("启动器登录");
    let user = crate::user::LaunchUser { name: "Alice".into(), id: ALICE, account: Some((fake.root(), session.access_token)) };
    (fake, home, user)
}

/// 用 `user` 启动，直接连接 `server`，走到有结果。
fn join_as(server: &mut DedicatedServer, user: &crate::user::LaunchUser, want: Page) -> (Ui, TempDir) {
    let dir = TempDir::new();
    let mut ui = Ui::at_list(&dir);
    ui.g.user = user.start();
    ui.connect(&address(server));
    ui.until(server, want);
    (ui, dir)
}

/// 能力 account-auth / 需求「用传来的账号联机」 / 场景「进服务器」
#[test]
fn launched_account_joins_an_online_server() {
    let (_fake, home, user) = accounts();
    let mut server = home.start();
    let (mut ui, _dir) = join_as(&mut server, &user, Page::Joined);
    wait("服务器的在线名单里有这个人", || {
        server.tick();
        ui.frame();
        !server.online().is_empty()
    });
    let list: Vec<_> = server.online().into_iter().map(|p| (p.name, p.id)).collect();
    assert_eq!(list, [("Alice".to_string(), ALICE)]);
}

/// 能力 account-auth / 需求「用传来的账号联机」 / 场景「令牌失效」
#[test]
fn dead_token_is_turned_away() {
    let (fake, home, user) = accounts();
    fake.expire_tokens();
    let mut server = home.start();
    let (ui, _dir) = join_as(&mut server, &user, Page::Disconnected);
    let Link::Failed(why) = &ui.mp().link else { panic!("没有失败：{}", ui.text()) };
    let invalid = Component::translatable("disconnect.loginFailedInfo.invalidSession");
    assert_eq!(why.reason, Component::translatable_with("disconnect.loginFailedInfo", [invalid]));
    assert!(online(&server).is_empty());
    let asked = fake.requests();
    assert!(asked.iter().any(|r| r.ends_with("/join")), "对照：登记过：{asked:?}");
    assert!(!asked.iter().any(|r| ["/refresh", "/invalidate", "/signout"].iter().any(|e| r.ends_with(e))), "{asked:?}");
}

/// 能力 account-auth / 需求「用传来的账号联机」 / 场景「离线的人」
#[test]
fn offline_player_is_turned_away_from_an_online_server() {
    let (_fake, home, _) = accounts();
    let mut server = home.start();
    let (_ui, _dir) = join_as(&mut server, &crate::user::LaunchUser::default(), Page::Disconnected);
    assert!(online(&server).is_empty());
}
