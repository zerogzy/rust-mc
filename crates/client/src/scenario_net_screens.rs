//! 场景测试：联机时的编辑页面、机器面板和界面动作（openspec 变更 net-screens，`specs/net-screens/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! 服务器是同一个线程里真的专用服务器，超平坦，只用回环地址。客户端是真的 `Controller` 接着真的连接（[`Guest`]），
//! 不开窗口：打开了哪个页面看 `replica.inventory.pages`，结果看 `replica.inventory.outs`，面板的数看面板读的那份 `Level`。
//! 动作平常走 `Controller::remote_menus`（和正常玩时同一条路）；改过的客户端才会发的，直接用 `payloads::send_ui`。
//!
//! “什么也没发生”这样量：在它后面再发一次换快捷栏（[`Guest::fence`]），服务端办到了，前面那个就一定也办过了。

use std::any::Any;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use ::game::guns::{bench, data::data, stack};
use ::game::inventory::Inventory;
use ::game::menu::{ContainerInput, SlotRef, UiAct, UiOut};
use ::game::ui::Do;
use ::game::{Action, Game};
use glam::{DVec3, IVec3};
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::block::{ServerboundSignUpdate, SignTextSlot};
use protocol::game::chunk::{ClientboundChunkBatchFinished, ServerboundChunkBatchReceived};
use protocol::game::player::{ServerboundSetCarriedItem, ServerboundUseItemOn};
use protocol::game::types::{BlockHitResult, Direction, InteractionHand};
use protocol::{AnyPacket, AnyPayload, ClientConnection, ClientEvent, ClientOptions, CodecError, HANDSHAKE_VERSION, NetworkRegistry, PacketFlow, Protocols, Received};
use server::{DedicatedServer, Tuning, WorldSetup, payloads};
use sim::hooks::SlotTable;
use sim::item::{Slot, Stack};
use sim::level::{BlockEntity, Sign, kind, slot_count};
use sim::player::GameMode;
use sim::tech::fluid::{Tank, water};
use sim::tech::logic::Instr;
use sim::tech::mek::{Trans, io::GuiAct};
use sim::tech::projector::Settings;
use sim::uses::Menu;
use world::blocks::reg;

use crate::camera::Controller;
use crate::multiplayer::{Link, Multiplayer};
use crate::replica::deliver;
use crate::scenario_remote_world::{LONG, TempDir, nap};
use crate::testkit::Flat;

/// 被点的方块在哪：Alice 正前方，够得着。
pub(crate) const AT: IVec3 = IVec3::new(0, 64, 3);
/// 另一格，也够得着。
pub(crate) const NEXT: IVec3 = IVec3::new(2, 64, 3);
pub(crate) const ALICE: DVec3 = DVec3::new(0.5, 64.0, 0.5);
const BOB: DVec3 = DVec3::new(-2.5, 64.0, 0.5);

// ---------------------------------------------------------------- 服务器

/// 饰品栏的背饰是格子表里的第几格。
const BACK: usize = 0;

/// 两端都装着饰品栏。
pub(crate) fn start(dir: &TempDir) -> DedicatedServer {
    let hooks = crate::testkit::curios();
    assert_eq!(SlotTable::of(&hooks).index(::game::extra::BACK), Some(BACK), "前提：第 {BACK} 格是背饰");
    DedicatedServer::start(&dir.0, Tuning { log: false, ..Tuning::default() }, WorldSetup { hooks, ..WorldSetup::plain() }).unwrap_or_else(|e| panic!("服务器起不来：{e}"))
}

/// 服务器那边的这个人。
#[track_caller]
pub(crate) fn person<R>(server: &mut DedicatedServer, name: &str, f: impl FnOnce(&mut Game) -> R) -> R {
    let g = server.game_mut();
    let id = g.ids().into_iter().find(|&id| g.as_player(id, |g| g.cmd.me.name == name) == Some(true)).unwrap_or_else(|| panic!("{name} 不在"));
    g.as_player(id, f).expect("在")
}

pub(crate) fn online(server: &DedicatedServer) -> Vec<String> {
    server.online().into_iter().map(|p| p.name).collect()
}

pub(crate) fn st(name: &str, n: u8) -> Slot {
    Some(Stack::named(name, n).unwrap_or_else(|| panic!("应有物品 {name}")))
}

/// 这种方块的空的方块实体，先放好 `items`。
pub(crate) fn filled(name: &str, items: &[(usize, Slot)]) -> BlockEntity {
    let id = world::id_of(name).unwrap_or_else(|| panic!("应有方块 {name}"));
    let mut b = BlockEntity { items: vec![None; slot_count(id)], ..Default::default() };
    for &(i, s) in items {
        b.items[i] = s;
    }
    b
}

/// 控制台放一个方块，再换上这份方块实体。`strict`：不照周围改形状。
#[track_caller]
pub(crate) fn place(server: &mut DedicatedServer, p: IVec3, name: &str, b: BlockEntity) {
    let id = world::id_of(name).unwrap_or_else(|| panic!("应有方块 {name}"));
    let state = name.find('[').map_or("", |i| &name[i..]);
    let out = server.execute_console(&format!("setblock {} {} {} {}{state} strict", p.x, p.y, p.z, reg().block_ident(id)));
    assert_eq!(server.block(p.x, p.y, p.z), Some(id), "前提：{name} 放上了：{out:?}");
    server.game_mut().lv.restore(p, kind(id), b);
}

#[track_caller]
fn entity(server: &DedicatedServer, p: IVec3) -> BlockEntity {
    server.game().lv.entities.get(&p).unwrap_or_else(|| panic!("服务端 {p} 应有方块实体")).clone()
}

pub(crate) fn enabled(server: &DedicatedServer, p: IVec3) -> bool {
    server.game().lv.home_at(p).enabled
}

fn lines(a: &str, b: &str) -> [String; 4] {
    [a.into(), b.into(), String::new(), String::new()]
}

fn written(text: [String; 4]) -> BlockEntity {
    BlockEntity { sign: Some(Box::new(Sign { text: [text, Default::default()], ..Default::default() })), ..Default::default() }
}

/// 正面朝着 Alice 的告示牌。
const SIGN: &str = "oak_sign[rotation=8]";

fn front(server: &DedicatedServer, p: IVec3) -> [String; 4] {
    entity(server, p).sign.expect("是告示牌").text[0].clone()
}

// ---------------------------------------------------------------- 客户端

/// 一个客户端：真的 `Controller`，没有窗口。
pub(crate) struct Guest {
    pub(crate) name: &'static str,
    pub(crate) c: Controller,
    w: Flat,
    /// 服务端让打开的页面、发回的结果，按收到的先后。
    pub(crate) pages: Vec<Menu>,
    pub(crate) outs: Vec<UiOut>,
    sequence: i32,
    /// 网络线程在它手里，要比连接后丢。
    _online: Multiplayer,
    _home: TempDir,
}

