//! 场景测试：enchantments（openspec 变更 vanilla-extra-enchantments，specs/enchantments/spec.md）的「同步给客户端」和
//! 「存在物品上 / 另一个客户端看得到」。
//!
//! 走真的 QUIC 连接，附魔用手写的小数据包；名字以 `jar_` 开头的要读本机的官方 26.3 jar，找不到就失败。
//! 重读以后发了几个包在 `crates/server/tests/scenario/dedicated_server/enchantments.rs` 数。

use crate::camera::Controller;
use crate::multiplayer::connect::{Connector, Progress, RemoteSession};
use crate::options::Act;
use crate::scenario_remote_world::{LONG, Remote, TempDir, nap, person};
use crate::testkit::{Flat, with_mods};
use glam::{DVec3, IVec3};
use net::{Bytes, Identity, Net, NetConfig, QuicBind, Scheme, ServerAuth, ServerConfig};
use protocol::game::commands::{ClientboundEnchantments, EnchantmentEntry, EnchantmentTag};
use protocol::{
    ClientOptions, ConnectionHandle, GameProfile, HANDSHAKE_VERSION, Protocols, RegistryAccess, RegistryEntry, ServerConnectionListener, ServerData, ServerEvent,
    ServerHooks, ServerOptions,
};
use server::{DedicatedServer, Tuning, WorldSetup};
use sim::attribute::MINING_EFFICIENCY;
use sim::commands::Commands;
use sim::enchantment::{CURSE, ENCHANTMENTS, Enchantments, TOOLTIP_ORDER, read};
use sim::player::GameMode;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Instant;
use world::{AIR, Identifier, STONE};

/// 客户端和假服务器用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).expect("网络起不来"));

const SHARPNESS: &str = "data/minecraft/enchantment/sharpness.json";
const CURSE_TAG: &str = "data/minecraft/tags/enchantment/curse.json";
const ZAP: &str = "data/t/enchantment/zap.json";

// ---------------------------------------------------------------- 数据包

/// 一种能附在铁剑上的附魔，权重 10、铁砧花费 1。
fn json(max: i32) -> String {
    format!(
        r#"{{"description":{{"translate":"rmc.test"}},"supported_items":"minecraft:iron_sword","weight":10,"max_level":{max},"anvil_cost":1,"slots":["mainhand"],
            "min_cost":{{"base":1,"per_level_above_first":11}},"max_cost":{{"base":21,"per_level_above_first":11}}}}"#
    )
}

/// 往 `packs` 目录里的数据包写一个文件。
fn write(packs: &Path, path: &str, text: &str) {
    let root = packs.join("rmc-test-pack");
    let meta = r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#;
    for (path, text) in [("pack.mcmeta", meta), (path, text)] {
        let f = root.join(path);
        std::fs::create_dir_all(f.parent().expect("有上级目录")).expect("建不了目录");
        std::fs::write(f, text).expect("写不了文件");
    }
}

/// 专用服务器的目录里放数据包的地方。
fn packs(dir: &TempDir) -> PathBuf {
    dir.0.join("world/datapacks")
}

/// 锋利最高 7 级、两种诅咒，和两个标签。
fn write_some(packs: &Path) {
    write(packs, SHARPNESS, &json(7));
    write(packs, "data/minecraft/enchantment/binding_curse.json", &json(1));
    write(packs, "data/minecraft/enchantment/vanishing_curse.json", &json(1));
    write(packs, "data/minecraft/tags/enchantment/curse.json", r#"{"values":["minecraft:binding_curse","minecraft:vanishing_curse"]}"#);
    let order = r#"{"values":["minecraft:vanishing_curse","minecraft:sharpness","minecraft:binding_curse"]}"#;
    write(packs, "data/minecraft/tags/enchantment/tooltip_order.json", order);
}

// ---------------------------------------------------------------- 看注册表

fn ids(all: &Enchantments) -> Vec<&str> {
    all.iter().map(|e| e.id.as_str()).collect()
}

fn tagged<'a>(all: &'a Enchantments, tag: &str) -> Vec<&'a str> {
    all.tagged(tag).map(|e| e.id.as_str()).collect()
}

fn max(all: &Enchantments, id: &str) -> Option<i32> {
    all.get(id).map(|e| e.max_level)
}

fn on_server(server: &DedicatedServer) -> Arc<Enchantments> {
    server.game().cmd.engine.enchantments().clone()
}

