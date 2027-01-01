//! 场景测试：item-data 要开界面的部分（openspec 变更 item-data-ownership，`specs/item-data/spec.md`）。
//! 别的在 `crates/sim/tests/scenario/item_data.rs`。
//!
//! 活着的数据是整个进程一起数的，所以测试在子进程里单独跑。

use game::access::EditWorld;
use game::menu::{ContainerInput, SlotRef};
use game::{Action, Game};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::item::{Live, Stack, live_data};
use sim::player::GameMode;
use sim::uses::Menu;
use std::collections::HashMap;
use world::{AIR, BlockId, STONE};

/// 子进程的标记。
const CHILD: &str = "RMC_TEST_ITEM_DATA_CHILD";

/// 在只跑 `test` 这一个测试的子进程里跑 `body`。
fn alone(test: &str, body: fn()) {
    if std::env::var_os(CHILD).is_some() {
        return body();
    }
    let module = module_path!().split_once("::").expect("在测试程序的模块里").1;
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([format!("{module}::{test}").as_str(), "--exact", "--nocapture"])
        .env(CHILD, "1")
        .output()
        .expect("跑不起子进程");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    print!("{stdout}");
    eprint!("{stderr}");
    assert!(stdout.contains("1 passed") || stdout.contains("1 failed"), "子进程里没有跑到测试 {test}");
    assert!(out.status.success(), "测试 {test} 在子进程里失败了（输出见上）");
}

#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 铁砧在哪。
const AT: IVec3 = IVec3::new(0, 64, 2);

fn stick() -> Stack {
    Stack::named("stick", 1).expect("有木棍")
}

/// 打开铁砧，放进一根木棍，依次打 `names`，不取出来，关掉。关之前叫一次 `before_close`。
fn rename(g: &mut Game, w: &mut Flat, names: &[String], before_close: impl FnOnce()) {
    g.inv = Default::default();
    let anvil = world::id_of("anvil").expect("有铁砧");
    w.apply(&[(AT.to_array(), anvil)]);
    g.open_menu(Menu::Anvil(AT), anvil, w);
    g.inv.carried = Some(stick());
    let slot_num = g.menu.slots.iter().position(|&s| s == SlotRef::Craft(0)).expect("铁砧有左边那格") as i16;
    let container_id = g.menu.id;
    g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input: ContainerInput::Pickup }, w);
    assert_eq!((&g.inv.craft[0], &g.inv.carried), (&Some(stick()), &None), "前提：木棍放进去了");
    for name in names {
        g.act(Action::RenameItem { name: name.clone() }, w);
        assert_eq!(g.menu.result.as_ref().map(|s| s.title().as_str()), Some(name.as_str()), "前提：结果格是刚打的名字");
    }
    before_close();
    g.act(Action::ContainerClose { container_id }, w);
    assert!(g.menu.menu.is_none(), "前提：铁砧关了");
    assert_eq!(g.inv.items.iter().flatten().collect::<Vec<_>>(), [&stick()], "木棍还给玩家，没有改名");
}

// item-data / 没有物品拿着就释放 / 改名只留新的
#[test]
fn 改名只留新的() {
    alone("改名只留新的", || {
        let (mut g, mut w) = (Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival), Flat::default());
        // 先走一遍，用后面不用的名字：第一次用到时才登记、一直留着的不算在后面
        rename(&mut g, &mut w, &["热身".to_string()], || {});
        let base = live_data();
        let names: Vec<String> = (0..1000).map(|i| format!("名字{i}")).collect();
        rename(&mut g, &mut w, &names, || {
            assert_eq!(live_data(), Live { data: base.data + 1, names: base.names + 1, ..base }, "打了 1000 个，只有结果格里最新的那个还在");
        });
        assert_eq!(live_data(), base, "关掉以后");
    });
}

