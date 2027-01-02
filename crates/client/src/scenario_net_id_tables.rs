//! 场景测试：客户端收到物品堆以后（`openspec/specs/net-id-tables`、openspec 变更 item-data-ownership 的 `specs/item-data/spec.md`）。
//! 编码自己的和连服务器的在 `crates/server/tests/scenario/net_id_tables.rs`。

use crate::gui::{Gui, screen::stack_lines};
use crate::scenario_remote_world::{Remote, TempDir, person};
use crate::testkit::in_child;
use net::Scheme;
use protocol::game::types::ITEM_STACK;
use protocol::{ByteReader, FriendlyByteBuf, StreamCodec};
use server::DedicatedServer;
use sim::item::{Burst, Firework, Name, Slot, Stack, live_data};

fn named(name: &str) -> Stack {
    Stack::named(name, 1).unwrap_or_else(|| panic!("前提：应有物品 {name}"))
}

// net-id-tables / 装着的东西的上限照原版 / 消息太大（客户端不应用伪装成物品的年龄）
#[test]
fn 伪装成大物品的年龄不更新掉落物() {
    use crate::replica::entity::Entities;
    use net::Bytes;
    use protocol::game::entity::{ClientboundAddEntity, ClientboundSetEntityData, DataValue};
    use protocol::{ConnectionProtocol, PacketFlow, Protocols, Uuid};
    use server::sync::entity::{Class, wire};
    use server::sync::item;

    let protocols = Protocols::game(Default::default()).expect("包表建得起来");
    let play = protocols.get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None);
    let id = wire(Class::Drop, 1);
    let mut entities = Entities::default();
    let add = ClientboundAddEntity { id, uuid: Uuid(1), ty: 0, pos: [0.5, 64.0, 0.5], movement: [0.0; 3], x_rot: 0.0, y_rot: 0.0, y_head_rot: 0.0, data: 0 };
    let encoded = play.encode(&add).expect("生成包能编码");
    assert!(entities.packet(&play.decode(&encoded).expect("生成包能解码")));
    assert_eq!(entities.drops().len(), 1, "前提：客户端有这件掉落物");

    for (serializer, value, age) in [
        (1, Bytes::from_static(&[37]), 37),
        (DataValue::LARGE_ITEM, Bytes::from_static(&[99]), 37),
        (1, Bytes::from_static(&[99, 0]), 37),
        (1, Bytes::from_static(&[38]), 38),
    ] {
        let data = ClientboundSetEntityData { id, packed_items: vec![DataValue { id: item::AGE, serializer, value }] };
        let encoded = play.encode(&data).expect("元数据包能编码");
        assert!(entities.packet(&play.decode(&encoded).expect("元数据能解码到实体入口")));
        assert_eq!(entities.drops()[0].age, age, "年龄应只随合法的标量更新，序列化编号 {serializer}");
    }
}

// net-id-tables / 装着的东西的上限照原版 / 消息太大（展示实体只接受编号为零的普通元数据）
#[test]
fn 展示实体只接受零号字段和零号序列化() {
    use crate::replica::display::Display;
    use protocol::game::entity::{ClientboundAddEntity, ClientboundSetEntityData, DataValue};
    use protocol::game::types::MAX_DATA;
    use protocol::{ConnectionProtocol, PacketFlow, Protocols, Uuid};
    use server::sync::entity::{Class, wire};
    use sim::commands::entities::ThingKind;
    use sim::commands::nbt::{Compound, Tag};

    let protocols = Protocols::game(Default::default()).expect("包表建得起来");
    let play = protocols.get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None);
    let id = wire(Class::Display, 1);
    let ty = ThingKind::ALL.iter().position(|&kind| kind == ThingKind::TextDisplay).expect("应有文字展示实体") as u32;
    let mut display = Display::default();
    let add = ClientboundAddEntity { id, uuid: Uuid(1), ty, pos: [0.5, 64.0, 0.5], movement: [0.0; 3], x_rot: 0.0, y_rot: 0.0, y_head_rot: 0.0, data: 0 };
    let encoded = play.encode(&add).expect("生成包能编码");
    assert!(display.packet(&play.decode(&encoded).expect("生成包能解码")));

    for (field, serializer, yaw, padding, expected_yaw) in [
        (0, 0, 10.0, 0, 10.0),
        (0, DataValue::LARGE_ITEM, 40.0, 3 << 20, 10.0),
        (1, 0, 20.0, 0, 10.0),
        (0, 1, 30.0, 0, 10.0),
        (0, 0, 50.0, 0, 50.0),
    ] {
        let mut nbt = Compound::new();
        if padding != 0 {
            nbt.insert("padding".to_owned(), Tag::ByteArray(vec![42; padding]));
        }
        let mut out = FriendlyByteBuf::new();
        out.write_float(yaw);
        out.write_float(0.0);
        out.write_bool(false);
        out.write_bytes(&Tag::Compound(nbt).to_bytes());
        assert_eq!(out.len() > MAX_DATA, padding != 0, "前提：只有带字节数组的元数据超过 2 MiB");
        let data = ClientboundSetEntityData { id, packed_items: vec![DataValue { id: field, serializer, value: out.into_vec().into() }] };
        let encoded = play.encode(&data).expect("元数据包能编码");
        assert!(display.packet(&play.decode(&encoded).expect("元数据能解码到展示实体入口")));
        let thing = display.things().next().expect("合法元数据应建立展示实体副本");
        assert_eq!(thing.yaw, expected_yaw, "字段编号 {field}、序列化编号 {serializer} 的更新结果不对");
    }
}