// ---------------------------------------------------------------- 连接

fn protocols() -> Protocols {
    Protocols::game(Arc::default()).expect("协议表")
}

/// 连到刚进游戏阶段为止：副本里只有配置阶段给的，游戏里的包一个都还没收。`tick` 推进服务器。
#[track_caller]
fn connect(address: &str, mut tick: impl FnMut()) -> Box<RemoteSession> {
    let mut c = Connector::start(&NET, ServerAuth::Insecure, address, protocols(), ClientOptions::new("Alice")).unwrap_or_else(|f| panic!("{address} 没有开始连：{f:?}"));
    let end = Instant::now() + LONG;
    loop {
        tick();
        match c.poll() {
            Progress::Joined(s) => return s,
            Progress::Failed(f) => panic!("应当连上：{f:?}"),
            Progress::Going(step) => assert!(Instant::now() < end, "一直进不了游戏：{step:?}"),
        }
        nap();
    }
}

// ---------------------------------------------------------------- 进服务器

// enchantments / 同步给客户端 / 进服务器（手写的数据包，没有官方 jar）
#[test]
fn registry_is_there_on_join() {
    let dir = TempDir::thick("");
    write_some(&packs(&dir));
    write(&packs(&dir), "data/a/enchantment/zap.json", &json(2));
    let mut server = dir.start();
    let s = connect(&format!("quic://{}", server.quic_addr().expect("没有听 QUIC")), || server.tick());

    let mine = &s.replica.enchantments;
    // 先比路径再比命名空间，所以 `a:zap` 在最后
    assert_eq!(ids(mine), ["minecraft:binding_curse", "minecraft:sharpness", "minecraft:vanishing_curse", "a:zap"]);
    assert_eq!(max(mine, "minecraft:sharpness"), Some(7));
    assert_eq!(tagged(mine, CURSE), ["minecraft:binding_curse", "minecraft:vanishing_curse"]);
    assert_eq!(tagged(mine, TOOLTIP_ORDER), ["minecraft:vanishing_curse", "minecraft:sharpness", "minecraft:binding_curse"]);
    let sharp = mine.get("minecraft:sharpness").expect("有锋利");
    assert_eq!((sharp.weight, sharp.anvil_cost, sharp.min_cost.calculate(2), sharp.max_cost.calculate(2)), (10, 1, 12, 32));
    assert!(sharp.supports("minecraft:iron_sword") && !sharp.supports("minecraft:iron_pickaxe"));
    assert_eq!(**mine, *on_server(&server), "别的内容也和服务端的一样");
}

// enchantments / 同步给客户端 / 进服务器
#[test]
fn jar_43_enchantments_on_join() {
    with_mods(concat!(module_path!(), "::jar_43_enchantments_on_join"), &[&vanilla_extra::MOD], || {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这个测试必须有它");
        let hooks = crate::hooks::shared();
        let (dir, home) = (TempDir::thick(""), TempDir::new());
        write(&packs(&dir), SHARPNESS, &json(7));
        let setup = WorldSetup { hooks: hooks.clone(), jar: Some(jar), ..WorldSetup::plain() };
        let mut server = DedicatedServer::start(&dir.0, Tuning { log: false, ..Tuning::default() }, setup).unwrap_or_else(|e| panic!("服务器起不来：{e}"));
        let r = Remote::enter_with(&mut server, &home, Scheme::Quic, hooks);

        let mine = &r.c.replica.enchantments;
        assert_eq!(mine.len(), 43);
        assert_eq!(max(mine, "minecraft:sharpness"), Some(7));
        assert_eq!(max(mine, "minecraft:smite"), Some(5), "没盖掉的还是官方的");
        assert_eq!(tagged(mine, CURSE), ["minecraft:binding_curse", "minecraft:vanishing_curse"]);
        assert!(mine.has_tag(TOOLTIP_ORDER, "minecraft:sharpness"));
        assert_eq!(**mine, *on_server(&server), "别的内容也和服务端的一样");
    });
}

// ---------------------------------------------------------------- 联机挖方块