impl Guest {
    /// 连进去，站到 `at`，等到两边都有那里的地面。
    #[track_caller]
    pub(crate) fn enter(server: &mut DedicatedServer, name: &'static str, at: DVec3) -> Guest {
        let address = format!("quic://{}", server.quic_addr().expect("没有听 QUIC"));
        let mut options = ClientOptions::new(name);
        options.information.view_distance = 4;
        options.timeouts.read = Duration::from_secs(600);
        let home = TempDir::new();
        let mut link = Multiplayer::new(home.0.clone());
        link.join(&address, options);
        let end = Instant::now() + LONG;
        let s = loop {
            server.tick();
            link.poll();
            if let Some(s) = link.take_ready() {
                break s;
            }
            if let Link::Failed(f) = &link.link {
                panic!("{name} 进不去：{f:?}");
            }
            assert!(Instant::now() < end, "{name} 一直进不去：{:#?}", server.log_lines());
            nap();
        };
        let mut c = Controller::new(at, GameMode::Survival);
        let mut replica = s.replica;
        c.game.lv.set_hooks(crate::testkit::curios());
        c.game.inv = crate::testkit::curios_inv();
        replica.inventory.install_slots(c.game.inv.extra.table());
        c.join(s.connection, replica);
        let mut g = Guest { name, c, w: Flat::default(), pages: Vec::new(), outs: Vec::new(), sequence: 0, _online: link, _home: home };
        g.wait(server, "进了服务器的世界", |s, _| person(s, name, |g| g.player.pos.y) > 0.0);
        let out = server.execute_console(&format!("tp {name} {:?} {:?} {:?}", at.x, at.y, at.z));
        assert_eq!(person(server, name, |g| g.player.pos), at, "前提：tp 成了：{out:?}");
        let ground = [0, 63, 3];
        g.wait(server, "那里的区块到了", |s, g| s.block(ground[0], ground[1], ground[2]).is_some() && g.c.replica.chunk.block(ground) != world::AIR);
        assert!(server.block(AT.x, 63, AT.z).is_some_and(|b| b != world::AIR), "前提：y = 63 是地面");
        g
    }

    /// 收包，把页面和结果取走。
    #[track_caller]
    pub(crate) fn receive(&mut self) {
        deliver(&mut self.c.local.connection, &mut self.c.replica);
        assert_eq!(self.c.replica.lost, None, "{} 断开了", self.name);
        self.pages.append(&mut self.c.replica.inventory.pages);
        self.outs.append(&mut self.c.replica.inventory.outs);
    }

    /// 服务器走，自己收，直到 `done`。
    #[track_caller]
    pub(crate) fn wait(&mut self, server: &mut DedicatedServer, what: &str, mut done: impl FnMut(&mut DedicatedServer, &mut Guest) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            server.tick();
            self.receive();
            if done(server, self) {
                return;
            }
            assert!(Instant::now() < end, "{} 等不到：{what}\n{:#?}", self.name, server.log_lines());
            nap();
        }
    }

    /// 界面里做了几件事，一起发出去：正常玩时的那条路。
    pub(crate) fn act(&mut self, list: impl IntoIterator<Item = Action>) {
        for a in list {
            self.c.game.act(a, &mut self.w);
        }
        self.c.remote_menus();
    }

    pub(crate) fn ui(&mut self, a: UiAct) {
        self.act([Action::Ui(a)]);
    }

    /// 绕过自己这边的一切直接发。
    pub(crate) fn forge(&self, a: UiAct) {
        payloads::send_ui(self.c.local.connection.handle(), a);
    }

    pub(crate) fn send<T: Any + Send + Sync>(&self, p: T) {
        self.c.local.connection.send(p).unwrap_or_else(|e| panic!("{} 的包发不出去：{e:?}", self.name));
    }

    fn sign_update(&self, p: IVec3, lines: [String; 4], slot: SignTextSlot) {
        self.send(ServerboundSignUpdate { pos: p.to_array(), lines, slot });
    }

    /// 右键一格的一面，点在正中。
    pub(crate) fn click(&mut self, p: IVec3, direction: Direction) {
        let normal = match direction {
            Direction::Up => DVec3::Y,
            Direction::North => DVec3::NEG_Z,
            d => panic!("测试里没用到 {d:?}"),
        };
        self.sequence += 1;
        let location = (p.as_dvec3() + 0.5 + normal * 0.5).to_array();
        let hit_result = BlockHitResult { block_pos: p.to_array(), direction, location, inside: false, world_border_hit: false };
        self.send(ServerboundUseItemOn { hand: InteractionHand::MainHand, hit_result, sequence: self.sequence });
    }

    /// 右键朝着自己的那一面，等到打开了这个页面。
    #[track_caller]
    pub(crate) fn open_page(&mut self, server: &mut DedicatedServer, p: IVec3, want: Menu) {
        self.pages.clear();
        self.click(p, Direction::North);
        self.wait(server, "打开页面", |_, g| !g.pages.is_empty());
        assert_eq!(self.pages, [want], "{} 打开的", self.name);
    }

    /// 右键朝着自己的那一面，等到打开了这个容器。
    #[track_caller]
    fn open_box(&mut self, server: &mut DedicatedServer, want: Menu) {
        self.click(want.pos(), Direction::North);
        self.wait(server, "打开容器", |_, g| g.c.replica.inventory.menu.menu == Some(want));
    }

    /// 等到之前发的都办过了：换一次快捷栏再换回来。
    #[track_caller]
    pub(crate) fn fence(&mut self, server: &mut DedicatedServer) {
        let name = self.name;
        let was = person(server, name, |g| g.inv.selected);
        for slot in [if was == 8 { 7 } else { 8 }, was] {
            self.send(ServerboundSetCarriedItem { slot: slot as i16 });
            self.wait(server, "换快捷栏办到了", |s, _| person(s, name, |g| g.inv.selected) == slot);
        }
    }

    /// 副本里的方块实体。
    pub(crate) fn seen(&mut self, p: IVec3) -> Option<BlockEntity> {
        self.c.replica.block_entities.get(p).cloned()
    }

    /// 面板读的那一份：`Panel::sync` 从影子 `Game` 的 `Level` 抄。
    fn panel(&mut self, p: IVec3) -> Option<BlockEntity> {
        self.c.remote_menus();
        self.c.game.lv.entities.get(&p).cloned()
    }
}

pub(crate) fn two(server: &mut DedicatedServer) -> (Guest, Guest) {
    (Guest::enter(server, "Alice", ALICE), Guest::enter(server, "Bob", BOB))
}

// ---------------------------------------------------------------- 服务端打开页面

// net-screens / 服务端打开页面 / 右键告示牌
#[test]
fn 右键告示牌() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let (mut alice, mut bob) = two(&mut server);
    place(&mut server, AT, SIGN, written(lines("旧的一行", "第二行")));
    place(&mut server, NEXT, SIGN, written(lines("乙的", "")));
    alice.open_page(&mut server, AT, Menu::Sign(AT, false));
    let sign = alice.seen(AT).and_then(|b| b.sign).expect("甲手里有牌子上的字");
    assert_eq!(sign.text[0], lines("旧的一行", "第二行"));
    // 乙自己再开一块：在它之前没有收到别的
    bob.open_page(&mut server, NEXT, Menu::Sign(NEXT, false));
}