// net-id-tables / 装着东西的物品把里面的写在自己身上 / 潜影盒的提示框
#[test]
fn 潜影盒的提示框() {
    let data = {
        let mut slots: Vec<Slot> = vec![None; 27];
        slots[0] = Some(Stack { count: 64, ..named("stone") });
        slots[13] = Some(Stack { count: 3, ..named("diamond") });
        slots[26] = Some(Stack { count: 16, ..named("egg") });
        let mut o = FriendlyByteBuf::new();
        ITEM_STACK.encode(&mut o, &server::stack::write(&named("shulker_box").with_contents(slots))).unwrap_or_else(|e| panic!("写不成包：{e:?}"));
        o.into_vec()
        // 服务端的那一件到这里就丢了
    };
    let packet = ITEM_STACK.decode(&mut ByteReader::new(&data)).unwrap_or_else(|e| panic!("读不出来：{e:?}"));
    let s = server::stack::read(&packet).expect("读得出来").expect("不是空的");
    assert_eq!(s.name(), "shulker_box");
    let list: Vec<_> = s.contents().iter().flatten().map(|s| (s.name(), s.count)).collect();
    assert_eq!(list, [("stone", 64), ("diamond", 3), ("egg", 16)]);
}

/// 森罗厨房 / 方块实体同步 / 远端客户端画出墙上新写菜谱里的那道菜。
#[test]
fn 墙上的菜谱在远端画出成品() {
    use glam::{IVec3, Mat4};
    use kaleidoscope_cookery::recipe_item::{record, written};
    use modapi::client::block_entity::{BlockEntityRenderCtx, BlockEntityRenderers};
    use modtest::client::{RecordedWorld, WorldDrawKind};

    crate::testkit::with_mods(concat!(module_path!(), "::墙上的菜谱在远端画出成品"), &[&kaleidoscope_cookery::MOD], || {
        let mut 资源 = modjar::Jars::empty();
        资源.add_bundled("kaleidoscope_cookery", kaleidoscope_cookery::RESOURCES);
        modjar::install(资源).expect("应装得上自带的资源");
        let 钩子 = crate::hooks::shared();
        let (目录, 客户端目录) = (TempDir::server(""), TempDir::new());
        let mut 服务端 = 目录.start_with(钩子.clone());
        let mut 客户端 = Remote::enter_with(&mut 服务端, &客户端目录, Scheme::Quic, 钩子.clone());
        let 成品 = named("kaleidoscope_cookery:cooked_rice");
        let 菜谱 = written(named("kaleidoscope_cookery:recipe_item"), true, 成品.clone(), vec![named("kaleidoscope_cookery:rice")]);
        assert_eq!(record(&菜谱).expect("前提：刚写好的菜谱可读").output.0, [成品.clone()]);

        let 位置 = 客户端.settle(&mut 服务端).floor().as_ivec3() + IVec3::new(0, 1, 2);
        let [横, 高, 纵] = 位置.to_array();
        let 墙 = 纵 + 1;
        服务端.execute_console(&format!("setblock {横} {高} {墙} minecraft:stone"));
        let 回执 = 服务端.execute_console(&format!("setblock {横} {高} {纵} kaleidoscope_cookery:recipe_block[face=wall,facing=north]"));
        let 状态 = 服务端.block(横, 高, 纵).expect("服务器上应有这一列");
        assert_eq!(world::reg().block(状态).name, "kaleidoscope_cookery:recipe_block", "前提：菜谱已贴上墙：{回执:?}");
        assert_eq!(world::reg().get(状态, "face"), Some("wall"));
        // 在服务器上放进刚写好的菜谱，让客户端只从网络包取得它。
        服务端.game_mut().lv.entities.get_mut(&位置).expect("墙上的菜谱应有方块实体").items[0] = Some(菜谱);
        客户端.wait(&mut 服务端, "收到墙上菜谱的方块实体", |_, 客户端| 客户端.c.replica.block_entities.get(位置).is_some());

        let 实体 = 客户端.c.replica.block_entities.get(位置).unwrap();
        let 状态 = 客户端.block(位置.to_array()).expect("客户端应收到墙上的方块");
        let 绘制 = BlockEntityRenderers::of(&钩子).and_then(|表| 表.get("kaleidoscope_cookery:recipe_block")).expect("应注册菜谱的渲染器");
        let mut 画面 = RecordedWorld::default();
        绘制(
            &mut 画面,
            &BlockEntityRenderCtx {
                pos: 位置,
                state: 状态,
                items: &实体.items,
                numbers: &实体.data,
                game_time: 客户端.c.game.lv.time,
                partial_tick: 0.0,
                light: [1.0, 0.0],
                pose: Mat4::IDENTITY,
                extra: &实体.extra,
            },
        );
        let 画出的菜: Vec<_> = 画面.of(WorldDrawKind::Item).into_iter().map(|图| 图.item.as_ref().unwrap()).collect();
        assert_eq!(画出的菜, [&成品], "远端应画出菜谱上记的那道菜");
    });
}

