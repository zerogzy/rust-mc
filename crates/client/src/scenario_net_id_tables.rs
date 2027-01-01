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