// net-screens / 服务端打开页面（先发那一格的内容）
#[test]
fn 打开告示牌时字已经到了() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    place(&mut server, AT, SIGN, written(lines("第 0 次", "")));
    // 字和点击赶在同一刻；多来几次，两样各走各的通道的话总有一次反过来
    for i in 1..=30 {
        let text = lines(&format!("第 {i} 次"), "");
        alice.click(AT, Direction::North);
        for _ in 0..5 {
            nap();
        }
        server.game_mut().lv.entities.get_mut(&AT).unwrap().sign.as_mut().unwrap().text[0] = text.clone();
        alice.pages.clear();
        alice.wait(&mut server, "打开页面", |_, g| !g.pages.is_empty());
        let sign = alice.seen(AT).and_then(|b| b.sign).expect("有字");
        assert_eq!(sign.text[0], text, "页面到的时候，字要先到");
    }
}

// net-screens / 服务端打开页面 / 右键黑板
#[test]
fn 右键黑板() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    let top = AT + IVec3::Y;
    place(&mut server, AT, "chalkboard[half=bottom,position=single,facing=north]", filled("chalkboard", &[]));
    place(&mut server, top, "chalkboard[half=top,position=single,facing=north]", filled("chalkboard", &[]));
    alice.open_page(&mut server, AT, Menu::Text(AT));
    // 点上半块，写的还是下半块存的字
    alice.open_page(&mut server, top, Menu::Text(AT));
    alice.ui(UiAct::Home(Do::Text(AT, "今日特饮".into(), 1)));
    alice.wait(&mut server, "写上了", |s, _| entity(s, AT).sign.is_some_and(|t| t.text[0][0] == "今日特饮"));
    assert_eq!(entity(&server, AT).sign.unwrap().text[0][1], "1", "对齐方式");
}

// net-screens / 服务端打开页面（新门垫、新邮箱）
#[test]
fn 放下门垫和邮箱() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    for (p, item, want) in [(AT, "door_mat", Menu::Paint(AT)), (NEXT, "oak_mail_box", Menu::Name(NEXT))] {
        person(&mut server, "Alice", |g| g.inv.items[g.inv.selected] = st(item, 1));
        alice.pages.clear();
        alice.click(p - IVec3::Y, Direction::Up);
        alice.wait(&mut server, "打开页面", |_, g| !g.pages.is_empty());
        assert_eq!(alice.pages, [want], "{item}");
    }
    alice.ui(UiAct::Home(Do::Name(NEXT, "我家".into())));
    alice.wait(&mut server, "起好了名", |s, _| s.game().lv.home_at(NEXT).name == "我家");
    // 门垫的页面已经换掉了
    alice.ui(UiAct::Home(Do::Paint(AT, vec![1; 140])));
    alice.fence(&mut server);
    assert!(server.game().lv.home_at(AT).image.is_empty(), "开着的不是门垫");
}

// net-screens / 服务端打开页面（螺丝刀设置、武器打印机）
#[test]
fn 设置界面和打印机() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    place(&mut server, AT, "machine_interface", filled("machine_interface", &[]));
    alice.open_page(&mut server, AT, Menu::Config(AT));
    place(&mut server, NEXT, "connector_redstone", filled("connector_redstone", &[]));
    person(&mut server, "Alice", |g| g.inv.items[g.inv.selected] = st("screwdriver", 1));
    alice.open_page(&mut server, NEXT, Menu::Config(NEXT));
    person(&mut server, "Alice", |g| g.inv.items[g.inv.selected] = None);
    place(&mut server, AT, "printer", filled("printer", &[]));
    alice.open_page(&mut server, AT, Menu::Print(AT));
}

// ---------------------------------------------------------------- 界面动作由服务端结算

// net-screens / 界面动作由服务端结算 / 写告示牌
#[test]
fn 写告示牌() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let (mut alice, mut bob) = two(&mut server);
    place(&mut server, AT, SIGN, written(lines("旧的", "")));
    alice.open_page(&mut server, AT, Menu::Sign(AT, false));
    let text = lines("第一行", "第二行");
    alice.ui(UiAct::Sign { pos: AT, back: false, lines: text.clone() });
    alice.wait(&mut server, "写上了", |s, _| front(s, AT) == text);
    bob.wait(&mut server, "乙看得到", |_, g| g.seen(AT).and_then(|b| b.sign).is_some_and(|s| s.text[0] == text));
    // SignBlockEntity.updateSignText：写完一次就不再是他在写
    alice.sign_update(AT, lines("再来", "一次"), SignTextSlot::Front);
    alice.fence(&mut server);
    assert_eq!(front(&server, AT), text);
}

// net-screens / 服务端打开页面 / 别人正在写的告示牌（SignBlock.otherPlayerIsEditingSign）
#[test]
fn 别人正在写的告示牌() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let (mut alice, mut bob) = two(&mut server);
    place(&mut server, AT, SIGN, written(lines("旧的", "")));
    place(&mut server, NEXT, SIGN, written(lines("另一块", "")));
    alice.open_page(&mut server, AT, Menu::Sign(AT, false));
    bob.pages.clear();
    bob.click(AT, Direction::North);
    bob.fence(&mut server);
    // 接着点的另一块打得开，在它之前什么也没收到
    bob.click(NEXT, Direction::North);
    bob.wait(&mut server, "打开另一块", |_, g| !g.pages.is_empty());
    assert_eq!(bob.pages, [Menu::Sign(NEXT, false)], "甲正在写的那块打不开");
    alice.sign_update(AT, lines("写好了", ""), SignTextSlot::Front);
    alice.fence(&mut server);
    bob.open_page(&mut server, AT, Menu::Sign(AT, false));
}

// net-screens / 界面动作由服务端结算 / 写告示牌（ServerGamePacketListenerImpl.handleSignUpdate 去掉格式符号）
#[test]
fn 告示牌去掉格式符号() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    place(&mut server, AT, SIGN, written(lines("", "")));
    alice.open_page(&mut server, AT, Menu::Sign(AT, false));
    // `(?i)§[0-9A-FK-OR]`：g 不是格式符号
    alice.ui(UiAct::Sign { pos: AT, back: false, lines: lines("§a绿§L粗", "§g留着") });
    alice.wait(&mut server, "写上了", |s, _| front(s, AT)[0] != "");
    assert_eq!(front(&server, AT), lines("绿粗", "§g留着"));
}

// net-screens / 界面动作由服务端结算 / 机器的开关
#[test]
fn 机器的开关() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    place(&mut server, AT, "light_electricity_generator", filled("light_electricity_generator", &[]));
    assert!(!enabled(&server, AT), "前提：关着");
    alice.open_box(&mut server, Menu::Device(AT));
    for on in [true, false] {
        alice.ui(UiAct::Home(Do::Toggle(AT)));
        alice.wait(&mut server, "服务端的变了", |s, _| enabled(s, AT) == on);
        alice.wait(&mut server, "甲的面板变了", |_, g| g.panel(AT).and_then(|b| b.home).is_some_and(|h| h.enabled == on));
    }
}