// net-id-tables / 装着东西的物品把里面的写在自己身上 / 潜影盒的提示框
#[test]
fn 潜影盒提示框跳过空格且只列前五叠() {
    let path = assets::find_jar(None).expect("要本机的官方 26.3 jar");
    let gui = Gui::new(Some(assets::Jar::open(&path).expect("打不开官方 jar")), None, "en_us");
    // 原版 26.3 ItemContainerContents.addToTooltip 使用这两个键，数量在名字前面。
    let item_count = "item.container.item_count";
    let more_items = "item.container.more_items";
    assert!(gui.words().contains_key(item_count) && gui.words().contains_key(more_items), "前提：载入了原版提示框翻译");

    let entries = [(2, "丙", 7), (4, "甲", 1), (7, "乙", 12), (9, "戊", 4), (14, "丁", 19), (19, "己", 48), (26, "庚", 64)];
    let shulker = named("shulker_box");
    let empty = stack_lines(&gui, &shulker);
    assert_eq!(empty.len(), 1, "前提：空潜影盒只有名字一行");
    for (filled, shown, remaining) in [(3, 3, None), (5, 5, None), (7, 5, Some("2"))] {
        let mut slots = vec![None; 27];
        for &(slot, title, count) in &entries[..filled] {
            slots[slot] = Some(Stack { count, ..named("stick").with_title(Name::new(title)) });
        }
        let lines = stack_lines(&gui, &shulker.clone().with_contents(slots));
        assert_eq!(lines.first(), empty.first(), "第一行仍是潜影盒的名字");
        let mut expected: Vec<_> = entries[..shown].iter().map(|&(_, title, count)| gui.fill(item_count, &[&count.to_string(), title])).collect();
        if let Some(remaining) = remaining {
            expected.push(gui.fill(more_items, &[remaining]));
        }
        let actual: Vec<_> = lines[1..].iter().map(|(text, _)| text.replace("§o", "").replace("§r", "")).collect();
        assert_eq!(actual, expected, "装了 {filled} 叠：按槽位列出名字和数量，超过五叠时另列剩余叠数");
    }
}

fn 背包视图(shulker: Stack) -> sophisticatedbackpacks::net::Tell {
    use modapi::NetworkStack;
    use sophisticatedbackpacks::net::{Tell, View};
    use sophisticatedbackpacks::{packs::Pack, work::Where};

    Tell::View {
        seq: 17,
        view: Box::new(View {
            at: Where::Main(0),
            pack: 1,
            item: NetworkStack(named("stick")),
            body: Pack { items: vec![Some((NetworkStack(shulker), 1))], ..Pack::default() },
            ups: vec![],
            slots: vec![],
            carried: None,
            creative: false,
        }),
    }
}

