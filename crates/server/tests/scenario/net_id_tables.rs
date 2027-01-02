//! 场景测试：物品堆写内容不写编号、进游戏前比对内容表（openspec 变更 net-id-tables，`specs/net-id-tables/spec.md`）。
//! 「两个进程的表不一样」把这个测试程序再起一次；连服务器的用真的专用服务器和 QUIC 客户端，只用回环地址，端口由系统分配。
//! 「潜影盒的提示框」是客户端的事，在 `crates/client/src/scenario_net_id_tables.rs`。

use game::Game;
use glam::DVec3;
use net::{Address, Bytes, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::entity::{ClientboundAddEntity, ClientboundSetEntityData, DataValue};
use protocol::game::types::{DATA, ITEM_STACK, ItemStack, MAX_DATA};
use protocol::{
    ByteReader, ClientConnection, ClientEvent, ClientOptions, CodecError, Component, ConnectionProtocol, FriendlyByteBuf, GameProfile, HANDSHAKE_VERSION, PacketFlow,
    ProtocolInfo, Protocols, RegistryAccess, RegistrySnapshot, StreamCodec,
};
use server::stack::{self, MAX_DEPTH, write};
use server::sync::item;
use server::{DedicatedServer, EmbeddedHooks, Server, Tuning, WorldSetup};
use sim::item::{Burst, Firework, MAX_CONTENTS, Name, Slot, Stack};
use sim::player::GameMode;
use sim::tech::mek::{Mek, storage::Carried};
use sim::tech::ItemData;
use sim::components;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use world::Identifier;
use world::blocks::{ITEM_BASE, reg};

// ---------------- 物品 ----------------

fn named(name: &str) -> Stack {
    Stack::named(name, 1).unwrap_or_else(|| panic!("前提：应有物品 {name}"))
}

fn own(path: &str) -> Identifier {
    Identifier::of("rust_mc", path).expect("合法的名字")
}

/// 三份火药、两颗不一样的星。
fn rocket() -> Firework {
    let star = Burst { shape: 2, colors: vec![0xFF0000, 0x00FF00], fade: vec![0x0000FF], trail: true, twinkle: false };
    let creeper = Burst { shape: 3, colors: vec![0x123456], fade: vec![], trail: false, twinkle: true };
    Firework { flight: 3, bursts: vec![star, creeper] }
}

fn star() -> Firework {
    Firework { flight: 1, bursts: vec![Burst { shape: 4, colors: vec![0xABCDEF], fade: vec![0x010203, 0x040506], trail: false, twinkle: true }] }
}

/// 起过名字的烟火之星：带着两样数据。
fn token() -> Stack {
    named("firework_star").with_firework(&star()).with_title(Name::new("老伙计"))
}

/// 是 [`token`] 那颗。
fn check_token(s: &Stack) {
    assert_eq!((s.name(), s.count, s.title().as_str()), ("firework_star", 1, "老伙计"));
    assert_eq!(s.firework(), &star());
}

/// 每一种附加内容各一件，和它写成的组件。
fn specials() -> Vec<(Stack, Vec<&'static str>)> {
    vec![
        (Stack { count: 5, ..named("firework_rocket").with_firework(&rocket()) }, vec!["firework"]),
        (named("firework_star").with_firework(&star()), vec!["firework"]),
        (token(), vec!["title", "firework"]),
        (named("energy_tablet").with_tech(ItemData::Joules(1234)), vec!["tech"]),
        (named("stick").with_comps(components::load(r#"{"minecraft:max_stack_size":7,"!minecraft:rarity":{}}"#)), vec!["patch"]),
        (Stack { damage: 300, ..named("diamond_pickaxe") }.with_title(Name::new("旧镐")), vec!["damage", "title"]),
        (Stack { tag: 41, ..named("filled_map") }, vec!["tag"]),
    ]
}

// ---------------- 编码 ----------------

fn bytes(i: &ItemStack) -> Vec<u8> {
    let mut o = FriendlyByteBuf::new();
    ITEM_STACK.encode(&mut o, i).unwrap_or_else(|e| panic!("写不成包：{e:?}"));
    o.into_vec()
}

fn decode(data: &mut ByteReader) -> ItemStack {
    ITEM_STACK.decode(data).unwrap_or_else(|e| panic!("包读不出来：{e:?}"))
}

/// 读，顺便看只检查的那条路说的一样：同样收，或者同一个原因不收。
#[track_caller]
fn read(i: &ItemStack) -> Result<Slot, CodecError> {
    let got = stack::read(i);
    assert_eq!(stack::check(i).err().map(|e| e.0), got.as_ref().err().map(|e| e.0.clone()), "{i:?}");
    got
}

/// 写成字节再读回来。
fn sent(s: &Stack) -> Slot {
    let data = bytes(&write(s));
    let r = &mut ByteReader::new(&data);
    let i = decode(r);
    assert_eq!(r.remaining(), 0, "{} 没读完", s.name());
    read(&i).unwrap_or_else(|e| panic!("{} 读不出来：{e:?}", s.name()))
}

/// 手写一个组件的内容。
fn raw(f: impl FnOnce(&mut FriendlyByteBuf)) -> Bytes {
    let mut o = FriendlyByteBuf::new();
    f(&mut o);
    o.into_vec().into()
}

fn text(s: &str) -> Bytes {
    raw(|o| o.write_utf_max(s, 1 << 18).expect("前提：文字写得下"))
}

/// 一件带着一个组件的物品，读出来是什么。
fn read_with(item: &str, component: &str, data: Bytes) -> Result<Slot, CodecError> {
    read(&ItemStack { components: vec![(own(component), data)], ..ItemStack::new(named(item).id, 1) })
}

fn component_names(i: &ItemStack) -> Vec<&'static str> {
    i.components
        .iter()
        .map(|(n, _)| {
            assert_eq!(n.namespace(), "rust_mc", "{n}");
            n.path()
        })
        .collect()
}

// ---------------- 物品堆写内容不写编号 ----------------

/// 子进程从这个环境变量拿包的字节（十六进制）。有它就是在子进程里。
const CHILD: &str = "RMC_TEST_NET_ID_TABLES";
/// 子进程全部查完以后印出来。
const DONE: &str = "RMC-CHILD-DONE:";

// net-id-tables / 物品堆写内容不写编号 / 两个进程的表不一样
#[test]
fn 两个进程的表不一样() {
    if let Ok(hex) = std::env::var(CHILD) {
        let data: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("十六进制")).collect();
        let r = &mut ByteReader::new(&data);
        let known = [sim::item::is_title_registered("老伙计"), sim::item::is_firework_registered(&star()), sim::item::is_firework_registered(&rocket())];
        assert_eq!(known, [false; 3], "前提：这个进程里还没有这几样，内容只能从包里来");
        let mut next = || read(&decode(r)).expect("子进程应读得出来").expect("不是空的");
        let (token, fire) = (next(), next());
        check_token(&token);
        assert_eq!((fire.name(), fire.count, fire.firework()), ("firework_rocket", 5, &rocket()));
        println!("{DONE}");
        return;
    }

    let token = token();
    check_token(&token);
    let fire = Stack { count: 5, ..named("firework_rocket").with_firework(&rocket()) };
    let data = [bytes(&write(&token)), bytes(&write(&fire))].concat();
    let hex: String = data.iter().map(|b| format!("{b:02x}")).collect();

    let module = module_path!().split_once("::").expect("在模块里").1;
    let out = Command::new(std::env::current_exe().expect("找不到测试程序"))
        .args([format!("{module}::两个进程的表不一样").as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, hex)

        .output()
        .expect("起不了子进程");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "子进程失败了：\n{stdout}\n{stderr}");
    assert!(stdout.contains(DONE), "子进程没有真的跑：\n{stdout}\n{stderr}");
}

// net-id-tables / 物品堆写内容不写编号 / 每一种内容都到
#[test]
fn 每一种内容都到() {
    let mut got = Vec::new();
    for (s, want) in specials() {
        assert_eq!(component_names(&write(&s)), want, "{} 的组件（design.md D1）", s.name());
        let r = sent(&s).expect("不是空的");
        assert!(r.contents().is_empty(), "{} 没有装着东西：{r:?}", s.name());
        got.push(r);
    }
    let [fire, burst, titled, tablet, stick, pickaxe, map]: [Stack; 7] = got.try_into().expect("七件");
    assert_eq!((fire.name(), fire.count, fire.firework()), ("firework_rocket", 5, &rocket()));
    assert_eq!((burst.name(), burst.firework()), ("firework_star", &star()));
    check_token(&titled);
    assert_eq!((tablet.name(), tablet.tech()), ("energy_tablet", Some(&ItemData::Joules(1234))));
    assert_eq!((stick.name(), stick.max()), ("stick", 7));
    assert!(matches!(components::patch(stick.comps()).get("minecraft:rarity"), Some(None)), "去掉的组件也要到：{}", components::save(stick.comps()));
    assert_eq!((pickaxe.name(), pickaxe.damage, pickaxe.title().as_str()), ("diamond_pickaxe", 300, "旧镐"));
    assert_eq!((map.name(), map.tag), ("filled_map", 41));
}

// net-id-tables / 物品堆写内容不写编号 / 普通物品
#[test]
fn 普通物品() {
    let s = Stack { count: 64, ..named("stone") };
    let i = write(&s);
    assert_eq!(i, ItemStack::new(s.id, 64));
    let want = raw(|o| [64, s.id as i32, 0].iter().for_each(|n| o.write_var_int(*n)));
    assert_eq!(bytes(&i), want.to_vec(), "只有数量、物品编号和 0 个组件");
    assert_eq!(sent(&s), Some(s));
}

// net-id-tables / 物品堆写内容不写编号 / 同一个进程
#[test]
fn 同一个进程() {
    assert!(reg().items.len() > 1000, "前提：物品表是满的");
    for it in &reg().items {
        let s = Stack::new(it.id, it.max_stack.max(1));
        assert_eq!(sent(&s), Some(s.clone()), "{}", it.name);
        // 每一种物品都可能磨损、起名字、带补丁
        let s = Stack { damage: 3, ..s }.with_title(Name::new("甲")).with_comps(components::load(r#"{"minecraft:max_stack_size":7}"#));
        assert_eq!(sent(&s), Some(s), "{}", it.name);
    }
    for (s, _) in specials() {
        assert_eq!(sent(&s), Some(s.clone()), "{}", s.name());
    }
    let s = named("shulker_box").with_contents(vec![Some(named("diamond"))]);
    assert_eq!(sent(&s), Some(s));
}

// net-id-tables / 物品堆写内容不写编号 / 同一个进程：刚收过电就拆下来的机器，`received` 不是 0（`mek/storage.rs` 拆的时候没有清）
#[test]
fn 同一个进程_刚收过电的能量立方() {
    let carried = |received| Carried { mek: Mek { energy: 5000, received, ..Mek::default() }, tanks: vec![] };
    for received in [0, 40] {
        let s = named("ultimate_energy_cube").with_tech(ItemData::Mek(Box::new(carried(received))));
        assert_eq!(sent(&s), Some(s), "received = {received}");
    }
}

// ---------------- 装着东西的物品把里面的写在自己身上 ----------------

// net-id-tables / 装着东西的物品把里面的写在自己身上（潜影盒里的 3 种东西跟着物品发）
#[test]
fn 潜影盒带着里面的东西() {
    let mut slots: Vec<Slot> = vec![None; 27];
    slots[0] = Some(Stack { count: 64, ..named("stone") });
    slots[13] = Some(Stack { count: 3, ..named("diamond") });
    slots[26] = Some(token());
    let r = sent(&named("shulker_box").with_contents(slots.clone())).expect("不是空的");
    let items = r.contents();
    assert_eq!(items, slots);
    let list: Vec<_> = items.iter().flatten().map(|s| (s.name(), s.count)).collect();
    assert_eq!(list, [("stone", 64), ("diamond", 3), ("firework_star", 1)]);
    check_token(&items[26].clone().expect("星"));
}

// net-id-tables / 装着东西的物品把里面的写在自己身上：通用机械的方块物品，同时带着科技数据
#[test]
fn 机器带着里面的东西() {
    let slots = vec![Some(Stack { count: 9, ..named("redstone") })];
    let data = ItemData::Mek(Box::new(Carried { mek: Mek { energy: 7, ..Mek::default() }, tanks: vec![] }));
    let s = named("ultimate_energy_cube").with_tech(data).with_contents(slots.clone());
    let r = sent(&s).expect("不是空的");
    assert_eq!(r.contents(), slots);
    assert_eq!(r, s);
}

// net-id-tables / 装着东西的物品把里面的写在自己身上 / 盒子里的盒子
#[test]
fn 盒子里的盒子() {
    let torch = Stack { count: 5, ..named("torch") };
    let toolbox = named("toolbox").with_contents(vec![Some(torch.clone())]);
    let s = named("crate").with_contents(vec![None, Some(toolbox)]);
    let i = write(&s);
    let (data, id) = (bytes(&i), raw(|o| o.write_var_int(torch.id as i32)));
    assert_eq!(data.windows(id.len()).filter(|w| *w == &id[..]).count(), 1, "工具箱里的只写一次");
    let r = sent(&s).expect("不是空的");
    let [None, Some(toolbox)] = r.contents() else { panic!("板条箱里的不对：{r:?}") };
    assert_eq!((r.name(), toolbox.name(), toolbox.contents()), ("crate", "toolbox", &[Some(torch)][..]));
}

// net-id-tables / 装着东西的物品把里面的写在自己身上 / 很多个装着东西的盒子
#[test]
fn 很多个装着东西的盒子() {
    let boxes: Vec<Slot> = (1..=100).map(|count| Some(named("shulker_box").with_contents(vec![None, Some(Stack { count, ..named("dirt") }), Some(token())]))).collect();
    let r = sent(&named("crate").with_contents(boxes.clone())).expect("不是空的");
    assert_eq!(r.contents().len(), 100);
    for (k, (got, want)) in r.contents().iter().zip(&boxes).enumerate() {
        let got = got.as_ref().unwrap_or_else(|| panic!("第 {k} 个盒子没了"));
        assert_eq!(got.contents()[1].as_ref().map(|s| (s.name(), s.count)), Some(("dirt", k as u8 + 1)));
        assert_eq!(Some(got), want.as_ref());
    }
}

// ---------------- 装着的东西的上限照原版 ----------------

fn clientbound_play() -> Arc<ProtocolInfo> {
    Protocols::game(Arc::default()).expect("包表建得起来").get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None)
}

// net-id-tables / 装着的东西的上限照原版 / 消息太大（掉落物的一条物品元数据未超过消息上限）
#[test]
fn 掉落物元数据带着三兆字节的容器() {
    const MIB: usize = 1 << 20;
    let title = format!("rmc-review1-dropped-container-{}", "名".repeat(8 << 10));
    let inside = named("stick").with_title(Name::new(&title));
    let boxed = named("shulker_box").with_contents(vec![Some(inside); 128]);

    let feet = DVec3::new(0.5, 64.0, 0.5);
    let mut g = Game::new(feet, GameMode::Survival);
    let (mut server, mut client) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端建得起来");
    g.drops.spawn_item(feet + DVec3::Z * 3.0, DVec3::ZERO, boxed.clone(), 20);
    server.receive(&mut g, &mut EmbeddedHooks);
    server.send(&mut g);
    client.tick(&mut ());
    let mut packets = Vec::new();
    client.process(&mut packets, |packets, event| match event {
        ClientEvent::Packet(p) => packets.push(p),
        ClientEvent::Bundle(all) => packets.extend(all),
        ClientEvent::Disconnected { reason, .. } => panic!("断开了：{reason}"),
        _ => {}
    });

    let mut added = packets.iter().filter_map(|p| p.get::<ClientboundAddEntity>());
    let id = added.next().expect("应当收到掉落物的生成包").id;
    assert!(added.next().is_none(), "前提：只生成了一个掉落物");
    let play = clientbound_play();
    let mut recovered = Vec::new();
    for p in packets.iter().filter_map(|p| p.get::<ClientboundSetEntityData>()).filter(|p| p.id == id) {
        let encoded = play.encode(p).expect("应当能编码收到的掉落物元数据包");
        assert!(encoded.len() <= 8 * MIB, "掉落物元数据包有 {} 字节", encoded.len());
        let packet = play.decode(&encoded).expect("应当能解码掉落物元数据包");
        let metadata = packet.get::<ClientboundSetEntityData>().expect("解出来的仍是实体元数据包");
        assert_eq!(metadata.id, id);
        for entry in &metadata.packed_items {
            if entry.id == item::STACK {
                assert!((3 * MIB..4 * MIB).contains(&entry.value.len()), "物品元数据有 {} 字节，前提是 3 MiB 以上", entry.value.len());
                let wire = item::read_stack(entry).expect("应当能读懂掉落物的物品元数据");
                let dropped = stack::read(&wire).expect("应当能还原掉落物的物品堆").expect("掉落物应当带着物品");
                recovered.push(dropped);
            }
        }
    }
    assert_eq!(recovered, [boxed], "应当收到掉落物的完整物品堆");
    assert!(client.closed().is_none(), "客户端应当还连着");
}

// net-id-tables / 装着的东西的上限照原版 / 消息太大（接收停住时延后发送大掉落物）
#[test]
fn 接收停住时大掉落物按队列余量补发() {
    use protocol::game::inventory::ClientboundSetCursorItem;
    use server::sync::entity::{Class, wire};

    const MIB: usize = 1 << 20;
    const BUSY: usize = 16 * MIB;
    const DROPS: usize = 6;
    let title = format!("rmc-review1-dropped-container-{}", "名".repeat(8 << 10));
    let inside = named("stick").with_title(Name::new(&title));
    let boxed = named("shulker_box").with_contents(vec![Some(inside); 128]);
    let contents = stack::write(&boxed);
    let size = bytes(&contents).len();
    assert!((3 * MIB..4 * MIB).contains(&size), "前提：单件容器有 3 MiB 多，实际 {size} 字节");

    let feet = DVec3::new(0.5, 64.0, 0.5);
    let mut g = Game::new(feet, GameMode::Survival);
    let (mut server, mut client) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端建得起来");
    let to = server.players[0].connection.clone();
    // 六件容器本身放得进 16 MiB 加一件的上界，先用一条鼠标物品包占去一件的空间。
    to.send(ClientboundSetCursorItem { contents }).expect("应当能预填发送队列");
    let preload = to.queued_bytes();
    let bound = BUSY + size + (64 << 10);
    assert!((size..BUSY).contains(&preload), "前提：已占用一件容器的空间，实际排队 {preload} 字节");
    assert!(preload + DROPS * size > bound, "前提：一次排入六件掉落物会超过上界");

    for i in 0..DROPS {
        let pos = feet + DVec3::new(i as f64, 0.0, 3.0);
        g.drops.spawn_item(pos, DVec3::ZERO, boxed.clone(), 20);
    }
    let expected: BTreeSet<_> = g.drops.list.iter().map(|d| wire(Class::Drop, d.id)).collect();
    assert_eq!(expected.len(), DROPS, "前提：六件掉落物各有编号");
    for _ in 0..DROPS {
        server.receive(&mut g, &mut EmbeddedHooks);
        server.send(&mut g);
        let queued = to.queued_bytes();
        assert!(queued <= bound, "接收停住时排了 {queued} 字节，上界是 {bound} 字节");
    }

    let mut added = BTreeSet::new();
    let mut received = BTreeSet::new();
    for _ in 0..=2 * DROPS {
        client.tick(&mut ());
        let mut packets = Vec::new();
        client.process(&mut packets, |packets, event| match event {
            ClientEvent::Packet(p) => packets.push(p),
            ClientEvent::Bundle(all) => packets.extend(all),
            ClientEvent::Disconnected { reason, .. } => panic!("断开了：{reason}"),
            _ => {}
        });
        for p in &packets {
            if let Some(add) = p.get::<ClientboundAddEntity>().filter(|p| expected.contains(&p.id)) {
                added.insert(add.id);
            }
            if let Some(data) = p.get::<ClientboundSetEntityData>().filter(|p| expected.contains(&p.id)) {
                for entry in data.packed_items.iter().filter(|v| v.id == item::STACK) {
                    assert!(added.contains(&data.id), "应先生成掉落物，再收到它的物品");
                    let wire = item::read_stack(entry).expect("应当能读懂掉落物的物品元数据");
                    let dropped = stack::read(&wire).expect("应当能还原掉落物的物品堆").expect("掉落物应当带着物品");
                    assert_eq!(dropped, boxed, "掉落物 {} 应当带着完整容器", data.id);
                    received.insert(data.id);
                }
            }
        }
        if received == expected {
            break;
        }
        server.receive(&mut g, &mut EmbeddedHooks);
        server.send(&mut g);
    }
    assert_eq!(added, expected, "恢复接收后应生成全部掉落物");
    assert_eq!(received, expected, "恢复接收后全部掉落物的物品元数据应到齐");
    assert!(client.closed().is_none() && to.transport().closed().is_none(), "连接应当保持打开");
}

/// 只读当前已经进接收队列的包，发送方由测试单独推进。
fn 读取内存连接(client: &mut ClientConnection) -> Vec<protocol::Received> {
    client.tick(&mut ());
    let mut packets = Vec::new();
    client.process(&mut packets, |packets, event| match event {
        ClientEvent::Packet(p) => packets.push(p),
        ClientEvent::Bundle(all) => packets.extend(all),
        ClientEvent::Disconnected { reason, .. } => panic!("断开了：{reason}"),
        _ => {}
    });
    packets
}

// net-id-tables / 装着的东西的上限照原版 / 消息太大（带大名字的普通掉落物也受排队限制）
#[test]
fn 接收停住时大名字的普通掉落物按余量补发() {
    use server::sync::entity::{Class, wire};

    const BUSY: usize = 16 << 20;
    const DROPS: usize = 26;
    let named_drop = named("stick").with_title(Name::new(&"名".repeat(1 << 18)));
    let size = bytes(&stack::write(&named_drop)).len();
    let bound = BUSY + size + (64 << 10);
    assert!(named_drop.contents().is_empty() && size >= (768 << 10), "前提：单件普通物品仅名字就有约 768 KiB");
    assert!(DROPS * size > bound, "前提：一批全发会超过排队上界");

    let feet = DVec3::new(0.5, 64.0, 0.5);
    let mut g = Game::new(feet, GameMode::Survival);
    let (mut server, mut client) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端建得起来");
    let to = server.players[0].connection.clone();
    for i in 0..DROPS {
        let pos = feet + DVec3::new((i % 5) as f64, 0.0, 3.0 + (i / 5) as f64);
        g.drops.spawn_item(pos, DVec3::ZERO, named_drop.clone(), 20);
    }
    let expected: BTreeSet<_> = g.drops.list.iter().map(|d| wire(Class::Drop, d.id)).collect();
    assert_eq!(expected.len(), DROPS, "前提：每件掉落物各有编号");

    // 前两轮只推进服务端，以便在不读包的情况下检查积压以及再次比较。
    let mut added = BTreeSet::new();
    let mut received = BTreeSet::new();
    for round in 0..=2 * DROPS {
        server.receive(&mut g, &mut EmbeddedHooks);
        server.send(&mut g);
        let queued = to.queued_bytes();
        assert!(queued <= bound, "普通掉落物排了 {queued} 字节，上界是 {bound} 字节");
        if round < 2 {
            assert!(queued >= BUSY, "前提：接收停住时已达到积压线");
            continue;
        }
        for p in 读取内存连接(&mut client) {
            if let Some(p) = p.get::<ClientboundAddEntity>().filter(|p| expected.contains(&p.id)) {
                added.insert(p.id);
            }
            if let Some(p) = p.get::<ClientboundSetEntityData>().filter(|p| expected.contains(&p.id)) {
                for entry in p.packed_items.iter().filter(|v| v.id == item::STACK) {
                    assert!(added.contains(&p.id), "应先生成掉落物，再收到它的物品");
                    let wire = item::read_stack(entry).expect("应当能读懂掉落物数据");
                    let actual = stack::read(&wire).expect("应当能还原物品").expect("掉落物应带着物品");
                    assert!(actual == named_drop, "掉落物 {} 的物品应带着完整名字", p.id);
                    received.insert(p.id);
                }
            }
        }
        if received == expected && to.queued_bytes() == 0 {
            break;
        }
    }
    assert_eq!(received, expected, "恢复接收后全部掉落物的物品应到齐");
    assert_eq!(to.queued_bytes(), 0, "应当排空发送队列");
}

// net-id-tables / 装着的东西的上限照原版 / 消息太大（盔甲架的三件大装备分批更新）
#[test]
fn 接收停住时盔甲架的三件大装备分批更新() {
    use protocol::game::inventory::ClientboundSetCursorItem;
    use server::sync::entity::{Class, wire};
    use server::sync::object::{self, ALL, GEAR, Thing};
    use sim::things::Stand;

    const MIB: usize = 1 << 20;
    const BUSY: usize = 16 * MIB;
    let inside = named("stick").with_title(Name::new(&"名".repeat(10923)));
    let boxed = named("shulker_box").with_contents(vec![Some(inside); 224]);
    // 直接设置三格，用带内容的物品覆盖同步的大包分支。
    let gear = ["胸口", "头上", "腿上"].map(|title| Some(boxed.clone().with_title(Name::new(title))));
    let sizes = gear.each_ref().map(|s| bytes(&stack::write(s.as_ref().unwrap())).len());
    assert!(sizes.iter().all(|s| (7 * MIB..7 * MIB + (64 << 10)).contains(s)), "前提：每件装备约 7 MiB，实际 {sizes:?} 字节");
    let bound = BUSY + sizes.into_iter().max().unwrap() + (64 << 10);

    let feet = DVec3::new(0.5, 64.0, 0.5);
    let pos = feet + DVec3::Z * 3.0;
    let mut g = Game::new(feet, GameMode::Survival);
    g.lv.stands.push(Stand { pos, old: pos, vel: DVec3::ZERO, yaw: 0.0, gear: [None, None, None], hit: 0, on_ground: true, key: 0 });
    let (mut server, mut client) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端建得起来");
    let to = server.players[0].connection.clone();
    server.receive(&mut g, &mut EmbeddedHooks);
    server.send(&mut g);
    let key = g.lv.stands[0].key;
    let id = wire(Class::Object, key);
    let initial = 读取内存连接(&mut client);
    let add = initial.iter().find_map(|p| p.get::<ClientboundAddEntity>().filter(|p| p.id == id)).expect("前提：先收到空盔甲架的生成包");

    let filler = stack::write(&boxed);
    for _ in 0..2 {
        to.send(ClientboundSetCursorItem { contents: filler.clone() }).expect("应当能预填发送队列");
    }
    let preload = to.queued_bytes();
    assert!(preload < BUSY && preload + sizes[0] > BUSY, "前提：第一件装备就会越过积压线，已排 {preload} 字节");
    assert!(preload + sizes.iter().sum::<usize>() > bound, "前提：三件一起发会超过排队上界");
    g.lv.stands[0].gear = gear.clone();

    let mut received = [None, None, None];
    for round in 0..12 {
        server.receive(&mut g, &mut EmbeddedHooks);
        server.send(&mut g);
        let queued = to.queued_bytes();
        assert!(queued <= bound, "盔甲架装备排了 {queued} 字节，上界是 {bound} 字节");
        if round == 0 {
            assert!(queued >= BUSY, "前提：第一轮应已排入大装备");
            continue;
        }
        for p in 读取内存连接(&mut client) {
            if let Some(p) = p.get::<ClientboundSetEntityData>().filter(|p| p.id == id) {
                for v in &p.packed_items {
                    if v.id == ALL {
                        let Thing::Stand(stand) = object::read(add.ty, key, pos, v, stack::read).expect("应当能还原盔甲架") else {
                            panic!("应当收到盔甲架");
                        };
                        received = stand.gear;
                    } else if let Some(dst) = v.id.checked_sub(GEAR).and_then(|k| received.get_mut(k as usize)) {
                        let wire = item::read_stack(v).expect("应当能读懂单格装备数据");
                        *dst = stack::read(&wire).expect("应当能还原单格装备");
                    }
                }
            }
        }
        if received == gear && to.queued_bytes() == 0 {
            break;
        }
    }
    assert!(received == gear, "恢复接收后，三格都应收到各自的完整装备");
    assert_eq!(to.queued_bytes(), 0, "应当排空发送队列");
}

// net-id-tables / 装着的东西的上限照原版 / 消息太大（非物品数据仍受原来的上限约束）
#[test]
fn 非物品数据仍限两兆字节() {
    const LIMIT: usize = 2 << 20;
    assert_eq!(MAX_DATA, LIMIT);

    let play = clientbound_play();
    let value = Bytes::from(vec![0x2a; LIMIT]);
    let mut packet = ClientboundSetEntityData { id: 1, packed_items: vec![DataValue { id: 0, serializer: 0, value: value.clone() }] };
    let encoded = play.encode(&packet).expect("正好 2 MiB 的非物品元数据应当能编码");
    let decoded = play.decode(&encoded).expect("正好 2 MiB 的非物品元数据应当能解码");
    assert!(decoded.get::<ClientboundSetEntityData>().expect("实体元数据包").packed_items[0].value == value, "非物品元数据应当完整");

    packet.packed_items[0].value = Bytes::from(vec![0x2a; LIMIT + 1]);
    let oversized = &packet.packed_items[0].value;
    assert!(play.encode(&packet).is_err(), "非物品元数据多一个字节也不能编码");
    assert!(DATA.encode(&mut FriendlyByteBuf::new(), oversized).is_err(), "通用 DATA 的编码上限仍是 2 MiB");
    let data = raw(|out| {
        out.write_var_int(oversized.len() as i32);
        out.write_bytes(oversized);
    });
    assert!(DATA.decode(&mut ByteReader::new(&data)).is_err(), "通用 DATA 的解码上限仍是 2 MiB");
}

// net-id-tables / 装着的东西的上限照原版 / 消息太大（掉落物年龄不能使用大物品序列化编号）
#[test]
fn 掉落物年龄拒绝物品序列化编号和多余字节() {
    let play = clientbound_play();
    let read_age = |serializer, value| {
        let id = server::sync::entity::wire(server::sync::entity::Class::Drop, 1);
        let packet = ClientboundSetEntityData { id, packed_items: vec![DataValue { id: item::AGE, serializer, value }] };
        let encoded = play.encode(&packet).expect("前提：元数据包能编码");
        let decoded = play.decode(&encoded).expect("前提：元数据包能解码到字段");
        let data = decoded.get::<ClientboundSetEntityData>().expect("应当读到实体元数据包");
        assert_eq!(data.packed_items, packet.packed_items, "前提：字段原样到了标量读取入口");
        item::read_int(&data.packed_items[0])
    };
    assert_eq!(read_age(1, Bytes::from_static(&[42])).expect("正常年龄应当能读"), 42);
    assert!(read_age(DataValue::LARGE_ITEM, Bytes::from_static(&[42])).is_err(), "合法的整数也不能用物品序列化编号");
    assert!(read_age(1, Bytes::from_static(&[42, 0])).is_err(), "标量后面多一个字节也不能读");
    assert!(read_age(DataValue::LARGE_ITEM, Bytes::from(vec![0; MAX_DATA + 1])).is_err(), "年龄不能借物品序列化编号绕过两兆字节上限");
}

// net-id-tables / 装着的东西的上限照原版 / 格数
#[test]
fn 格数() {
    let boxed = |n: usize| {
        let data = raw(|o| {
            o.write_var_int(n as i32);
            (0..n).for_each(|_| ITEM_STACK.encode(o, &write(&named("dirt"))).expect("写得成"));
        });
        read_with("shulker_box", "inside", data)
    };
    assert_eq!(MAX_CONTENTS, 256);
    assert_eq!(boxed(256).expect("256 格收得下").expect("不是空的").contents(), vec![Some(named("dirt")); 256]);
    assert!(boxed(257).is_err(), "257 格要当坏包");
}

/// 套了 `n` 层的板条箱，最里面是一颗钻石。直接写字节：自己写的不会超过上限。
fn nested(n: usize) -> ItemStack {
    let name = own("inside");
    let around = |len: usize| raw(|o| {
        // 1 格；里面：1 个板条箱、1 个组件，后面 `len` 个字节是它装着的
        [1, 1, named("crate").id as i32, 1].iter().for_each(|v| o.write_var_int(*v));
        o.write_identifier(name).expect("写得成");
        o.write_var_int(len as i32);
    });
    let last = raw(|o| {
        o.write_var_int(1);
        ITEM_STACK.encode(o, &write(&named("diamond"))).expect("写得成");
    });
    // 长度从里往外才算得出来
    let mut len = last.len();
    let mut heads: Vec<Bytes> = Vec::new();
    for _ in 1..n {
        heads.push(around(len));
        len += heads.last().expect("刚放进去").len();
    }
    let mut data = Vec::with_capacity(len);
    heads.iter().rev().for_each(|h| data.extend_from_slice(h));
    data.extend_from_slice(&last);
    ItemStack { components: vec![(name, data.into())], ..ItemStack::new(named("crate").id, 1) }
}

/// 在栈只有 256 KiB 的线程里跑：按层数递归的话会用完。
fn on_small_stack(body: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(256 << 10).spawn(body).expect("起不了线程").join().expect("线程里的断言");
}

// net-id-tables / 装着的东西的上限照原版 / 点击包里的预测也要检查格数和层数
#[test]
fn 点击解包时检查预测物品的格数和层数() {
    use protocol::game::inventory::{ContainerInput, ServerboundContainerClick};

    let protocols = Protocols::game(Arc::default()).expect("包表建得起来");
    let play = protocols.get(ConnectionProtocol::Play, PacketFlow::Serverbound).bind(None);
    let boxed = |count: usize| {
        let contents = raw(|o| {
            o.write_var_int(count as i32);
            for _ in 0..count {
                ITEM_STACK.encode(o, &ItemStack::EMPTY).expect("空格能编码");
            }
        });
        ItemStack { components: vec![(own("inside"), contents)], ..ItemStack::new(named("shulker_box").id, 1) }
    };
    for (limit, good, bad) in [("格数", boxed(MAX_CONTENTS), boxed(MAX_CONTENTS + 1)), ("层数", nested(MAX_DEPTH), nested(MAX_DEPTH + 1))] {
        for carried in [false, true] {
            for (stack, valid) in [(&good, true), (&bad, false)] {
                let click = ServerboundContainerClick {
                    container_id: 1,
                    state_id: 7,
                    slot_num: 0,
                    button_num: 0,
                    container_input: ContainerInput::Pickup,
                    changed_slots: vec![(0, ItemStack::EMPTY), (1, if carried { ItemStack::EMPTY } else { stack.clone() })],
                    carried_item: if carried { stack.clone() } else { ItemStack::EMPTY },
                };
                let encoded = play.encode(&click).expect("前提：点击包能编码");
                let decoded = play.decode(&encoded).expect("前提：点击包能解码到动作入口");
                assert_eq!(decoded.get::<ServerboundContainerClick>(), Some(&click));
                let field = if carried { "鼠标上的物品" } else { "变化格的物品" };
                if valid {
                    let up = server::action::read(&decoded).expect("到上限的预测应当能读成动作");
                    assert_eq!(up.state_id, Some(7));
                } else {
                    assert!(server::action::read(&decoded).is_none(), "{field}超出{limit}上限，应当在生成动作前拒绝");
                }
            }
        }
    }
}

// net-id-tables / 装着的东西的上限照原版 / 层数
#[test]
fn 层数() {
    assert_eq!(MAX_DEPTH, 512);
    let (good, bad) = (nested(512), nested(513));
    on_small_stack(move || {
        let s = read(&good).expect("512 层收得下").expect("不是空的");
        assert_eq!(write(&s), good, "再写出来一样");
        let (mut depth, mut at) = (0, &s);
        while let [Some(inner)] = at.contents() {
            (depth, at) = (depth + 1, inner);
        }
        assert_eq!((depth, at.name()), (512, "diamond"));
        // 在小栈里丢掉它
        drop(s);
        assert!(read(&bad).is_err(), "513 层要当坏包");
    });
}

// net-id-tables / 装着的东西的上限照原版 / 套得非常深
#[test]
fn 套得非常深() {
    let mut i = nested(330_000);
    let len = i.components[0].1.len();
    assert!((7 << 20..8 << 20).contains(&len), "前提：接近 8 MiB，现在 {len} 字节");
    on_small_stack(move || {
        assert!(read(&i).is_err(), "套了 33 万层");
        // 整条消息也从网上来
        let data = bytes(&i);
        i = decode(&mut ByteReader::new(&data));
        assert!(read(&i).is_err());
    });
}

// ---------------- 坏的物品堆不收 ----------------

/// 每一种组件都有的一批物品。
pub(crate) fn every_component() -> Vec<ItemStack> {
    let mut all: Vec<ItemStack> = specials().iter().map(|(s, _)| write(s)).collect();
    all.push(write(&named("shulker_box").with_contents(vec![Some(named("diamond"))])));
    let have: BTreeSet<&str> = all.iter().flat_map(component_names).collect();
    let want = ["damage", "title", "patch", "firework", "tech", "tag", "inside"];
    assert_eq!(have, BTreeSet::from(want), "前提：每一种组件都有");
    for i in &all {
        read(i).unwrap_or_else(|e| panic!("前提：没改过的读得出来：{i:?} {e:?}"));
    }
    all
}

// net-id-tables / 坏的物品堆不收 / 少一个字节
#[test]
fn 少一个字节() {
    for good in every_component() {
        for k in 0..good.components.len() {
            let mut i = good.clone();
            let data = &i.components[k].1;
            i.components[k].1 = data.slice(..data.len() - 1);
            assert!(read(&i).is_err(), "{} 少一个字节还收", i.components[k].0);
        }
    }
}

// net-id-tables / 坏的物品堆不收 / 不存在的物品
#[test]
fn 不存在的物品() {
    let extra = reg().items.iter().filter(|i| i.id >= ITEM_BASE).count() as u32;
    for id in [reg().states.len() as u32, ITEM_BASE - 1, ITEM_BASE + reg().items.len() as u32 + extra, u32::MAX] {
        assert!(reg().item_of(id).is_none(), "前提：{id} 不是物品");
        let i = ItemStack::new(id, 1);
        assert!(read(&i).is_err(), "{id}");
        // 盒子里面的也一样
        let data = raw(|o| {
            o.write_var_int(1);
            ITEM_STACK.encode(o, &i).expect("写得成");
        });
        assert!(read_with("shulker_box", "inside", data).is_err(), "盒子里的 {id}");
    }
}

// net-id-tables / 坏的物品堆不收 / 不存在的物品：方块物品的编号是默认状态，别的状态不是任何物品的编号
#[test]
fn 不是默认状态的方块不是物品编号() {
    let id = named("oak_stairs").id;
    let turned = reg().with(id, "half", "top");
    assert_ne!(turned, id, "前提：是另一个状态");
    assert!(reg().items.iter().all(|i| i.id != turned), "前提：没有物品用这个编号");
    assert!(read(&ItemStack::new(turned, 1)).is_err());
}

// net-id-tables / 坏的物品堆不收（重复的组件）
#[test]
fn 重复的组件() {
    for good in every_component() {
        for k in 0..good.components.len() {
            let mut i = good.clone();
            i.components.push(good.components[k].clone());
            assert!(read(&i).is_err(), "{} 写了两次还收", good.components[k].0);
        }
    }
}

// net-id-tables / 坏的物品堆不收（不认识的 `rust_mc:` 组件）
#[test]
fn 不认识的组件() {
    for data in [Bytes::new(), raw(|o| o.write_var_int(1))] {
        assert!(read_with("stone", "no_such_component", data).is_err());
    }
}

// net-id-tables / 坏的物品堆不收（组件放错了物品）
#[test]
fn 组件放错了物品() {
    let mut tried = BTreeSet::new();
    for good in every_component() {
        for (name, data) in &good.components {
            if ["firework", "tech"].contains(&name.path()) {
                tried.insert(name.path());
                assert!(read_with("stone", name.path(), data.clone()).is_err(), "石头带着 {name}");
            }
        }
    }
    assert_eq!(tried.len(), 2, "前提：两种都试了");
    // 这几种的 `tag` 是进程内的编号，不许直接写数字
    for item in ["firework_rocket", "energy_tablet"] {
        assert!(read_with(item, "tag", raw(|o| o.write_var_int(1))).is_err(), "{item} 带着编号");
    }
}

// net-id-tables / 坏的物品堆不收（数量超过 255）
#[test]
fn 数量超过_255() {
    let id = named("stone").id;
    assert_eq!(read(&ItemStack::new(id, 255)).expect("前提：255 个收得下"), Some(Stack::new(id, 255)));
    for count in [256, i32::MAX] {
        assert!(read(&ItemStack::new(id, count)).is_err(), "{count}");
    }
}

// net-id-tables / 坏的物品堆不收（读不懂的内容）
#[test]
fn 读不懂的内容() {
    let shape = |n: u8| read_with("firework_rocket", "firework", vec![1, 1, n, 0, 0, 0, 0].into());
    assert!(shape(4).is_ok(), "前提：第 4 种烟花有");
    assert!(shape(5).is_err(), "没有第 5 种烟花");


    for t in ["", "{", r#"{"NoSuchData":1}"#, r#"{"Joules":"x"}"#] {
        assert!(read_with("energy_tablet", "tech", text(t)).is_err(), "{t}");
    }
    for t in ["", "{", "7", "[".repeat(20_000).as_str()] {
        assert!(read_with("stick", "patch", text(t)).is_err(), "{:.30}", t);
    }

    let number = |n: i32| raw(|o| o.write_var_int(n));
    assert!(read_with("stone", "damage", number(65536)).is_err());
    assert!(read_with("stone", "title", vec![2, 0xFF, 0xFF].into()).is_err(), "不是 UTF-8");
}

// net-id-tables / 坏的物品堆不收（读不懂的内容）：补丁里不认识的组件，同上
#[test]
fn 补丁里不认识的组件() {
    assert!(read_with("stick", "patch", text(r#"{"minecraft:max_stack_size":7}"#)).is_ok(), "前提：认识的读得出来");
    assert!(read_with("stick", "patch", text(r#"{"no_such_mod:no_such_component":7}"#)).is_err());
}

// ---------------- 进游戏前比对内容表 ----------------

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(20);

static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).expect("网络起不来"));

/// 丢掉时删掉。要比用它的服务器先建，这样服务器先丢。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-net-id-tables-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("建不了临时目录");
        TempDir(path)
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

fn dedicated(dir: &TempDir) -> DedicatedServer {
    let text = "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=-1\nwhite-list=false\nlevel-type=minecraft:flat\nview-distance=2\n";
    std::fs::write(dir.0.join("server.properties"), text).expect("写不了文件");
    DedicatedServer::start(&dir.0, Tuning { log: false, ..Tuning::default() }, WorldSetup::plain()).unwrap_or_else(|e| panic!("服务器起不来：{e}"))
}

struct Client {
    inner: ClientConnection,
    /// 进了游戏时收到的注册表。
    joined: Option<Arc<RegistryAccess>>,
    reason: Option<Component>,
}

impl Client {
    fn connect(server: &DedicatedServer, registries: Arc<RegistryAccess>) -> Client {
        let addr = server.quic_addr().expect("没有听 QUIC");
        let address = Address { scheme: Scheme::Quic, host: addr.ip().to_string(), port: addr.port(), path: String::new() };
        let mut config = ClientConfig::new(HANDSHAKE_VERSION);
        config.quic_timeout = LONG;
        let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
        // 比客户端自己的时限多留一点，让它先报出原因
        let result = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果");
        let connection = result.unwrap_or_else(|e| panic!("连不上：{e}"));
        let mut options = ClientOptions::new("Alice");
        options.registries = registries;
        let protocols = Protocols::game(Arc::default()).expect("协议建得起来");
        Client { inner: ClientConnection::new(connection, protocols, options), joined: None, reason: None }
    }

    fn step(&mut self) {
        self.inner.tick(&mut ());
        let Client { inner, joined, reason } = self;
        inner.process(&mut (), |_, e| match e {
            ClientEvent::Joined { registries, .. } => *joined = Some(registries),
            ClientEvent::Disconnected { reason: r, .. } => *reason = Some(r),
            _ => {}
        });
    }
}

/// 轮流推进服务器和客户端，直到条件成立。
fn wait(server: &mut DedicatedServer, client: &mut Client, what: &str, done: impl Fn(&DedicatedServer, &Client) -> bool) {
    let end = Instant::now() + LONG;
    loop {
        server.tick();
        client.step();
        if done(server, client) {
            return;
        }
        assert!(Instant::now() < end, "等不到：{what}\n断开的原因：{:?}\n服务器日志：{:#?}", client.reason, server.log_lines());
        std::thread::sleep(Duration::from_millis(1));
    }
}

type Ids = Vec<(u32, Identifier)>;

/// 本机的方块和物品，改过以后做成一张表。
fn table(change: impl FnOnce(&mut Ids, &mut Ids)) -> RegistryAccess {
    let mut blocks: Ids = reg().blocks.iter().map(|b| (b.base, b.ident)).collect();
    let mut items: Ids = (0..).zip(&reg().items).map(|(i, item)| (i, item.ident)).collect();
    change(&mut blocks, &mut items);
    let key = |n| Identifier::of("minecraft", n).expect("合法的名字");
    let of = |ids| RegistrySnapshot { ids, aliases: vec![] };
    RegistryAccess::builder().built_in(key("block"), of(blocks)).built_in(key("item"), of(items)).build().expect("没有重复")
}

/// 有方块也有物品的一个模组。
const MOD: &str = "mekanism";

// net-id-tables / 进游戏前比对内容表 / 模组一样
#[test]
fn 模组一样() {
    let dir = TempDir::new();
    let mut server = dedicated(&dir);
    let mut client = Client::connect(&server, protocol::content::registries());
    wait(&mut server, &mut client, "进游戏", |s, c| {
        assert!(c.reason.is_none(), "断开了：{:?}", c.reason);
        c.joined.is_some() && s.online().len() == 1
    });
    let got = client.joined.expect("进了游戏");
    protocol::content::check(&got).unwrap_or_else(|why| panic!("应当一样：{why}"));
}

// net-id-tables / 进游戏前比对内容表 / 少一个模组
#[test]
fn 少一个模组() {
    assert!(reg().blocks.iter().any(|b| b.ident.namespace() == MOD), "前提：{MOD} 加了方块");
    let mine = table(|blocks, items| {
        blocks.retain(|b| b.1.namespace() != MOD);
        items.retain(|i| i.1.namespace() != MOD);
    });
    let dir = TempDir::new();
    let mut server = dedicated(&dir);
    let mut client = Client::connect(&server, Arc::new(mine));
    wait(&mut server, &mut client, "断开", |_, c| c.reason.is_some());
    let reason = client.reason.expect("断开了").to_string();
    assert!(reason.contains(MOD), "理由里要有 {MOD}：{reason}");
    assert!(client.joined.is_none(), "不该进游戏");
}

// net-id-tables / 进游戏前比对内容表 / 同名而编号不同
// 专用服务器和测试在同一个进程，表一定一样，所以这里手工造一张收到的表，直接比；`Connector` 照结果断开。
#[test]
fn 同名而编号不同() {
    let same = table(|_, _| {});
    assert_eq!(same, *protocol::content::registries(), "前提：不改的话和本机的一样");
    protocol::content::check(&same).unwrap_or_else(|why| panic!("前提：一样的不断开：{why}"));

    let swapped = table(|_, items| {
        let mut of_mod = (0..items.len()).filter(|&i| items[i].1.namespace() == MOD);
        let (a, b) = (of_mod.next().expect("前提：有物品"), of_mod.next().expect("前提：有两个物品"));
        (items[a].1, items[b].1) = (items[b].1, items[a].1);
    });
    let reason = protocol::content::check(&swapped).expect_err("对调了两个物品").to_string();
    assert!(reason.contains(MOD), "理由里要有 {MOD}：{reason}");
    assert!(!reason.contains("minecraft"), "别的命名空间没有变：{reason}");
}

// ---------------- 联机的包只用这一个编码 ----------------

/// 这一行是不是自己把物品的编号写进包，或者从包里读出来：拆开 `Stack`、写字段、读进字段。
fn by_hand(line: &str) -> bool {
    let code = line.split("//").next().unwrap_or_default();
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    let writes = ["write_", "put_int(", ".encode("].iter().any(|w| code.contains(w));
    let reads = ["read_", "n()?", ".decode("].iter().any(|r| code.contains(r));
    let field = ["tag", "title", "comps"].iter().any(|f| {
        code.match_indices(f).any(|(i, _)| {
            let (before, after) = (&code[..i], &code[i + f.len()..]);
            let whole = !before.ends_with(ident) && !after.starts_with(ident);
            whole && (writes && before.ends_with('.') || reads && after.starts_with(": "))
        })
    });
    field || code.contains("let Stack {")
}

// net-id-tables / 联机的包只用这一个编码 / 搜代码
#[test]
fn 物品的编号不自己写进包() {
    let bad = [
        "let Stack { id, count, damage, tag, title, comps } = *s;",
        "o.write_var_int(s.tag as i32);",
        "changed.push(put_int(TITLE, d.stack.title));",
        "VAR_U32.encode(o, &s.comps)?;",
        "Ok(Stack { id: n()?, count: n()? as u8, damage: n()? as u16, tag: n()?, title: n()?, comps: n()? })",
        "s.tag = 0; let s = Stack { tag: i.read_var_int()? as u32, ..s };",
    ];
    for l in bad {
        assert!(by_hand(l), "该认出来：{l}");
    }
    let good = [
        "put_stack(&mut o, &Stack { tag, ..rocket() });",
        "Show::Firework { pos, vel, tag: s.tag }",
        "o.write_var_int(n as i32);",
        "// 以前是 o.write_var_int(s.tag as i32);",
        "title => Component::literal(title),",
    ];
    for l in good {
        assert!(!by_hand(l), "不该算：{l}");
    }

    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("在 crates 下");
    // 客户端别的地方（存档、画法）也读这几个字段，联机的只有这两个目录
    let mut dirs: Vec<PathBuf> = ["server/src", "client/src/replica", "client/src/predict"].iter().map(|d| crates.join(d)).filter(|d| d.is_dir()).collect();
    let (mut files, mut found) = (Vec::new(), Vec::new());
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).expect("读得了目录") {
            let p = e.expect("读得了目录").path();
            if p.is_dir() {
                dirs.push(p);
                continue;
            }
            let name = p.strip_prefix(crates).expect("在 crates 下").to_string_lossy().replace('\\', "/");
            if !name.ends_with(".rs") || name == "server/src/stack.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&p).expect("读得了源码").replace("\r\n", "\n");
            // 文件末尾的单元测试不算
            let text = text.split("\n#[cfg(test)]\nmod tests").next().unwrap_or_default();
            found.extend(text.lines().enumerate().filter(|(_, l)| by_hand(l)).map(|(i, l)| format!("{name}:{}: {}", i + 1, l.trim())));
            files.push(name);
        }
    }
    for must in ["server/src/effects.rs", "server/src/sync/item.rs", "client/src/replica/entity.rs"] {
        assert!(files.iter().any(|f| f == must), "前提：扫到了 {must}");
    }
    assert!(found.is_empty(), "物品要用 server::stack 写和读，另一头的编号指的是别的东西：\n{}", found.join("\n"));
}