// net-screens / 界面动作由服务端结算 / 创造模式清空
#[test]
fn 创造模式清空() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    let empty = |i: &Inventory| i.items.iter().chain(&i.armor).chain([&i.offhand, &i.carried]).chain(&i.extra.slots).all(Option::is_none);
    // 没有原版的盔甲（内容取舍），戴一件有的
    let helmet = world::warborn::PIECES.iter().find(|p| p.vision > 0 && Stack::named(p.name, 1).is_some()).expect("前提：有戴在头上的").name;
    person(&mut server, "Alice", |g| {
        g.inv.items = [st("stone", 64); 36];
        g.inv.armor[3] = st(helmet, 1);
        g.inv.offhand = st("torch", 1);
        g.inv.extra.slots[BACK] = st("elytra", 1);
    });
    alice.wait(&mut server, "甲看到东西", |_, g| {
        let i = &g.c.replica.inventory.inv;
        i.items.iter().all(Option::is_some) && i.armor[3].is_some() && i.offhand.is_some() && i.extra.slots[BACK].is_some()
    });
    alice.ui(UiAct::CreativeClear);
    alice.wait(&mut server, "服务端空了", |s, _| person(s, "Alice", |g| empty(&g.inv)));
    alice.wait(&mut server, "甲那边空了", |_, g| {
        g.c.remote_menus();
        empty(&g.c.replica.inventory.inv) && empty(&g.c.game.inv)
    });
}

// net-screens / 界面动作由服务端结算（创造模式的鼠标）
#[test]
fn 创造模式的鼠标() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    for want in [st("diamond", 64), None] {
        alice.ui(UiAct::CreativeCarried(want));
        alice.wait(&mut server, "服务端的鼠标上", |s, _| person(s, "Alice", |g| g.inv.carried) == want);
        alice.wait(&mut server, "甲的鼠标上", |_, g| g.c.replica.inventory.inv.carried == want);
    }
}

/// 一把空枪，和一件装得上的配件。
fn gun_and_part() -> (Stack, Stack) {
    let gun = Stack::named("ak47", 1).expect("应有 ak47");
    let host = stack::build(&gun);
    let good = data().defs.iter().filter(|d| d.part.is_some()).map(|d| d.id).find(|&id| bench::takes(&host, id)).expect("前提：有装得上的");
    (gun, Stack::new(good, 1))
}

/// 先用 `take` 把配件拿到鼠标上，同一刻点枪的工作台的配件格。来回很多次：两样走的不是一条通道的话，总有一次会反过来。
fn part_after(props: &str, take: impl Fn(&mut Game, Stack) -> Action) {
    let dir = TempDir::thick(props);
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    let (gun, part) = gun_and_part();
    for i in 0..20 {
        let first = person(&mut server, "Alice", |g| {
            (g.inv.items, g.inv.carried, g.inv.selected) = ([None; 36], None, 0);
            g.inv.items[0] = Some(gun);
            take(g, part)
        });
        alice.act([first, Action::Ui(UiAct::GunPart { path: "/".into(), at: None, shift: false })]);
        alice.fence(&mut server);
        let (held, carried) = person(&mut server, "Alice", |g| (g.inv.items[0].expect("手里有枪"), g.inv.carried));
        let parts: Vec<_> = stack::build(&held).parts.iter().map(|p| p.id).collect();
        assert!(parts.contains(&part.id), "第 {i} 次：配件装上了，鼠标上是 {carried:?}");
        assert_eq!(carried, None, "第 {i} 次：鼠标上空了");
        alice.wait(&mut server, "甲那边也是", |_, g| {
            let inv = &g.c.replica.inventory.inv;
            inv.carried.is_none() && inv.items[0].is_some_and(|s| stack::build(&s).parts.iter().any(|p| p.id == part.id))
        });
    }
}

// net-screens / 界面动作由服务端结算 / 按发出的先后（配件从背包里拿）
#[test]
fn 按发出的先后_点格子() {
    part_after("gamemode=survival", |g, part| {
        g.inv.items[9] = Some(part);
        let slot = g.menu.slots.iter().position(|r| *r == SlotRef::Inv(9)).expect("自己的物品栏里有这一格");
        Action::ContainerClick { container_id: 0, slot_num: slot as i16, button_num: 0, input: ContainerInput::Pickup }
    });
}

// net-screens / 界面动作由服务端结算 / 按发出的先后（配件从创造模式的物品页拿）
#[test]
fn 按发出的先后_创造模式() {
    part_after("gamemode=creative", |_, part| Action::Ui(UiAct::CreativeCarried(Some(part))));
}

// net-screens / 界面动作由服务端结算（武器打印机）；不合规矩的动作不办（没打开就打印）
#[test]
fn 武器打印机() {
    let dir = TempDir::thick("gamemode=survival");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    place(&mut server, AT, "printer", filled("printer", &[]));
    let recipe = data().prints.iter().position(|p| p.need.iter().all(|n| !n.0.starts_with('#') && n.1 <= 64)).expect("前提：有直接写材料名的配方");
    let p = &data().prints[recipe];
    let full = person(&mut server, "Alice", |g| {
        // 第 0 格空着，右键时手里没有东西
        p.need.iter().enumerate().for_each(|(i, n)| g.inv.items[9 + i] = st(&n.0, n.1 as u8));
        g.inv.items
    });
    alice.ui(UiAct::GunPrint { pos: AT, recipe });
    alice.fence(&mut server);
    assert_eq!(person(&mut server, "Alice", |g| g.inv.items), full, "没打开打印机");
    alice.open_page(&mut server, AT, Menu::Print(AT));
    alice.ui(UiAct::GunPrint { pos: AT, recipe });
    alice.fence(&mut server);
    let left: Vec<_> = person(&mut server, "Alice", |g| g.inv.items.iter().flatten().map(|s| (s.id, s.count as u32)).collect());
    assert_eq!(left, [(p.id, p.count)], "材料用光，只剩成品");
}

/// 单人时在同样的物品栏上做同一件事，得到什么。
fn single(inv: &Inventory, a: UiAct) -> Inventory {
    let mut g = Game::new(ALICE, GameMode::Survival);
    g.inv = inv.clone();
    g.act(Action::Ui(a), &mut Flat::default());
    g.inv
}