// net-id-tables / 装着东西的物品把里面的写在自己身上 / 背包视图里的嵌套潜影盒
#[test]
fn 背包视图按物品包编码并拒绝损坏的内层内容() {
    use server::stack;
    use sophisticatedbackpacks::net::{Tell, read, write};

    stack::init();
    let inner = named("shulker_box").with_contents(vec![Some(named("diamond").with_title(Name::new("盒中物品")))]);
    let outer = named("shulker_box").with_contents(vec![None, Some(inner.clone())]);
    let view = 背包视图(outer.clone());
    let mut out = FriendlyByteBuf::new();
    write(&mut out, &view).expect("背包视图应能编码");
    let bytes = out.into_vec();
    let mut input = ByteReader::new(&bytes);
    assert_eq!(read::<Tell>(&mut input).expect("背包视图应能解码"), view);
    assert_eq!(input.remaining(), 0);

    let mut input = ByteReader::new(&bytes);
    let mut json: serde_json::Value = serde_json::from_slice(input.read_byte_array().unwrap()).unwrap();
    let slot = &mut json["View"]["view"]["body"]["items"][0][0];
    let mut item = stack::write(&outer);
    assert_eq!(*slot, serde_json::json!(stack::encode(&item)), "视图里的物品字节应和物品包完全一致");

    // 只增加内盒的格数，保留内外两层组件长度，让解码在读取内盒第二格时失败。
    let inner_item = stack::write(&inner);
    let inner_contents = &inner_item.components[0].1;
    let contents = &mut item.components[0].1;
    assert!(contents.ends_with(inner_contents));
    let first = contents.len() - inner_contents.len();
    let mut broken = contents.to_vec();
    assert_eq!(broken[first], 1, "前提：内盒只写了一格");
    broken[first] = 2;
    *contents = broken.into();
    *slot = serde_json::json!(stack::encode(&item));
    let mut out = FriendlyByteBuf::new();
    out.write_byte_array(&serde_json::to_vec(&json).unwrap()).unwrap();
    let error = read::<Tell>(&mut ByteReader::new(&out.into_vec())).expect_err("内盒缺少一格，整个视图应拒收");
    assert!(error.0.contains("模组消息里的物品不对"), "应在读取物品时失败：{error:?}");
}

// mod-payloads / 大物品界面的发送 / 整包在接收端停读时计入排队字节
#[test]
fn 大背包视图整包计入排队字节() {
    use std::sync::Arc;

    use modapi::payload::{RegisterPayloads, of};
    use protocol::{AnyPayload, GameProfile};
    use sim::hooks::{Env, ModDef, build};
    use sophisticatedbackpacks::net::{Tell, read, write};

    const VIEW: ModDef = ModDef {
        id: "rmc_test_pack_queue",
        deps: &[],
        init: |r| {
            r.payloads("1").split().play_to_client("tell", of(write::<Tell>, read::<Tell>), |_| {});
        },
    };
    const CHANNEL: &str = "rmc_test_pack_queue:tell";
    const MIB: usize = 1 << 20;
    let hooks = Arc::new(build(&[&VIEW], &Env::default()).expect("应能登记视图通道"));
    let registry = server::payloads::client_registry(&hooks, |_, _| {}).expect("客户端应能登记视图通道");
    let (server, _peer) = server::Server::embedded_apart(GameProfile::offline("Alice"), &hooks, registry).expect("内存对端应能进入游戏");
    let to = &server.players[0].connection;
    assert!(to.has_channel_named(CHANNEL));

    let leaf = named("stick").with_title(Name::new(&"名".repeat(16 << 10)));
    let view = 背包视图(named("shulker_box").with_contents(vec![Some(leaf); 27]));
    let mut packet = AnyPayload::raw(CHANNEL, Arc::new(view));
    let size = to.encode_payload(&mut packet).expect("视图应能编码").len();
    assert!((4 * MIB..=7 * MIB).contains(&size), "前提：整包有 {size} 字节");

    // 直接走远端整包使用的发送入口；内存对端停读，第一条占满传输队列。
    let before = to.transport().stats().queued_bytes;
    to.send_payloads_filtered(vec![packet.clone()]).expect("第一条视图应能发送");
    let transport = to.transport().stats().queued_bytes;
    assert!(transport >= before + size, "第一条视图应占住传输队列");
    let queued = to.queued_bytes();
    to.send_payloads_filtered(vec![packet]).expect("第二条视图应能排队");
    assert_eq!(to.transport().stats().queued_bytes, transport, "第二条视图应留在连接发送队列");
    assert!(to.queued_bytes() >= queued + size, "连接发送队列应计入第二条视图的字节");
}