// item-data / 容器里的东西存在物品上：手上拿着东西右键物品栏里的工具箱，东西进到工具箱里，手上的没了；再放一次叠在一起
#[test]
fn 右键塞进工具箱() {
    let (mut g, mut w) = (Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival), Flat::default());
    let bread = |n| Stack::named("bread", n).expect("有面包");
    g.inv.items[9] = Stack::named("toolbox", 1);
    let slot_num = g.menu.slots.iter().position(|&s| s == SlotRef::Inv(9)).expect("物品栏里有第 9 格") as i16;
    let container_id = g.menu.id;
    for total in [4, 8] {
        g.inv.carried = Some(bread(4));
        g.act(Action::ContainerClick { container_id, slot_num, button_num: 1, input: ContainerInput::Pickup }, &mut w);
        assert_eq!(g.inv.carried, None, "手上的都塞进去了");
        let inside: Vec<_> = g.inv.items[9].as_ref().expect("工具箱还在").contents().iter().flatten().cloned().collect();
        assert_eq!(inside, [bread(total)]);
    }
}

/// 物品数据的槽号从 0 起，第 24 号槽在工具箱界面之外。
const HIDDEN_TOOLBOX_SLOT: usize = 24;

fn toolbox_with_diamond() -> Stack {
    let mut contents = vec![None; HIDDEN_TOOLBOX_SLOT + 1];
    contents[HIDDEN_TOOLBOX_SLOT] = Some(Stack::named("diamond", 1).expect("有钻石"));
    Stack::named("toolbox", 1).expect("有工具箱").with_contents(contents)
}

#[test]
fn 右键塞进工具箱保留隐藏格() {
    let (mut g, mut w) = (Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative), Flat::default());
    let toolbox = toolbox_with_diamond();
    let bread = Stack::named("bread", 4).expect("有面包");
    let slot_num = g.menu.slots.iter().position(|&s| s == SlotRef::Inv(9)).expect("物品栏里有第 9 格") as i16;
    g.act(Action::SetCreativeModeSlot { slot_num, item: Some(toolbox.clone()) }, &mut w);
    assert_eq!(g.inv.items[9].as_ref(), Some(&toolbox), "前提：创造模式发来的工具箱含隐藏格");

    g.inv.carried = Some(bread.clone());
    let container_id = g.menu.id;
    g.act(Action::ContainerClick { container_id, slot_num, button_num: 1, input: ContainerInput::Pickup }, &mut w);
    assert_eq!(g.inv.carried, None, "面包应已塞进工具箱");
    let mut expected = toolbox.contents().to_vec();
    expected[0] = Some(bread);
    assert_eq!(g.inv.items[9].as_ref().expect("工具箱还在").contents(), expected.as_slice());
}

#[test]
fn 打开主副手的工具箱编辑时保留隐藏格() {
    for (hand, creative_slot) in [(Some(0), 36), (None, 45)] {
        let (mut g, mut w) = (Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative), Flat::default());
        let toolbox = toolbox_with_diamond();
        let bread = Stack::named("bread", 4).expect("有面包");
        g.act(Action::SetCreativeModeSlot { slot_num: creative_slot, item: Some(toolbox.clone()) }, &mut w);
        assert_eq!(g.inv.hand(hand.is_none()).as_ref(), Some(&toolbox), "前提：这一手的工具箱含隐藏格");
        assert!(g.open_toolbox(hand, &mut w), "前提：打开了手上的工具箱");
        let slot_num = g.menu.slots.iter().position(|&s| s == SlotRef::Box(0)).expect("工具箱有第 0 格") as i16;
        let container_id = g.menu.id;

        g.inv.carried = Some(bread.clone());
        g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input: ContainerInput::Pickup }, &mut w);
        assert_eq!(g.inv.carried, None, "面包应已放进工具箱");
        g.act(Action::ContainerClose { container_id }, &mut w);
        assert!(g.menu.menu.is_none(), "前提：工具箱已关上");
        let mut expected = toolbox.contents().to_vec();
        expected[0] = Some(bread);
        assert_eq!(g.inv.hand(hand.is_none()).as_ref().expect("工具箱还在手上").contents(), expected.as_slice(), "手上槽号 {hand:?}");
    }
}