// net-screens / 界面动作由服务端结算（饰品栏的显示、夜视仪、电子战背包、投影仪）
#[test]
fn 只动自己身上的() {
    let dir = TempDir::thick("gamemode=survival");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    let goggles = world::warborn::PIECES.iter().find(|p| p.vision > 0 && Stack::named(p.name, 1).is_some()).expect("前提：有夜视仪").name;
    let reb = reg().items.iter().find(|i| world::warborn::is_reb(i.name)).expect("前提：有电子战背包").name;
    person(&mut server, "Alice", |g| {
        g.inv.items[0] = st("projector", 1);
        g.inv.armor[3] = st(goggles, 1);
        g.inv.extra.slots[BACK] = st(reb, 1);
    });
    let settings = Settings { rot: 6, mode: 9, pos: Some([1, 2, 3]), mirror: true, ..Default::default() };
    let worn = |i: &Inventory| (i.items, i.armor, i.extra.slots.clone(), i.extra.hidden.clone());
    for a in [UiAct::Projector { off: false, settings }, UiAct::NightVision, UiAct::Jammer, UiAct::Hidden(BACK)] {
        let before = person(&mut server, "Alice", |g| g.inv.clone());
        let want = worn(&single(&before, a.clone()));
        assert_ne!(want, worn(&before), "前提：单人时 {a:?} 有变化");
        alice.ui(a.clone());
        alice.fence(&mut server);
        assert_eq!(worn(&person(&mut server, "Alice", |g| g.inv.clone())), want, "服务端：{a:?}");
        // 界面读影子的物品栏
        alice.wait(&mut server, &format!("甲的界面上：{a:?}"), |_, g| {
            g.c.remote_menus();
            worn(&g.c.game.inv) == want
        });
    }
}

// ---------------------------------------------------------------- 不合规矩的动作不办

// net-screens / 不合规矩的动作不办 / 没打开就写
#[test]
fn 没打开就写() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    let old = lines("旧的", "");
    place(&mut server, AT, SIGN, written(old.clone()));
    place(&mut server, NEXT, SIGN, written(old.clone()));
    alice.sign_update(AT, lines("偷写", ""), SignTextSlot::Front);
    alice.fence(&mut server);
    assert_eq!(front(&server, AT), old);
    // 打开的是另一块
    alice.open_page(&mut server, NEXT, Menu::Sign(NEXT, false));
    alice.sign_update(AT, lines("偷写", ""), SignTextSlot::Front);
    alice.fence(&mut server);
    assert_eq!((front(&server, AT), front(&server, NEXT)), (old.clone(), old));
    assert_eq!(online(&server), ["Alice"], "还连着");
}

// net-screens / 不合规矩的动作不办（告示牌打过蜡、换了一面、那一格换了方块、离得太远）
#[test]
fn 告示牌打开以后变了() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    // 乙留在原地，甲走远以后这里的区块也不卸
    let (mut alice, _bob) = two(&mut server);
    let old = lines("旧的", "");
    let new = || lines("新的", "");
    let reset = |server: &mut DedicatedServer, alice: &mut Guest| {
        server.execute_console(&format!("setblock {} {} {} air", AT.x, AT.y, AT.z));
        place(server, AT, SIGN, written(lines("旧的", "")));
        alice.open_page(server, AT, Menu::Sign(AT, false));
    };

    reset(&mut server, &mut alice);
    alice.sign_update(AT, new(), SignTextSlot::Back);
    alice.fence(&mut server);
    assert_eq!(entity(&server, AT).sign.unwrap().text, [old.clone(), Default::default()], "打开的是正面");

    reset(&mut server, &mut alice);
    server.game_mut().lv.entities.get_mut(&AT).unwrap().sign.as_mut().unwrap().waxed = true;
    alice.sign_update(AT, new(), SignTextSlot::Front);
    alice.fence(&mut server);
    assert_eq!(front(&server, AT), old, "打过蜡");

    reset(&mut server, &mut alice);
    server.execute_console("tp Alice 100.5 64.0 0.5");
    alice.sign_update(AT, new(), SignTextSlot::Front);
    alice.fence(&mut server);
    assert_eq!(front(&server, AT), old, "离得太远");
    server.execute_console("tp Alice 0.5 64.0 0.5");
    alice.sign_update(AT, new(), SignTextSlot::Front);
    alice.fence(&mut server);
    assert_eq!(front(&server, AT), old, "走远时已经关掉了，回来也不算开着");

    reset(&mut server, &mut alice);
    server.execute_console(&format!("setblock {} {} {} stone", AT.x, AT.y, AT.z));
    alice.fence(&mut server);
    place(&mut server, AT, SIGN, written(old.clone()));
    alice.sign_update(AT, new(), SignTextSlot::Front);
    alice.fence(&mut server);
    assert_eq!(front(&server, AT), old, "已经不是那一块了");
}

// net-screens / 不合规矩的动作不办 / 隔着老远按机器
#[test]
fn 隔着老远按机器() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    // 乙留在原地，甲走远以后这里的区块也不卸
    let (mut alice, _bob) = two(&mut server);
    place(&mut server, AT, "light_electricity_generator", filled("light_electricity_generator", &[]));
    alice.open_box(&mut server, Menu::Device(AT));
    server.execute_console("tp Alice 100.5 64.0 0.5");
    assert_eq!(person(&mut server, "Alice", |g| g.player.pos.x), 100.5, "前提：传送走了");
    alice.forge(UiAct::Home(Do::Toggle(AT)));
    alice.fence(&mut server);
    assert!(!enabled(&server, AT), "没有开");
}

// net-screens / 不合规矩的动作不办（没打开的、开着的是另一台、已经关掉的）
#[test]
fn 按没开着的机器() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    for p in [AT, NEXT] {
        place(&mut server, p, "light_electricity_generator", filled("light_electricity_generator", &[]));
    }
    alice.forge(UiAct::Home(Do::Toggle(AT)));
    alice.fence(&mut server);
    assert!(!enabled(&server, AT), "没打开过");
    alice.open_box(&mut server, Menu::Device(NEXT));
    alice.forge(UiAct::Home(Do::Toggle(AT)));
    alice.fence(&mut server);
    assert!(!enabled(&server, AT), "开着的是另一台");
    let container_id = alice.c.replica.inventory.menu.id;
    alice.act([Action::ContainerClose { container_id }]);
    alice.forge(UiAct::Home(Do::Toggle(NEXT)));
    alice.fence(&mut server);
    assert!(!enabled(&server, NEXT), "已经关掉了");
}

// net-screens / 不合规矩的动作不办（旁观的、死了的）
#[test]
fn 旁观和死了() {
    let dir = TempDir::thick("gamemode=survival");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    let hidden = |s: &mut DedicatedServer| person(s, "Alice", |g| g.inv.extra.hidden[BACK]);
    alice.forge(UiAct::Hidden(BACK));
    alice.fence(&mut server);
    assert!(hidden(&mut server), "前提：平常办得成");
    person(&mut server, "Alice", |g| g.player.set_mode(GameMode::Spectator));
    alice.forge(UiAct::Hidden(BACK));
    alice.fence(&mut server);
    assert!(hidden(&mut server), "旁观的不办");
    person(&mut server, "Alice", |g| g.player.set_mode(GameMode::Survival));
    let out = server.execute_console("kill Alice");
    assert!(!person(&mut server, "Alice", |g| g.player.alive()), "前提：死了：{out:?}");
    let was = hidden(&mut server);
    alice.forge(UiAct::Hidden(BACK));
    alice.fence(&mut server);
    assert_eq!(hidden(&mut server), was, "死了的不办");
}