fn 检查创造上传排队字节(发送: impl Fn(&protocol::ClientConnection, Stack)) {
    use std::sync::Arc;

    let hooks = Arc::new(sim::hooks::Hooks::default());
    let registry = server::payloads::client_registry(&hooks, |_, _| {}).expect("应能登记鼠标物品通道");
    let (_server, client) = server::Server::embedded_apart(protocol::GameProfile::offline("Alice"), &hooks, registry).expect("内存对端应能进入游戏");
    let to = client.handle();
    assert!(to.has_channel_named("rmc:creative_carried"));

    let leaf = named("stick").with_title(Name::new(&"名".repeat(80 << 10)));
    let container = named("shulker_box").with_contents(vec![Some(leaf); 27]);
    let item = server::stack::write(&container);
    let size = server::stack::encode(&item).len();
    assert!(((6 << 20)..(7 << 20)).contains(&size), "前提：容器在物品包中有 {size} 字节");
    server::stack::check(&item).expect("前提：服务端应能读这个容器");

    // 服务端停读，第一条占住传输队列，同一通道上的第二条留在连接队列。
    let before = to.transport().stats().queued_bytes;
    发送(&client, container.clone());
    let transport = to.transport().stats().queued_bytes;
    assert!(transport >= before + size, "第一条上传应按物品大小占用传输队列");
    let queued = to.queued_bytes();
    发送(&client, container);
    assert_eq!(to.transport().stats().queued_bytes, transport, "第二条上传应留在连接队列");
    assert!(to.queued_bytes() >= queued + size, "连接队列应计入第二条上传的物品字节");
}

// net-id-tables / 装着的东西的上限照原版 / 创造槽位上传在停读时计入字节
#[test]
fn 创造槽位上传按物品大小排队() {
    检查创造上传排队字节(|client, item| {
        let action = ::game::Action::SetCreativeModeSlot { slot_num: 36, item: Some(item) };
        let packet = server::action::write(&action, 0).expect("应能生成创造槽位包");
        client.send_any(packet).expect("应能发送创造槽位包");
    });
}

// net-id-tables / 装着的东西的上限照原版 / 创造鼠标物品上传在停读时计入字节
#[test]
fn 创造鼠标物品上传按物品大小排队() {
    检查创造上传排队字节(|client, item| server::payloads::send_ui(client.handle(), ::game::menu::UiAct::CreativeCarried(Some(item))));
}

/// 第 `i` 件：名字、补丁、烟花、装着的东西轮着来，每件都不一样。
fn special(i: usize) -> Stack {
    match i % 4 {
        0 => named("stick").with_title(Name::new(&format!("客户端看过 {i}"))),
        1 => named("stick").with_comps(sim::components::load(&format!("{{\"minecraft:custom_data\":{{rmc_seen:{i}}}}}"))),
        2 => named("firework_rocket").with_firework(&Firework { flight: 1, bursts: vec![Burst { shape: 0, colors: vec![i as u32], fade: vec![], trail: false, twinkle: false }] }),
        _ => named("shulker_box").with_contents(vec![Some(named("stick").with_title(Name::new(&format!("盒子里 {i}"))))]),
    }
}

/// 物品栏换成这一批，等客户端手里也是；再清掉，等客户端也清了。
fn show(r: &mut Remote, server: &mut DedicatedServer, ids: std::ops::Range<usize>) {
    let mut items = [const { None }; 36];
    ids.clone().zip(&mut items).for_each(|(i, slot)| *slot = Some(special(i)));
    person(server, |g| g.inv.items = items.clone()).expect("在线");
    r.wait(server, &format!("客户端看到 {ids:?}"), |_, r| r.c.replica.inventory.inv.items == items && r.c.game.inv.items == items);
    drop(items);
    person(server, |g| g.inv.items = [const { None }; 36]).expect("在线");
    r.wait(server, &format!("客户端清掉 {ids:?}"), |_, r| r.c.replica.inventory.inv.items.iter().chain(&r.c.game.inv.items).all(Option::is_none));
}

// item-data / 没有物品拿着就释放 / 客户端看过又没了
#[test]
fn 客户端看过又没了() {
    // 活着的条数是整个进程的，别的测试也在造
    in_child(concat!(module_path!(), "::客户端看过又没了"), || {
        let (dir, home) = (TempDir::server(""), TempDir::new());
        let mut server = dir.start();
        let mut r = Remote::enter(&mut server, &home, Scheme::Quic);
        r.settle(&mut server);
        let base = live_data();
        // 物品栏清空后仍可能留有热身物品的引用，等活着的条数回到热身前再开始。
        show(&mut r, &mut server, 0..36);
        r.wait(&mut server, "热身物品的数据全部释放", |_, _| live_data() == base);
        for k in 1..=28 {
            show(&mut r, &mut server, k * 36..(k + 1) * 36);
        }
        // 服务端和客户端在同一个进程，两边都放开了才回得到原来
        r.wait(&mut server, "活着的条数回到收到之前", |_, _| live_data() == base);
    });
}
