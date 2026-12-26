//! 场景测试：客户端收到物品堆以后（openspec 变更 net-id-tables，`specs/net-id-tables/spec.md`）。
//! 编码自己的和连服务器的在 `crates/server/tests/scenario/net_id_tables.rs`。
//!
//! 收到的内容看 `replica.items.packs`：提示框读的 `gui::PACKS` 是整个进程共用的，别的测试也写，这里不碰。

use crate::replica::Replica;
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{ByteReader, FriendlyByteBuf, StreamCodec};
use sim::backpack::{self, Look};
use sim::item::{Slot, Stack};
use sim::level::Level;
use world::Identifier;

fn named(name: &str) -> Stack {
    Stack::named(name, 1).unwrap_or_else(|| panic!("前提：应有物品 {name}"))
}

/// 写成字节再解出来，像从网上收到的一样。
fn over_the_wire(s: &Stack, lv: &Level) -> ItemStack {
    let mut o = FriendlyByteBuf::new();
    ITEM_STACK.encode(&mut o, &server::stack::write(s, lv)).unwrap_or_else(|e| panic!("写不成包：{e:?}"));
    ITEM_STACK.decode(&mut ByteReader::new(&o.into_vec())).unwrap_or_else(|e| panic!("读不出来：{e:?}"))
}

// net-id-tables / 装着东西的物品带着内容 / 潜影盒的提示框
#[test]
fn 潜影盒的提示框() {
    let (packet, tag) = {
        let mut lv = Level::new(1);
        lv.pack(vec![Some(named("dirt"))]);
        let mut slots: Vec<Slot> = vec![None; 27];
        slots[0] = Some(Stack { count: 64, ..named("stone") });
        slots[13] = Some(Stack { count: 3, ..named("diamond") });
        slots[26] = Some(Stack { count: 16, ..named("egg") });
        let tag = lv.pack(slots);
        assert_eq!(tag, 2, "前提：前面还有一份别的");
        (over_the_wire(&Stack { tag, ..named("shulker_box") }, &lv), tag)
        // 服务端的世界到这里就丢了
    };
    let mut replica = Replica::default();
    assert!(replica.items.packs.is_empty(), "前提：还没收到过");
    let s = replica.items.read(&packet).expect("读得出来").expect("不是空的");
    assert_eq!((s.name(), s.tag), ("shulker_box", tag));
    let list: Vec<_> = replica.items.packs[s.tag as usize - 1].iter().flatten().map(|s| (s.name(), s.count)).collect();
    assert_eq!(list, [("stone", 64), ("diamond", 3), ("egg", 16)]);
    assert!(replica.items.packs[0].is_empty(), "没收到过的那一份是空的");
}

// net-id-tables / 坏的物品堆不收：内容的编号太大时不照着它分内存
#[test]
fn 内容的编号太大() {
    let packet = |n: i32| {
        let mut o = FriendlyByteBuf::new();
        // 1 份内容：编号、1 格、空的
        [1, n, 1, 0].iter().for_each(|v| o.write_var_int(*v));
        let name = Identifier::of("rust_mc", "inside").expect("合法的名字");
        ItemStack { components: vec![(name, o.into_vec().into())], ..ItemStack::new(named("shulker_box").id, 1) }
    };
    let mut replica = Replica::default();
    // -1 按无符号读是最大的编号
    for n in [(1 << 20) + 1, i32::MAX, -1] {
        assert!(replica.items.read(&packet(n)).is_err(), "{n}");
        assert!(replica.items.packs.is_empty(), "{n} 不该留下东西");
    }
    replica.items.read(&packet(5)).expect("前提：编号不大的收得下");
    assert_eq!(replica.items.packs.len(), 5);
}

/// 有这个环境变量就是在子进程里。
const CHILD: &str = "RMC_TEST_NET_ID_TABLES_LOOK";
const DONE: &str = "RMC-CHILD-DONE";

// net-id-tables / 装着东西的物品带着内容（精妙背包带着外观）：外观变回默认时包里没有这个组件，客户端也要变回去
// 外观的表是整个进程共用的，别的测试读存档时会清空它，所以在只跑这一条的子进程里查。
#[test]
fn 背包的外观变回默认() {
    if std::env::var_os(CHILD).is_none() {
        let module = module_path!().split_once("::").expect("在模块里").1;
        let out = std::process::Command::new(std::env::current_exe().expect("找不到测试程序"))
            .args([format!("{module}::背包的外观变回默认").as_str(), "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "1")
            .output()
            .expect("起不了子进程");
        let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success() && stdout.contains(DONE), "子进程失败了，或者没有真的跑：\n{stdout}\n{stderr}");
        return;
    }

    let mut lv = Level::new(1);
    let mut s = named("backpack");
    let pack = lv.pack_of(&mut s).expect("前提：是背包");
    let mut card = named("tank_upgrade");
    let upgrade = lv.upgrade_of(&mut card).expect("前提：储罐是升级卡");
    lv.backpacks[pack].upgrades[0] = Some(card);
    lv.upgrades[upgrade].text = "water".into();
    let amount = lv.tank_capacity(pack) / 10 * 3;
    lv.upgrades[upgrade].set_num(backpack::num::TANK, amount);
    lv.refresh_look(pack);
    let with = over_the_wire(&s, &lv);
    lv.backpacks[pack].upgrades[0] = None;
    lv.refresh_look(pack);
    let without = over_the_wire(&s, &lv);
    let has_look = |i: &ItemStack| i.components.iter().any(|c| c.0.path() == "pack_look");
    assert!(has_look(&with) && !has_look(&without), "前提：默认的外观不写");
    assert_eq!(backpack::look(s.tag), Look::default(), "前提：收到之前是默认的");

    let mut replica = Replica::default();
    assert_eq!(replica.items.read(&with).expect("读得出来"), Some(s));
    assert_eq!(backpack::look(s.tag).tanks, [Some((1, 0.3)), None]);
    assert_eq!(replica.items.read(&without).expect("读得出来"), Some(s));
    assert_eq!(backpack::look(s.tag), Look::default());
    println!("{DONE}");
}