// enchantment-effects / 装备的属性 / 联机挖方块（openspec 变更 enchantment-effects，任务 4.1）
// 石头每刻挖 (8 + 26) / 1.5 / 30 = 0.756，2 刻；客户端不知道有效率时是 8 / 45 = 0.178，要 6 刻；服务端不知道时
// 2 刻只算到 0.36，不到 0.7（`ServerPlayerGameMode.handleBlockBreakAction`），不认，方块闪回来
#[test]
fn jar_mining_with_efficiency() {
    with_mods(concat!(module_path!(), "::jar_mining_with_efficiency"), &[&vanilla_extra::MOD], || {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这个测试必须有它");
        let hooks = crate::hooks::shared();
        let (dir, home) = (TempDir::thick(""), TempDir::new());
        let setup = WorldSetup { hooks: hooks.clone(), jar: Some(jar), ..WorldSetup::plain() };
        let mut server = DedicatedServer::start(&dir.0, Tuning { log: false, ..Tuning::default() }, setup).unwrap_or_else(|e| panic!("服务器起不来：{e}"));
        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, hooks);
        // 朝南平视，准星指着眼前那一格
        let rock = r.settle(&mut server).floor().as_ivec3() + IVec3::new(0, 1, 2);
        (r.c.game.player.y_rot, r.c.game.player.x_rot) = (0.0, 0.0);
        server.execute_console("gamemode survival Alice");
        server.execute_console(r#"item replace entity Alice weapon.mainhand with minecraft:diamond_pickaxe[minecraft:enchantments={"minecraft:efficiency":5}]"#);
        let bonus = |p: &sim::player::Player| p.attribute_value(MINING_EFFICIENCY);
        r.wait(&mut server, "客户端拿着镐，照服务端给的属性算", |_, r| {
            let g = &r.c.game;
            g.player.mode == GameMode::Survival && g.inv.selected_stack().is_some_and(|s| s.name() == "diamond_pickaxe") && bonus(&g.player) == 26.0
        });
        assert_eq!(person(&mut server, |g| bonus(&g.player)), Some(26.0), "服务端也是");

        let at = rock.to_array();
        let mine = |r: &Remote| r.c.replica.chunk.block(at);
        for round in 0..5 {
            server.execute_console(&format!("setblock {} {} {} minecraft:stone", at[0], at[1], at[2]));
            r.wait(&mut server, "客户端看见石头", |_, r| mine(r) == STONE && r.block(at) == Some(STONE));
            r.c.act(Act::Attack, true);
            let mut n = 0;
            while mine(&r) != AIR {
                r.frame(&mut server);
                n += 1;
                assert!(n < 60, "第 {round} 块：一直没挖掉");
            }
            r.c.act(Act::Attack, false);
            // 上一块挖完要歇 5 刻（`MultiPlayerGameMode.destroyDelay`），按着的时候才减
            let slowest = if round == 0 { 2 } else { 7 };
            assert!((2..=slowest).contains(&n), "第 {round} 块：客户端挖了 {n} 刻");

            // 从这时起到服务端确认、再过 20 刻，客户端这一格一直是空的
            let (mut left, end) = (20, Instant::now() + LONG);
            while left > 0 {
                r.frame(&mut server);
                assert_eq!(mine(&r), AIR, "第 {round} 块：闪回来了");
                let agreed = server.block(at[0], at[1], at[2]) == Some(AIR) && r.c.replica.chunk.pending.is_empty();
                left -= agreed as i32;
                assert!(Instant::now() < end, "第 {round} 块：服务端一直不认");
                nap();
            }
            assert_eq!(r.block(at), Some(AIR), "画面里也没了");
        }
    });
}

// ---------------------------------------------------------------- 着火的箭

// player-bow / 附了魔的弓 / 火矢（联机的客户端看得到箭上的火，灭了也知道）
#[test]
fn burning_arrow_is_seen() {
    let (dir, home) = (TempDir::thick(""), TempDir::new());
    let mut server = dir.start();
    let mut r = Remote::enter(&mut server, &home, Scheme::Quic);
    r.settle(&mut server);
    let arrow = world::blocks::reg().item("minecraft:arrow").expect("有箭");
    let shot = person(&mut server, |g| g.mobs.shoot_arrow_by_player(g.id, &g.player, arrow, 0.5, 1.0, false, sim::mob::Pickup::Disallowed));
    assert!(shot.is_some(), "前提：射出去了");
    let set = |server: &mut DedicatedServer, fire: i16| {
        person(server, |g| g.mobs.shots.iter_mut().filter_map(|s| s.arrow.as_mut()).map(|a| a.fire = fire).count())
    };
    let seen = |r: &Remote| r.c.replica.entities.shots().iter().find_map(|s| s.arrow).map(|a| a.fire > 0);
    r.wait(&mut server, "看得见箭，没着火", |_, r| seen(r) == Some(false));
    for (fire, burning) in [(2000, true), (0, false)] {
        assert_eq!(set(&mut server, fire), Some(1), "前提：服务端有这一支箭");
        r.wait(&mut server, "箭上的火跟着变", |_, r| seen(r) == Some(burning));
    }
}