/// 每一种带位置的面板动作，编号都写成最大的。
fn every(p: IVec3) -> Vec<Do> {
    let instr = Instr { op: u8::MAX, out: u8::MAX, ins: vec![u8::MAX; 8] };
    let mut v = vec![
        Do::Toggle(p),
        Do::Pick(p, u16::MAX),
        Do::Alone(p),
        Do::Make(p, false),
        Do::Make(p, true),
        Do::Mail(p, IVec3::MAX, "留言".into()),
        Do::Name(p, "名字".into()),
        Do::Text(p, "字".into(), u8::MAX),
        Do::Paint(p, vec![u8::MAX; 140]),
        Do::RackDeposit(p),
        Do::RackForget(p, usize::MAX),
        Do::RackSwap(p, usize::MAX),
        Do::IeRs(p, u32::MAX, Some((usize::MAX, i32::MAX))),
        Do::IeMif(p, usize::MAX, Some(i32::MAX)),
        Do::IeMif(p, usize::MAX, None),
        Do::IeMifInput(p, usize::MAX),
        Do::IeBoard(p, usize::MAX, Some((usize::MAX, true))),
        Do::IeBoard(p, usize::MAX, None),
        Do::IeMixer(p, true),
        Do::IeArcDistribute(p),
        Do::IeAssembler(p, usize::MAX),
        Do::IeBlueprint(p, usize::MAX, false),
        Do::IeBlueprint(p, usize::MAX, true),
        Do::IeCircuit(p, Some(instr), "名字".into()),
        Do::IeCircuit(p, None, "名字".into()),
        Do::IeAutoWorkbench(p, usize::MAX),
        Do::IeRadioFreq(p, i32::MAX),
        Do::IeSorterCfg(p, usize::MAX, i32::MAX),
        Do::IeSorterTag(p, usize::MAX, "标签".into()),
        Do::IeFluidFilter(p, usize::MAX, usize::MAX, u16::MAX),
        Do::IeBatcherMode(p, true),
        Do::IeBatcherColor(p, usize::MAX, i32::MAX),
        Do::IeRadioSave(p, usize::MAX),
        Do::DerrickGrid(p, vec![(i32::MAX, u8::MAX); 64]),
    ];
    v.extend([GuiAct::Redstone(true), GuiAct::Side(Trans::Heat, usize::MAX, u8::MAX), GuiAct::Batch(Some(Trans::Heat), u8::MAX), GuiAct::Batch(None, u8::MAX), GuiAct::Eject(Trans::Heat), GuiAct::EditMode(true)].map(|a| Do::Mek(p, a)));
    // 多了一种就编译不过，提醒把它加进上面
    let number = |d: &Do| match d {
        Do::Toggle(..) => 0,
        Do::Pick(..) => 1,
        Do::Alone(..) => 2,
        Do::Make(..) => 3,
        Do::Mail(..) => 4,
        Do::Name(..) => 5,
        Do::Text(..) => 6,
        Do::Paint(..) => 7,
        Do::RackDeposit(..) => 8,
        Do::RackForget(..) => 9,
        Do::RackSwap(..) => 10,
        Do::IeRs(..) => 11,
        Do::IeMif(..) => 12,
        Do::IeMifInput(..) => 13,
        Do::IeBoard(..) => 14,
        Do::IeMixer(..) => 15,
        Do::IeArcDistribute(..) => 16,
        Do::IeAssembler(..) => 17,
        Do::IeBlueprint(..) => 18,
        Do::IeCircuit(..) => 19,
        Do::IeAutoWorkbench(..) => 20,
        Do::IeRadioFreq(..) => 21,
        Do::IeSorterCfg(..) => 22,
        Do::IeSorterTag(..) => 23,
        Do::IeFluidFilter(..) => 24,
        Do::IeBatcherMode(..) => 25,
        Do::IeBatcherColor(..) => 26,
        Do::IeRadioSave(..) => 27,
        Do::DerrickGrid(..) => 28,
        Do::Mek(..) => 29,
        // 只在本地画，从不发（design.md D2）
        Do::IeVibrate(..) => panic!("不该在列表里"),
    };
    let kinds: std::collections::BTreeSet<_> = v.iter().map(number).collect();
    assert!(kinds.into_iter().eq(0..30), "每一种都要有");
    v
}

// net-screens / 不合规矩的动作不办 / 对着不相干的方块
#[test]
fn 对着不相干的方块() {
    let dir = TempDir::thick("gamemode=survival");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    // 没有燃料，自己不会变
    place(&mut server, AT, "furnace", filled("furnace", &[(0, st("raw_iron", 5)), (2, st("iron_ingot", 3))]));
    alice.open_box(&mut server, Menu::Furnace(AT));
    alice.fence(&mut server);
    let look = |s: &mut DedicatedServer| (entity(s, AT), s.block(AT.x, AT.y, AT.z), person(s, "Alice", |g| (g.inv.items, g.inv.carried)));
    let was = look(&mut server);
    for d in every(AT) {
        assert_eq!(person(&mut server, "Alice", |g| g.menu.menu), Some(Menu::Furnace(AT)), "前提：熔炉还开着，轮到 {d:?}");
        alice.forge(UiAct::Home(d.clone()));
        alice.fence(&mut server);
        assert_eq!(look(&mut server), was, "{d:?}");
    }
    assert_eq!(online(&server), ["Alice"], "不理，不断开");
}

// net-screens / 不合规矩的动作不办 / 对着不相干的方块（方块对得上，编号越界的，服务器也照常走）
#[test]
fn 对得上的方块编号越界() {
    let dir = TempDir::thick("gamemode=survival");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    for (name, page) in [("workbench", false), ("sorter", false), ("fluid_sorter", false), ("item_batcher", false), ("machine_interface", true)] {
        place(&mut server, AT, name, filled(name, &[]));
        if page {
            alice.open_page(&mut server, AT, Menu::Config(AT));
        } else {
            alice.open_box(&mut server, Menu::Device(AT));
        }
        for d in every(AT) {
            alice.forge(UiAct::Home(d));
            // 每一个都赶上方块自己走一刻
            alice.fence(&mut server);
        }
        assert_eq!(kind(server.block(AT.x, AT.y, AT.z).unwrap()), kind(world::id_of(name).unwrap()), "{name} 还在");
        let container_id = alice.c.replica.inventory.menu.id;
        alice.act([Action::ContainerClose { container_id }]);
        alice.wait(&mut server, "关掉了", |s, g| g.c.replica.inventory.menu.id == 0 && person(s, "Alice", |g| g.menu.id) == 0);
    }
}

