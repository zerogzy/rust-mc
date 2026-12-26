//! 场景测试：物品堆写内容不写编号、进游戏前比对内容表（openspec 变更 net-id-tables，`specs/net-id-tables/spec.md`）。
//! 「两个进程的表不一样」把这个测试程序再起一次；连服务器的用真的专用服务器和 QUIC 客户端，只用回环地址，端口由系统分配。
//! 「潜影盒的提示框」是客户端的事，在 `crates/client/src/scenario_net_id_tables.rs`。

use game::guns::data::{data, named as gun_def};
use game::guns::stack as gun;
use net::{Address, Bytes, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{
    ByteReader, ClientConnection, ClientEvent, ClientOptions, CodecError, Component, FriendlyByteBuf, HANDSHAKE_VERSION, Protocols, RegistryAccess, RegistrySnapshot,
    StreamCodec,
};
use server::stack::{MAX_INSIDE, Read, read, write};
use server::{DedicatedServer, Tuning, WorldSetup};
use sim::item::{Burst, Firework, Slot, Stack, firework, firework_id, title_id, title_text};
use sim::level::Level;
use sim::tech::mek::{Mek, storage::Carried};
use sim::tech::{ItemData, data_tag, item_data};
use sim::{backpack, components, furniture};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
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

/// 装了套件、套件上装了瞄具、上了 17 发、起了名字的枪。
fn rifle() -> Stack {
    let mut s = named("m16a1");
    let part = |n: &str| (*gun::fresh(gun_def(n).unwrap_or_else(|| panic!("前提：应有配件 {n}")).id)).clone();
    gun::change(&mut s, |b| {
        let mut kit = part("m16a3kit");
        kit.parts.push(part("acog"));
        b.parts.push(kit);
        b.load(17);
    });
    Stack { title: title_id("老伙计"), ..s }
}

/// 是 [`rifle`] 那把，只看内容，不看编号。
fn check_rifle(s: &Stack) {
    assert_eq!((s.name(), s.count, title_text(s.title)), ("m16a1", 1, "老伙计"));
    let b = gun::build(s);
    let paths: Vec<String> = b.walk().into_iter().map(|(path, _)| path).collect();
    for want in ["//m16a3kit", "//m16a3kit/acog"] {
        assert!(paths.iter().any(|p| p == want), "没有配件 {want}：{paths:?}");
    }
    assert_eq!((b.loaded(), b.scope.as_str()), (17, "//m16a3kit/acog"));
}

fn mat_image() -> Vec<u8> {
    (0..furniture::MAT_W * furniture::MAT_H).map(|i| (i % furniture::MAT_COLORS.len()) as u8).collect()
}

/// 每一种附加内容各一件，和它写成的组件。
fn specials() -> Vec<(Stack, Vec<&'static str>)> {
    vec![
        (Stack { tag: firework_id(&rocket()), count: 5, ..named("firework_rocket") }, vec!["firework"]),
        (Stack { tag: firework_id(&star()), ..named("firework_star") }, vec!["firework"]),
        (rifle(), vec!["title", "gun"]),
        (Stack { tag: furniture::mat_id(&mat_image()), ..named("door_mat") }, vec!["door_mat"]),
        (Stack { tag: backpack::with_colors(500, [0x123456, 0x654321]), ..named("backpack") }, vec!["pack_colors", "tag"]),
        (Stack { tag: data_tag(&ItemData::Joules(1234)), ..named("energy_tablet") }, vec!["tech"]),
        (Stack { comps: components::load(r#"{"minecraft:max_stack_size":7,"!minecraft:rarity":{}}"#), ..named("stick") }, vec!["patch"]),
        (Stack { damage: 300, title: title_id("旧镐"), ..named("diamond_pickaxe") }, vec!["damage", "title"]),
        (Stack { tag: 41, ..named("filled_map") }, vec!["tag"]),
    ]
}

/// 一个装着储罐的背包，返回 (背包, 第几个背包, 第几张升级卡)。外观的表是整个进程共用的，所以每次用不同的编号。
fn tank_backpack(lv: &mut Level) -> (Stack, usize, usize) {
    static NEXT: AtomicUsize = AtomicUsize::new(100);
    let at = NEXT.fetch_add(1, Ordering::Relaxed);
    lv.backpacks.resize_with(at, Default::default);
    let mut s = named("backpack");
    assert_eq!(lv.pack_of(&mut s), Some(at));
    let mut card = named("tank_upgrade");
    let u = lv.upgrade_of(&mut card).expect("前提：储罐是升级卡");
    lv.backpacks[at].upgrades[0] = Some(card);
    lv.upgrades[u].text = "water".into();
    (s, at, u)
}

/// 储罐里装上几成水。
fn fill(lv: &mut Level, pack: usize, upgrade: usize, tenths: i64) {
    let amount = lv.tank_capacity(pack) / 10 * tenths;
    lv.upgrades[upgrade].set_num(backpack::num::TANK, amount);
    lv.refresh_look(pack);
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

/// 写成字节再读回来。
fn sent(s: &Stack, lv: &Level) -> Read {
    let data = bytes(&write(s, lv));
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
fn read_with(item: &str, component: &str, data: Bytes) -> Result<Read, CodecError> {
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
/// 父进程里枪、名字、烟花的编号。
const CHILD_IDS: &str = "RMC_TEST_NET_ID_TABLES_IDS";
/// 子进程全部查完以后印出来，后面是三个编号。
const DONE: &str = "RMC-CHILD-DONE:";

// net-id-tables / 物品堆写内容不写编号 / 两个进程的表不一样
#[test]
fn 两个进程的表不一样() {
    if let Ok(hex) = std::env::var(CHILD) {
        let data: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("十六进制")).collect();
        let r = &mut ByteReader::new(&data);
        // 先登记别的，直到编号都超过父进程的那三个。只在父进程里错开不够：别的测试可能已经先登记了那把枪
        let theirs: Vec<u32> = std::env::var(CHILD_IDS).expect("父进程的编号").split_whitespace().map(|n| n.parse().expect("编号")).collect();
        let past = |want: u32, make: &dyn Fn(u32) -> u32| assert!((1..=want + 1).any(|n| make(n) > want), "编号错不开");
        past(theirs[0], &|n| {
            let mut s = named("ak47");
            gun::change(&mut s, |b| b.load(n));
            s.tag
        });
        past(theirs[1], &|n| title_id(&format!("别的名字 {n}")));
        past(theirs[2], &|n| firework_id(&Firework { flight: 3, bursts: vec![Burst { shape: 0, colors: vec![n], fade: vec![], trail: false, twinkle: false }] }));
        let mut next = || read(&decode(r)).expect("子进程应读得出来").stack.expect("不是空的");
        let (gun, fire) = (next(), next());
        check_rifle(&gun);
        assert_eq!((fire.name(), fire.count, firework(fire.tag)), ("firework_rocket", 5, &rocket()));
        println!("{DONE} {} {} {}", gun.tag, gun.title, fire.tag);
        return;
    }

    let gun = rifle();
    check_rifle(&gun);
    let fire = Stack { tag: firework_id(&rocket()), count: 5, ..named("firework_rocket") };
    let lv = Level::new(1);
    let data = [bytes(&write(&gun, &lv)), bytes(&write(&fire, &lv))].concat();
    let hex: String = data.iter().map(|b| format!("{b:02x}")).collect();

    let module = module_path!().split_once("::").expect("在模块里").1;
    let out = Command::new(std::env::current_exe().expect("找不到测试程序"))
        .args([format!("{module}::两个进程的表不一样").as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, hex)
        .env(CHILD_IDS, format!("{} {} {}", gun.tag, gun.title, fire.tag))
        .output()
        .expect("起不了子进程");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "子进程失败了：\n{stdout}\n{stderr}");
    let (_, rest) = stdout.split_once(DONE).unwrap_or_else(|| panic!("子进程没有真的跑：\n{stdout}\n{stderr}"));
    let theirs: Vec<u32> = rest.lines().next().unwrap_or_default().split_whitespace().map(|n| n.parse().expect("编号")).collect();
    let ours = [gun.tag, gun.title, fire.tag];
    assert_eq!(theirs.len(), 3, "{rest}");
    for (what, (a, b)) in ["枪", "名字", "烟花"].iter().zip(ours.iter().zip(&theirs)) {
        assert_ne!(a, b, "前提：{what} 在两个进程里的编号不一样，否则这个测试什么也没测到");
    }
}

// net-id-tables / 物品堆写内容不写编号 / 每一种内容都到
#[test]
fn 每一种内容都到() {
    let lv = Level::new(1);
    let mut got = Vec::new();
    for (s, want) in specials() {
        assert_eq!(component_names(&write(&s, &lv)), want, "{} 的组件（design.md D1）", s.name());
        let r = sent(&s, &lv);
        assert!(r.inside.is_empty() && r.look.is_none(), "{} 没有别的内容：{r:?}", s.name());
        got.push(r.stack.expect("不是空的"));
    }
    let [fire, burst, gun, mat, pack, tablet, stick, pickaxe, map]: [Stack; 9] = got.try_into().expect("九件");
    assert_eq!((fire.name(), fire.count, firework(fire.tag)), ("firework_rocket", 5, &rocket()));
    assert_eq!((burst.name(), firework(burst.tag)), ("firework_star", &star()));
    check_rifle(&gun);
    assert_eq!((mat.name(), furniture::mat_image(mat.tag)), ("door_mat", mat_image()));
    assert_eq!((pack.name(), backpack::colors(pack.tag), backpack::pack_index(pack.tag)), ("backpack", [0x123456, 0x654321], Some(499)));
    assert_eq!((tablet.name(), item_data(tablet.tag)), ("energy_tablet", Some(&ItemData::Joules(1234))));
    assert_eq!((stick.name(), stick.max()), ("stick", 7));
    assert!(matches!(components::patch(stick.comps).get("minecraft:rarity"), Some(None)), "去掉的组件也要到：{}", components::save(stick.comps));
    assert_eq!((pickaxe.name(), pickaxe.damage, title_text(pickaxe.title)), ("diamond_pickaxe", 300, "旧镐"));
    assert_eq!((map.name(), map.tag), ("filled_map", 41));
}

// net-id-tables / 物品堆写内容不写编号 / 普通物品
#[test]
fn 普通物品() {
    let lv = Level::new(1);
    let s = Stack { count: 64, ..named("stone") };
    let i = write(&s, &lv);
    assert_eq!(i, ItemStack::new(s.id, 64));
    let want = raw(|o| [64, s.id as i32, 0].iter().for_each(|n| o.write_var_int(*n)));
    assert_eq!(bytes(&i), want.to_vec(), "只有数量、物品编号和 0 个组件");
    assert_eq!(sent(&s, &lv).stack, Some(s));
}

// net-id-tables / 物品堆写内容不写编号 / 同一个进程
#[test]
fn 同一个进程() {
    let mut lv = Level::new(1);
    assert!(reg().items.len() > 1000, "前提：物品表是满的");
    for it in &reg().items {
        let s = Stack::new(it.id, it.max_stack.max(1));
        assert_eq!(sent(&s, &lv).stack, Some(s), "{}", it.name);
        // 每一种物品都可能磨损、起名字、带补丁
        let s = Stack { damage: 3, title: title_id("甲"), comps: components::load(r#"{"minecraft:max_stack_size":7}"#), ..s };
        assert_eq!(sent(&s, &lv).stack, Some(s), "{}", it.name);
    }
    let mut guns = 0;
    for d in data().defs.iter().filter(|d| d.gun.is_some()) {
        let mut s = Stack::new(d.id, 1);
        gun::change(&mut s, |b| b.load(1));
        guns += (s.tag != 0) as u32;
        assert_eq!(sent(&s, &lv).stack, Some(s), "{}", d.name);
    }
    assert!(guns > 10, "前提：有枪装上了子弹");
    for (s, _) in specials() {
        assert_eq!(sent(&s, &lv).stack, Some(s), "{}", s.name());
    }
    let tag = lv.pack(vec![Some(named("diamond"))]);
    let s = Stack { tag, ..named("shulker_box") };
    assert_eq!(sent(&s, &lv).stack, Some(s));
}

// net-id-tables / 物品堆写内容不写编号 / 同一个进程：刚收过电就拆下来的机器，`received` 不是 0（`mek/storage.rs` 拆的时候没有清）
#[test]
fn 同一个进程_刚收过电的能量立方() {
    let lv = Level::new(1);
    let carried = |received| Carried { mek: Mek { energy: 5000, received, ..Mek::default() }, tanks: vec![], pack: 0 };
    for received in [0, 40] {
        let s = Stack { tag: data_tag(&ItemData::Mek(Box::new(carried(received)))), ..named("ultimate_energy_cube") };
        assert_eq!(sent(&s, &lv).stack, Some(s), "received = {received}");
    }
}

// ---------------- 装着东西的物品带着内容 ----------------

// net-id-tables / 装着东西的物品带着内容（潜影盒里的 3 种东西跟着物品发）
#[test]
fn 潜影盒带着里面的东西() {
    let mut lv = Level::new(1);
    lv.pack(vec![Some(named("dirt"))]);
    let mut slots: Vec<Slot> = vec![None; 27];
    slots[0] = Some(Stack { count: 64, ..named("stone") });
    slots[13] = Some(Stack { count: 3, ..named("diamond") });
    slots[26] = Some(rifle());
    let tag = lv.pack(slots.clone());
    assert_eq!(tag, 2, "前提：前面还有一份别的");
    let r = sent(&Stack { tag, ..named("shulker_box") }, &lv);
    let [(n, items)] = r.inside.as_slice() else { panic!("要正好一份：{:?}", r.inside) };
    assert_eq!((*n, items), (tag, &slots));
    let list: Vec<_> = items.iter().flatten().map(|s| (s.name(), s.count)).collect();
    assert_eq!(list, [("stone", 64), ("diamond", 3), ("m16a1", 1)]);
    check_rifle(&items[26].expect("枪"));
}

// net-id-tables / 装着东西的物品带着内容：通用机械的方块物品，包号在科技数据里（design.md D2）
#[test]
fn 机器带着里面的东西() {
    let mut lv = Level::new(1);
    let slots = vec![Some(Stack { count: 9, ..named("redstone") })];
    let pack = lv.pack(slots.clone());
    let data = ItemData::Mek(Box::new(Carried { mek: Mek { energy: 7, ..Mek::default() }, tanks: vec![], pack }));
    let r = sent(&Stack { tag: data_tag(&data), ..named("ultimate_energy_cube") }, &lv);
    assert_eq!(r.inside, [(pack, slots)]);
}

// net-id-tables / 装着东西的物品带着内容 / 盒子里的盒子
#[test]
fn 盒子里的盒子() {
    let mut lv = Level::new(1);
    let tools = vec![Some(Stack { count: 5, ..named("torch") }), None];
    let small = lv.pack(tools.clone());
    let toolbox = Stack { tag: small, ..named("toolbox") };
    // 放两个一样的工具箱，里面的那份也只该写一次
    let boxes = vec![Some(toolbox), None, Some(toolbox)];
    let big = lv.pack(boxes.clone());
    let s = Stack { tag: big, ..named("crate") };
    let r = sent(&s, &lv);
    assert_eq!(r.stack, Some(s));
    let mut inside = r.inside;
    inside.sort_by_key(|i| i.0);
    assert_eq!(inside, [(small, tools), (big, boxes)]);
}

// net-id-tables / 装着东西的物品带着内容 / 背包外观变了
#[test]
fn 背包外观变了() {
    let mut lv = Level::new(1);
    let (s, pack, upgrade) = tank_backpack(&mut lv);
    fill(&mut lv, pack, upgrade, 3);
    let before = write(&s, &lv);
    assert_eq!(write(&s, &lv), before, "前提：没变时写出来的一样");
    assert_eq!(sent(&s, &lv).look.expect("带着外观").tanks, [Some((1, 0.3)), None]);

    fill(&mut lv, pack, upgrade, 4);
    assert_ne!(write(&s, &lv), before, "同一个物品堆，水多了一成");
    let r = sent(&s, &lv);
    assert_eq!(r.stack, Some(s));
    assert_eq!(r.look.expect("带着外观").tanks, [Some((1, 0.4)), None]);
}

/// 带着 `n` 份内容的潜影盒，每份一个空格子。
fn with_inside(n: usize) -> Result<Read, CodecError> {
    let data = raw(|o| {
        o.write_var_int(n as i32);
        for i in 1..=n {
            // 编号、1 格、空的
            [i as i32, 1, 0].iter().for_each(|v| o.write_var_int(*v));
        }
    });
    read_with("shulker_box", "inside", data)
}

// net-id-tables / 装着东西的物品带着内容 / 内容太多
#[test]
fn 内容太多() {
    assert_eq!(MAX_INSIDE, 64);
    assert_eq!(with_inside(64).expect("前提：64 份收得下").inside.len(), 64);
    assert!(with_inside(65).is_err(), "65 份要当坏包");
}

// net-id-tables / 装着东西的物品带着内容：自己写的不超过 64 份，对方不会当坏包
#[test]
fn 写的时候最多_64_份() {
    let mut lv = Level::new(1);
    let boxes: Vec<Slot> = (1..=70).map(|count| Some(Stack { tag: lv.pack(vec![Some(Stack { count, ..named("dirt") })]), ..named("toolbox") })).collect();
    let tag = lv.pack(boxes);
    assert_eq!(lv.packs.len(), 71, "前提：70 份各不相同");
    assert_eq!(sent(&Stack { tag, ..named("crate") }, &lv).inside.len(), 64);
}

// ---------------- 坏的物品堆不收 ----------------

/// 每一种组件都有的一批物品。
fn every_component() -> Vec<ItemStack> {
    let mut lv = Level::new(1);
    let (pack, i, u) = tank_backpack(&mut lv);
    fill(&mut lv, i, u, 3);
    let tag = lv.pack(vec![Some(named("diamond"))]);
    let mut all: Vec<ItemStack> = specials().iter().map(|(s, _)| write(s, &lv)).collect();
    all.extend([write(&pack, &lv), write(&Stack { tag, ..named("shulker_box") }, &lv)]);
    let have: BTreeSet<&str> = all.iter().flat_map(component_names).collect();
    let want = ["damage", "title", "patch", "firework", "gun", "door_mat", "tech", "pack_colors", "pack_look", "tag", "inside"];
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
            [1, 1, 1].iter().for_each(|v| o.write_var_int(*v));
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
            if ["firework", "gun", "door_mat", "tech", "pack_colors", "pack_look"].contains(&name.path()) {
                tried.insert(name.path());
                assert!(read_with("stone", name.path(), data.clone()).is_err(), "石头带着 {name}");
            }
        }
    }
    assert_eq!(tried.len(), 6, "前提：六种都试了");
    // 这几种的 `tag` 是进程内的编号，不许直接写数字
    for item in ["firework_rocket", "m16a1", "door_mat", "energy_tablet"] {
        assert!(read_with(item, "tag", raw(|o| o.write_var_int(1))).is_err(), "{item} 带着编号");
    }
}

// net-id-tables / 坏的物品堆不收（数量超过 255）
#[test]
fn 数量超过_255() {
    let id = named("stone").id;
    assert_eq!(read(&ItemStack::new(id, 255)).expect("前提：255 个收得下").stack, Some(Stack::new(id, 255)));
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

    let mat = |image: Vec<u8>| read_with("door_mat", "door_mat", raw(|o| o.write_byte_array(&image).expect("写得下")));
    let size = furniture::MAT_W * furniture::MAT_H;
    assert!(mat(vec![15; size]).is_ok(), "前提：第 15 种颜色有");
    assert!(mat(vec![16; size]).is_err(), "没有第 16 种颜色");
    assert!(mat(vec![1; size - 1]).is_err(), "画小了");

    let gun = |t: &str| read_with("m16a1", "gun", text(t));
    assert!(gun("m16a1{m16a3kit{|||}|||}").is_ok(), "前提：写对的读得出来");
    // 最后一个套得很深：不能把栈用完
    for t in ["", "m16a1", "m16a1{", "m16a1{|:x||}", "no_such_gun{|||}", "ak47{|||}", "m16a1{".repeat(20_000).as_str()] {
        assert!(gun(t).is_err(), "{:.30}", t);
    }

    for t in ["", "{", r#"{"NoSuchData":1}"#, r#"{"Joules":"x"}"#] {
        assert!(read_with("energy_tablet", "tech", text(t)).is_err(), "{t}");
    }
    for t in ["", "{", "7", "[".repeat(20_000).as_str()] {
        assert!(read_with("stick", "patch", text(t)).is_err(), "{:.30}", t);
    }

    let number = |n: i32| raw(|o| o.write_var_int(n));
    assert!(read_with("backpack", "tag", number(1 << 20)).is_err(), "占了颜色的那几位");
    assert!(read_with("stone", "damage", number(65536)).is_err());
    assert!(read_with("stone", "title", vec![2, 0xFF, 0xFF].into()).is_err(), "不是 UTF-8");
}

// net-id-tables / 坏的物品堆不收（读不懂的内容）：两边的模组一样，不该有不认识的配件，收了就悄悄少一个
#[test]
fn 不认识的配件() {
    assert!(gun_def("no_such_part").is_none());
    assert!(read_with("m16a1", "gun", text("m16a1{no_such_part{|||}|||}")).is_err());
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
        "backpack::show_look(s.tag, r.look.unwrap_or_default());",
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