// ---------------------------------------------------------------- 重新读数据包

// enchantments / 同步给客户端 / 重新读数据包：在线的每个人都跟着变，之后进来的也是新的
#[test]
fn reload_reaches_everyone_online() {
    let (dir, homes) = (TempDir::thick(""), [TempDir::new(), TempDir::new(), TempDir::new()]);
    write_some(&packs(&dir));
    let mut server = dir.start();
    let mut a = Remote::enter(&mut server, &homes[0], Scheme::Quic);
    let mut b = Remote::enter_as("Bob", &mut server, &homes[1], Scheme::Ws);
    const ALL: [&str; 3] = ["minecraft:binding_curse", "minecraft:sharpness", "minecraft:vanishing_curse"];
    const CURSES: [&str; 2] = ["minecraft:binding_curse", "minecraft:vanishing_curse"];
    for r in [&a, &b] {
        assert_eq!((ids(&r.c.replica.enchantments), tagged(&r.c.replica.enchantments, CURSE)), (ALL.to_vec(), CURSES.to_vec()), "前提：两种诅咒");
    }

    // 标签变了每个人都知道；同时加的、改的附魔要重开世界才有
    write(&packs(&dir), CURSE_TAG, r#"{"values":["minecraft:sharpness"]}"#);
    write(&packs(&dir), ZAP, &json(3));
    write(&packs(&dir), SHARPNESS, &json(9));
    server.execute_console("reload");
    a.wait(&mut server, "两个人的诅咒都换了", |_, a| {
        b.alone();
        [a, &b].iter().all(|r| tagged(&r.c.replica.enchantments, CURSE) == ["minecraft:sharpness"])
    });
    // 之后进来的也是新的标签
    let mut c = Remote::enter_as("Carol", &mut server, &homes[2], Scheme::Quic);
    c.wait(&mut server, "新来的也是", |_, c| tagged(&c.c.replica.enchantments, CURSE) == ["minecraft:sharpness"]);
    for r in [&a, &b, &c] {
        let mine = &r.c.replica.enchantments;
        assert_eq!((ids(mine), max(mine, "minecraft:sharpness")), (ALL.to_vec(), Some(7)), "附魔还是打开世界时的");
        assert_eq!(**mine, *on_server(&server), "别的内容也和服务端的一样");
    }

    // 再换回来
    write(&packs(&dir), CURSE_TAG, r#"{"values":["minecraft:binding_curse","minecraft:vanishing_curse"]}"#);
    server.execute_console("reload");
    a.wait(&mut server, "都换回来了", |_, a| {
        b.alone();
        c.alone();
        [a, &b, &c].iter().all(|r| tagged(&r.c.replica.enchantments, CURSE) == CURSES)
    });
}

// enchantments / 同步给客户端 / 重新读数据包：单人走同一条路（换一整份命令引擎，等于重开世界读到了别的）
#[test]
fn reload_in_singleplayer() {
    let feet = DVec3::new(0.5, 64.0, 0.5);
    let mut c = Controller::new(feet, GameMode::Creative);
    c.game.place(feet, 0.0, 0.0);
    let (mut w, mut fx) = (Flat::default(), crate::fx::Fx::new(crate::sound::Sounds::without_device(None)));
    let mut tick = |c: &mut Controller| c.frame(0.05, &mut w, &mut fx);
    tick(&mut c);
    assert!(c.replica.enchantments.is_empty(), "前提：没有数据包，也没有附魔");
    let dir = TempDir::new();
    for level in [3, 4] {
        write(&dir.0, ZAP, &json(level));
        c.game.cmd.engine = Commands::new(Some(dir.0.clone()), &c.game.lv.hooks);
        (0..2).for_each(|_| tick(&mut c));
        assert_eq!((ids(&c.replica.enchantments), max(&c.replica.enchantments, "t:zap")), (vec!["t:zap"], Some(level)));
        // 再读一遍，内容一样：不再发，副本还是原来那一份
        let had = c.replica.enchantments.clone();
        c.game.cmd.engine = Commands::new(Some(dir.0.clone()), &c.game.lv.hooks);
        (0..3).for_each(|_| tick(&mut c));
        assert!(Arc::ptr_eq(&had, &c.replica.enchantments), "没有变时不发");
    }
    assert!(c.replica.unknown.is_empty(), "有没人认的包：{:?}", c.replica.unknown);
}

// ---------------------------------------------------------------- 坏的一条

fn id(s: &str) -> Identifier {
    Identifier::try_parse(s).unwrap_or_else(|| panic!("{s} 不是合法的名字"))
}

/// 三条好的中间夹着三条坏的：不是合法的写法、不是 UTF-8、少了该有的。好的最高 `level` 级。
fn entries(level: i32) -> Vec<(Identifier, Bytes)> {
    let good = || Bytes::from(json(level).into_bytes());
    vec![
        (id("t:a"), good()),
        (id("t:bad_text"), Bytes::from_static(br#"{"description":"#)),
        (id("t:bad_utf8"), Bytes::from_static(b"{\xff\xfe}")),
        (id("t:lacking"), Bytes::from_static(b"{}")),
        (id("t:y"), good()),
        (id("t:z"), good()),
    ]
}

/// 标签写的是 [`entries`] 里的第几个，坏的也占着位置。
fn tags() -> [(Identifier, Vec<u32>); 2] {
    [(id(CURSE), vec![5]), (id(TOOLTIP_ORDER), vec![5, 2, 4, 0])]
}

/// 坏的没有，其余的都在，标签没有错位。
#[track_caller]
fn only_the_good(all: &Enchantments, level: i32) {
    assert_eq!(ids(all), ["t:a", "t:y", "t:z"]);
    assert!(all.iter().all(|e| e.max_level == level), "{all:?}");
    assert_eq!(tagged(all, CURSE), ["t:z"]);
    assert_eq!(tagged(all, TOOLTIP_ORDER), ["t:z", "t:y", "t:a"]);
    assert!(all.has_tag(CURSE, "t:z") && !all.has_tag(CURSE, "t:y") && !all.has_tag(CURSE, "t:a"));
}

/// 配置阶段给这些注册表的服务器。真的服务器读数据包时就把坏的去掉了，发不出来。
struct Give(Arc<RegistryAccess>);

impl ServerHooks for Give {
    fn server_data(&mut self, _: &GameProfile) -> Arc<ServerData> {
        Arc::new(ServerData { brand: "rmc-test".into(), registries: self.0.clone(), ..Default::default() })
    }
}

struct FakeServer {
    inner: ServerConnectionListener,
    hooks: Give,
    player: Option<ConnectionHandle>,
}

impl FakeServer {
    fn new(registries: RegistryAccess) -> FakeServer {
        let mut config = ServerConfig::new(HANDSHAKE_VERSION);
        config.quic = Some(QuicBind { addr: "127.0.0.1:0".parse().expect("地址"), identity: Identity::self_signed(&["localhost"]).expect("证书") });
        let listener = NET.listen(config).expect("听不了");
        FakeServer { inner: ServerConnectionListener::new(listener, protocols(), ServerOptions::default()), hooks: Give(Arc::new(registries)), player: None }
    }

    fn tick(&mut self) {
        self.inner.tick(&mut self.hooks);
        self.inner.process(&mut self.player, |player: &mut Option<ConnectionHandle>, e| {
            if let ServerEvent::PlayerJoined { connection, .. } = e {
                *player = Some(connection);
            }
        });
    }
}

/// 两边一起推进，直到客户端的副本成了这样；连接一直没断。
#[track_caller]
fn until(server: &mut FakeServer, s: &mut RemoteSession, what: &str, done: impl Fn(&FakeServer, &Enchantments) -> bool) {
    let end = Instant::now() + LONG;
    loop {
        server.tick();
        crate::replica::deliver(&mut s.connection, &mut s.replica);
        assert_eq!(s.replica.lost, None, "连接断了");
        if done(server, &s.replica.enchantments) {
            return;
        }
        assert!(Instant::now() < end, "等不到：{what}");
        nap();
    }
}

// enchantments / 同步给客户端 / 坏的一条：配置阶段给的、游戏里换掉的都一样
#[test]
fn bad_entries_are_skipped() {
    let key = id("minecraft:enchantment");
    let list = entries(3).into_iter().map(|(id, data)| RegistryEntry { id, data, known_pack: None }).collect();
    let mut built = RegistryAccess::builder().dynamic(key, list);
    for (tag, members) in tags() {
        built = built.tag(key, tag, members);
    }
    let built = built.build().expect("注册表");
    let all = (*protocol::content::registries()).clone().with(built.registry(key).expect("刚放进去").clone());
    let mut server = FakeServer::new(all);
    let address = format!("quic://{}", server.inner.listener().quic_addr().expect("没有听 QUIC"));
    let log = world::log::Capture::start();
    let mut s = connect(&address, || server.tick());
    only_the_good(&s.replica.enchantments, 3);
    for bad in ["t:bad_text", "t:bad_utf8", "t:lacking"] {
        assert!(log.has(bad), "{bad} 应写日志：{:?}", log.lines());
    }

    until(&mut server, &mut s, "服务端那边也进了游戏", |server, _| server.player.is_some());
    let player = server.player.clone().expect("刚等到");
    let first = |all: &Enchantments| max(all, "t:a");
    let entries = entries(4).into_iter().map(|(id, data)| EnchantmentEntry { id, data }).collect();
    let tags = tags().into_iter().map(|(id, members)| EnchantmentTag { id, members }).collect();
    player.send(ClientboundEnchantments { entries, tags }).unwrap_or_else(|e| panic!("包应发得出去：{e:?}"));
    until(&mut server, &mut s, "换掉了", |_, all| first(all) == Some(4));
    only_the_good(&s.replica.enchantments, 4);

    // 连接还能用：后面的包照收
    let good = EnchantmentEntry { id: id("t:a"), data: Bytes::from(json(5).into_bytes()) };
    player.send(ClientboundEnchantments { entries: vec![good], tags: vec![] }).unwrap_or_else(|e| panic!("包应发得出去：{e:?}"));
    until(&mut server, &mut s, "后面的包也收到了", |_, all| first(all) == Some(5));
    assert_eq!(ids(&s.replica.enchantments), ["t:a"]);
    assert!(s.connection.closed().is_none(), "连接不断");
}

// ---------------------------------------------------------------- 存在物品上

// enchantments / 存在物品上 / 另一个客户端看得到
#[test]
fn others_see_the_enchanted_sword() {
    let (dir, homes) = (TempDir::thick(""), [TempDir::new(), TempDir::new()]);
    write_some(&packs(&dir));
    let mut server = dir.start();
    let mut a = Remote::enter(&mut server, &homes[0], Scheme::Quic);
    let mut b = Remote::enter_as("Bob", &mut server, &homes[1], Scheme::Quic);
    let alice = a.c.replica.own.id();
    assert_ne!(alice, b.c.replica.own.id(), "前提：不是同一个人");
    // 乙的客户端里甲手上的那一叠
    let held = |b: &Remote| b.c.replica.entities.people.list().iter().find(|p| p.id == alice).map(|p| p.inv.selected_stack());
    a.wait(&mut server, "乙看得见甲", |_, _| {
        b.alone();
        held(&b).is_some()
    });
    assert_eq!(held(&b), Some(None), "前提：甲手上没有东西");

    let out = server.execute_console(r#"item replace entity Alice weapon.mainhand with minecraft:iron_sword[minecraft:enchantments={"minecraft:sharpness":5}]"#);
    let want = vec![("minecraft:sharpness".to_string(), 5)];
    let given = person(&mut server, |g| g.inv.selected_stack()).flatten().unwrap_or_else(|| panic!("前提：甲拿着东西：{out:?}"));
    assert_eq!((given.name(), read(&given, ENCHANTMENTS)), ("iron_sword", want.clone()), "前提：服务端那边是锋利 5 的铁剑");

    a.wait(&mut server, "乙看到甲拿着东西", |_, _| {
        b.alone();
        held(&b).flatten().is_some()
    });
    let seen = held(&b).flatten().expect("刚等到");
    assert_eq!((seen.name(), seen.count, read(&seen, ENCHANTMENTS)), ("iron_sword", 1, want));
}