// net-screens / 不合规矩的动作不办 / 生存模式冒充创造
#[test]
fn 生存模式冒充创造() {
    let dir = TempDir::thick("gamemode=survival");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    person(&mut server, "Alice", |g| g.inv.items[3] = st("bread", 2));
    alice.forge(UiAct::CreativeCarried(st("diamond", 64)));
    alice.forge(UiAct::CreativeClear);
    alice.fence(&mut server);
    assert_eq!(person(&mut server, "Alice", |g| (g.inv.carried, g.inv.items[3])), (None, st("bread", 2)));
    assert_eq!(alice.c.replica.inventory.inv.carried, None);
}

// ---------------------------------------------------------------- 写坏的消息

/// 直接写字节的客户端：`rmc:ui_act` 登记成原样的字节，服务端照常协商。
struct Raw {
    inner: ClientConnection,
    lost: Option<String>,
}

const UI_ACT: &str = "rmc:ui_act";

impl Raw {
    #[track_caller]
    fn enter(server: &mut DedicatedServer, name: &str) -> Raw {
        static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());
        let encode = |v: &dyn Any| v.downcast_ref::<Vec<u8>>().cloned().ok_or_else(|| CodecError::new("只发字节"));
        let decode = |d: &[u8]| Ok::<AnyPacket, CodecError>(Arc::new(d.to_vec()));
        let registry = NetworkRegistry::setup_client(
            |e| {
                let r = e.registrar("rmc", "1").optional();
                r.play_raw(UI_ACT, Some(PacketFlow::Serverbound), encode, decode, None);
                for id in ["rmc:open_page", "rmc:ui_out"] {
                    r.play_raw(id, Some(PacketFlow::Clientbound), encode, decode, None);
                }
            },
            |e| {
                for id in ["rmc:open_page", "rmc:ui_out"] {
                    e.register_raw(id, Arc::new(|_, _| {}));
                }
            },
        )
        .unwrap_or_else(|e| panic!("{}", e.0));
        let addr = server.quic_addr().expect("没有听 QUIC");
        let address = Address { scheme: Scheme::Quic, host: addr.ip().to_string(), port: addr.port(), path: "".into() };
        let mut config = ClientConfig::new(HANDSHAKE_VERSION);
        config.quic_timeout = LONG;
        let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
        let connection = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果").unwrap_or_else(|e| panic!("连不上：{e}"));
        let mut options = ClientOptions::new(name);
        options.timeouts.read = Duration::from_secs(600);
        let mut raw = Raw { inner: ClientConnection::new(connection, Protocols::game(registry).unwrap(), options), lost: None };
        let end = Instant::now() + LONG;
        while !online(server).iter().any(|n| n == name) {
            raw.step(server);
            assert_eq!(raw.lost, None, "{name} 进不去：这里登记的版本、方向要和 `server::payloads` 的一样");
            assert!(Instant::now() < end, "{name} 一直进不去：{:#?}", server.log_lines());
        }
        raw
    }

    fn step(&mut self, server: &mut DedicatedServer) {
        server.tick();
        self.inner.tick(&mut ());
        let lost = &mut self.lost;
        let mut got: Vec<Received> = Vec::new();
        self.inner.process(&mut got, |got: &mut Vec<Received>, e| match e {
            ClientEvent::Packet(p) => got.push(p),
            ClientEvent::Bundle(all) => got.extend(all),
            ClientEvent::Disconnected { reason, failure } => *lost = Some(format!("{reason:?} {failure:?}")),
            ClientEvent::Joined { .. } | ClientEvent::Reconfiguring => {}
        });
        for p in &got {
            if p.get::<ClientboundChunkBatchFinished>().is_some() {
                let _ = self.inner.send(ServerboundChunkBatchReceived { desired_chunks_per_tick: 64.0 });
            }
        }
        nap();
    }

    #[track_caller]
    fn send(&self, bytes: Vec<u8>) {
        let sent = self.inner.handle().send_payload(protocol::Payloads(vec![AnyPayload::raw(UI_ACT, Arc::new(bytes))]));
        sent.unwrap_or_else(|e| panic!("发不出去，服务端没有登记 {UI_ACT} 或者版本不是 1：{e:?}"));
    }

    /// 点一下饰品栏的眼睛，等服务端办到：写的格式是对的，人也还连着。
    #[track_caller]
    fn works(&mut self, server: &mut DedicatedServer, name: &str) {
        let hidden = |s: &mut DedicatedServer| person(s, name, |g| g.inv.extra.hidden[0]);
        let was = hidden(server);
        self.send(br#"{"Hidden":0}"#.to_vec());
        let end = Instant::now() + LONG;
        while hidden(server) == was {
            self.step(server);
            assert_eq!(self.lost, None, "{name} 不该断开");
            assert!(Instant::now() < end, "{name} 的动作一直没办");
        }
    }
}

fn naming(name: String) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "Home": Do::Name(AT, name) })).unwrap()
}

/// 发这几个字节：只有发的人断开，另一个人照样玩。
fn rejected(list: &[(&'static str, Vec<u8>)]) {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut bob = Guest::enter(&mut server, "Bob", BOB);
    for (what, bytes) in list {
        let mut raw = Raw::enter(&mut server, "Mallory");
        raw.works(&mut server, "Mallory");
        raw.send(bytes.clone());
        let end = Instant::now() + LONG;
        while raw.lost.is_none() || online(&server) != ["Bob"] {
            raw.step(&mut server);
            assert!(Instant::now() < end, "{what}：应当断开他，在线的有 {:?}", online(&server));
        }
        // 别的人不受影响：动作照办
        bob.forge(UiAct::Hidden(BACK));
        let was = person(&mut server, "Bob", |g| g.inv.extra.hidden[BACK]);
        bob.fence(&mut server);
        assert_ne!(person(&mut server, "Bob", |g| g.inv.extra.hidden[BACK]), was, "{what}：Bob 的动作照办");
    }
}

// net-screens / 不合规矩的动作不办 / 写得太长
#[test]
fn 写得太长() {
    // 一条最多 32 KiB（design.md D2）
    let (long, over) = (naming("字".repeat(100_000)), naming("a".repeat(33 << 10)));
    assert!(long.len() > 32 << 10 && over.len() > 32 << 10);
    rejected(&[("10 万个字的名字", long), ("刚过 32 KiB", over)]);
}

// net-screens / 不合规矩的动作不办 / 写得太长（没超过的不断开）
#[test]
fn 没超过就不断开() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    let mut raw = Raw::enter(&mut server, "Mallory");
    let bytes = naming("a".repeat(31 << 10));
    assert!(bytes.len() < 32 << 10);
    raw.send(bytes);
    raw.works(&mut server, "Mallory");
}

// net-screens / 不合规矩的动作不办（没有这种编号的断开）
#[test]
fn 读不出来的断开() {
    rejected(&[("没有这种动作", br#"{"NoSuchAct":0}"#.to_vec()), ("编号是负的", br#"{"Hidden":-1}"#.to_vec()), ("不是 JSON", vec![0xFF; 16])]);
}

// ---------------------------------------------------------------- 结果发回界面

/// 邮筒里放着苹果；`mail_box` 是 `NEXT` 那里的邮箱。单人和联机用同一份。
fn post_office(full: bool) -> (BlockEntity, BlockEntity) {
    // 每一格都占着，排队的塞不进去
    let mut to = filled("oak_mail_box", &(0..9).map(|i| (i, st("stone", 1))).collect::<Vec<_>>());
    if full {
        to.home = Some(Box::new(sim::furniture::Home { queue: vec![st("paper", 1).unwrap(); 32], ..Default::default() }));
    }
    (filled("post_box", &[(0, st("apple", 3))]), to)
}

/// 单人时做同一件事，界面收到什么。
fn single_mail(full: bool, a: UiAct) -> Vec<UiOut> {
    let (mut g, mut w) = (Game::new(ALICE, GameMode::Survival), Flat::default());
    let (from, to) = post_office(full);
    for (p, name, b) in [(AT, "post_box", from), (NEXT, "oak_mail_box", to)] {
        let id = world::id_of(name).unwrap();
        w.0.insert(p.to_array(), id);
        g.lv.restore(p, kind(id), b);
    }
    g.act(Action::Ui(a), &mut w);
    g.ui_out
}

fn mail(full: bool, to: IVec3, want: Result<(), &'static str>) {
    let dir = TempDir::thick("gamemode=survival");
    let mut server = start(&dir);
    let (mut alice, mut bob) = two(&mut server);
    let (from, target) = post_office(full);
    place(&mut server, AT, "post_box", from);
    place(&mut server, NEXT, "oak_mail_box", target);
    alice.open_box(&mut server, Menu::Device(AT));
    let send = UiAct::Home(Do::Mail(AT, to, "给你".into()));
    let single = single_mail(full, send.clone());
    assert_eq!(single, [UiOut::Mail(want)], "前提：单人时的结果");
    alice.ui(send.clone());
    alice.wait(&mut server, "结果到了", |_, g| !g.outs.is_empty());
    alice.fence(&mut server);
    assert_eq!(alice.outs, single, "甲的界面和单人时一样，只有一次");
    let left = entity(&server, AT).items[0];
    assert_eq!(left, if want.is_ok() { None } else { st("apple", 3) }, "没寄出去的还在邮筒里");
    // 乙自己也寄一次（邮筒空了、地址不对都是同一种失败）：在它之前没有收到别的
    bob.open_box(&mut server, Menu::Device(AT));
    bob.ui(UiAct::Home(Do::Mail(AT, IVec3::new(9, 64, 9), String::new())));
    bob.wait(&mut server, "乙自己的结果到了", |_, g| !g.outs.is_empty());
    assert_eq!(bob.outs, [UiOut::Mail(Err(""))], "乙只收到自己的");
}

// net-screens / 结果发回界面 / 寄包裹地址不对
#[test]
fn 寄包裹地址不对() {
    mail(false, IVec3::new(9, 64, 9), Err(""));
}

// net-screens / 结果发回界面（有字的失败原因）
#[test]
fn 寄包裹邮箱满了() {
    mail(true, NEXT, Err("furniture.mail_box_limit"));
}

// net-screens / 结果发回界面（寄成了）
#[test]
fn 寄包裹寄成了() {
    mail(false, NEXT, Ok(()));
}

// ---------------------------------------------------------------- 机器面板的数跟着走

/// 开着 [`AT`] 的面板过 40 刻：每一刻走完，客户端拿到的是这一刻或上一刻的；停下以后和服务端相同。
fn follows<T: PartialEq + std::fmt::Debug>(name: &str, b: BlockEntity, look: impl Fn(&BlockEntity) -> T, read: impl Fn(&mut Guest) -> Option<BlockEntity>) {
    let dir = TempDir::thick("gamemode=survival");
    let mut server = start(&dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    place(&mut server, AT, name, b);
    alice.open_box(&mut server, Menu::Device(AT));
    let first = look(&entity(&server, AT));
    // 不走刻，只等网络把已经发出来的送到
    let hear = |alice: &mut Guest, what: &str, ok: &dyn Fn(&T) -> bool| {
        let end = Instant::now() + LONG;
        loop {
            alice.receive();
            let got = read(alice).as_ref().map(&look);
            if got.as_ref().is_some_and(ok) {
                return;
            }
            assert!(Instant::now() < end, "{what}：客户端是 {got:?}");
            nap();
        }
    };
    let mut last = look(&entity(&server, AT));
    for i in 0..40 {
        server.tick();
        let now = look(&entity(&server, AT));
        assert_ne!(now, last, "前提：第 {i} 刻机器在跑");
        hear(&mut alice, &format!("第 {i} 刻，服务端是 {now:?}"), &|t| *t == now || *t == last);
        last = now;
    }
    assert_ne!(last, first);
    hear(&mut alice, &format!("40 刻以后，服务端是 {last:?}"), &|t| *t == last);
}

/// 烧着煤的发电机。
fn generator() -> BlockEntity {
    let home = sim::furniture::Home { enabled: true, ..Default::default() };
    BlockEntity { home: Some(Box::new(home)), ..filled("light_electricity_generator", &[(0, st("coal", 4))]) }
}

/// 剩的电、这份燃料一共多少（进度条是两个的比）、开着、在发电。
fn power(b: &BlockEntity) -> (u32, u32, bool, bool) {
    b.home.as_ref().map_or_else(Default::default, |h| (h.energy, h.total, h.enabled, h.powered))
}

// net-screens / 机器面板的数跟着走 / 发电机的电量（客户端的方块实体）
#[test]
fn 发电机的电量() {
    follows("light_electricity_generator", generator(), power, |g| g.seen(AT));
}

// net-screens / 机器面板的数跟着走 / 发电机的电量（面板读的那一份）
#[test]
fn 发电机的电量_面板() {
    follows("light_electricity_generator", generator(), power, |g| g.panel(AT));
}

const CLOCHE: &str = "cloche[facing=north,part=0]";

/// 种着小麦的园艺玻璃罩：有土、水、骨粉和电。
fn cloche() -> BlockEntity {
    let tech = sim::tech::Tech { energy: 16000, tanks: vec![Tank { fluid: water(), amount: 4000 }], ..Default::default() };
    BlockEntity { tech: Some(Box::new(tech)), ..filled(CLOCHE, &[(0, st("dirt", 1)), (1, st("wheat_seeds", 1)), (2, st("bone_meal", 4))]) }
}

/// 电量、长到哪了和肥料、液体、格子。
fn growing(b: &BlockEntity) -> (i64, [i32; 8], Vec<Tank>, Vec<Slot>) {
    let t = b.tech.as_deref().cloned().unwrap_or_default();
    (t.energy, t.v, t.tanks, b.items.clone())
}

// net-screens / 机器面板的数跟着走（沉浸工程的机器：客户端的方块实体）
#[test]
fn 玻璃罩的进度() {
    follows(CLOCHE, cloche(), growing, |g| g.seen(AT));
}

// net-screens / 机器面板的数跟着走（沉浸工程的机器：面板读的那一份）
#[test]
fn 玻璃罩的进度_面板() {
    follows(CLOCHE, cloche(), growing, |g| g.panel(AT));
}
