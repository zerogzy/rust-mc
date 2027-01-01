//! 场景测试：菜单格子的规矩和「拿走时」的回调（openspec 变更 vanilla-extra-brewing，`specs/container-rules/spec.md`），
//! 点击走 `Game::act`。
//!
//! 期望值照 26.3 `AbstractContainerMenu.doClick`、`Slot`。菜单是 `modtest::testmenu::FIVE` 的，药水是 `vanilla_extra` 的；
//! 注册表一个进程只装一次，这个程序别的测试用的是不带模组的，所以每个测试在子进程里跑。

use game::access::{EditWorld, edit};
use game::menu::{ContainerInput, OUTSIDE, SlotRef};
use game::{Action, Game};
use glam::{DVec3, IVec3};
use modtest::testmenu::{FIVE, clear_taken, taken};
use sim::Blocks;
use sim::alchemy::Potion;
use sim::hooks::{Env, Hooks, ModDef, build};
use sim::item::{Slot, Stack};
use sim::menu::MenuTypes;
use sim::player::GameMode;
use sim::uses::Menu;
use std::collections::HashMap;
use std::sync::Arc;
use world::{AIR, BlockId, STONE, reg};

static MODS: [&ModDef; 2] = [&vanilla_extra::MOD, &FIVE];

/// 开着的方块在哪。
const AT: IVec3 = IVec3::new(0, 64, 2);

/// 子进程的标记。
const CHILD: &str = "RMC_TEST_CONTAINER_RULES_CHILD";

/// 在装了 [`MODS`] 的进程里跑 `body`；`test` 是调它的测试函数的名字。
fn with_menu(test: &str, body: fn()) {
    if std::env::var_os(CHILD).is_some() {
        modtest::install_test_mods_with(&MODS);
        return body();
    }
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([format!("container_rules::{test}").as_str(), "--exact", "--nocapture", "--test-threads=1"])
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

/// 开着五格菜单的一局，物品栏是空的。
struct Bench {
    g: Game,
    w: Flat,
}

impl Bench {
    /// 容器里先放好 `items`。
    fn open(items: &[(usize, Stack)]) -> Self {
        let rules = modtest::RulesDir::new();
        let hooks: Arc<Hooks> = Arc::new(build(&MODS, &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("应通过启动检查：{e}")));
        let key = MenuTypes::of(&hooks).by_name("rmc_test_five:five").expect("登记过");
        let (mut g, mut w) = (Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival), Flat::default());
        g.inv = Default::default();
        g.lv.set_hooks(hooks);
        let state = reg().default_of("rmc_test_five:five").expect("有这个方块");
        edit(&mut w, &mut g.lv, |e| {
            e.set(AT, state);
            for (i, s) in items.iter().cloned() {
                e.entity(AT).items[i] = Some(s);
            }
        });
        g.open_menu(Menu::Mod(AT, key), state, &mut w);
        assert_eq!(g.menu.slots.len(), 41, "前提：五格加玩家的 36 格");
        clear_taken();
        Self { g, w }
    }

    fn num(&self, r: SlotRef) -> i16 {
        self.g.menu.slots.iter().position(|&s| s == r).unwrap_or_else(|| panic!("菜单里应有 {r:?}")) as i16
    }

    fn click(&mut self, slot_num: i16, button_num: u8, input: ContainerInput) {
        let container_id = self.g.menu.id;
        self.g.act(Action::ContainerClick { container_id, slot_num, button_num, input }, &mut self.w);
    }

    /// 点容器第 `k` 格。
    fn boxed(&mut self, k: usize, button: u8, input: ContainerInput) {
        let n = self.num(SlotRef::Box(k));
        self.click(n, button, input);
    }

    fn slot(&self, k: usize) -> Slot {
        self.g.lv.entities[&AT].items[k].clone()
    }
}

fn stone(n: u8) -> Stack {
    Stack::named("stone", n).expect("有石头")
}

fn dirt(n: u8) -> Stack {
    Stack::named("dirt", n).expect("有泥土")
}

fn bottle(potion: &str) -> Stack {
    let id = reg().item("potion").expect("有药水瓶");
    Potion::parse(&format!("minecraft:{potion}")).unwrap_or_else(|| panic!("没有药水 {potion}")).stack(id, 1)
}

/// 手里那样东西放进第 0 格的一种办法：名字、东西先放哪、怎么点。
type Way = (&'static str, fn(&mut Bench) -> &mut Slot, fn(&mut Bench));

const WAYS: [Way; 7] = [
    ("左键", |b| &mut b.g.inv.carried, |b| b.boxed(0, 0, ContainerInput::Pickup)),
    ("右键", |b| &mut b.g.inv.carried, |b| b.boxed(0, 1, ContainerInput::Pickup)),
    ("左键拖动", |b| &mut b.g.inv.carried, |b| {
        b.click(OUTSIDE, 0, ContainerInput::QuickCraft);
        b.boxed(0, 1, ContainerInput::QuickCraft);
        b.click(OUTSIDE, 2, ContainerInput::QuickCraft);
    }),
    ("右键拖动", |b| &mut b.g.inv.carried, |b| {
        b.click(OUTSIDE, 4, ContainerInput::QuickCraft);
        b.boxed(0, 5, ContainerInput::QuickCraft);
        b.click(OUTSIDE, 6, ContainerInput::QuickCraft);
    }),
    ("数字键", |b| &mut b.g.inv.items[3], |b| b.boxed(0, 3, ContainerInput::Swap)),
    ("副手键", |b| &mut b.g.inv.offhand, |b| b.boxed(0, 40, ContainerInput::Swap)),
    ("Shift 点击", |b| &mut b.g.inv.items[3], |b| {
        let n = b.num(SlotRef::Inv(3));
        b.click(n, 0, ContainerInput::QuickMove);
    }),
];

// container-rules / 格子的规矩看得到整个物品 / 只收一种药水
#[test]
fn a_slot_can_accept_only_one_potion() {
    with_menu("a_slot_can_accept_only_one_potion", || {
        let (water, night) = (bottle("water"), bottle("night_vision"));
        assert_eq!(water.id, night.id, "前提：是同一种物品，只有组件不一样");
        for (way, held, act) in WAYS {
            let mut b = Bench::open(&[]);
            *held(&mut b) = Some(water.clone());
            act(&mut b);
            assert_eq!((b.slot(0), held(&mut b).clone()), (Some(water.clone()), None), "{way}：水瓶应放进去");

            let mut b = Bench::open(&[]);
            *held(&mut b) = Some(night.clone());
            act(&mut b);
            assert_eq!((b.slot(0), held(&mut b).clone()), (None, Some(night.clone())), "{way}：夜视药水应留在原来的地方");
        }
    });
}

// container-rules / 格子的规矩看得到整个物品 / 只收一种药水（格子里已经有水瓶时，换也换不进去）
#[test]
fn a_refused_potion_is_not_swapped_in() {
    with_menu("a_refused_potion_is_not_swapped_in", || {
        let (water, night) = (bottle("water"), bottle("night_vision"));
        for (way, held, act) in WAYS {
            let mut b = Bench::open(&[(0, water.clone())]);
            *held(&mut b) = Some(night.clone());
            act(&mut b);
            assert_eq!((b.slot(0), held(&mut b).clone()), (Some(water.clone()), Some(night.clone())), "{way}：两样都不动");
        }
    });
}

// container-rules / 拿走时的回调 / 每种拿法都调
#[test]
fn every_way_of_taking_calls_on_take_once() {
    with_menu("every_way_of_taking_calls_on_take_once", || {
        // 名字、第几格的键、点法、拿走几个；格子里有 9 个石头，手上、物品栏是空的
        let ways: [(&str, u8, ContainerInput, u8); 7] = [
            ("左键", 0, ContainerInput::Pickup, 9),
            // (9 + 1) / 2
            ("右键", 1, ContainerInput::Pickup, 5),
            ("数字键", 2, ContainerInput::Swap, 9),
            ("副手键", 40, ContainerInput::Swap, 9),
            ("Shift 点击", 0, ContainerInput::QuickMove, 9),
            ("丢一个", 0, ContainerInput::Throw, 1),
            ("丢一组", 1, ContainerInput::Throw, 9),
        ];
        for (way, button, input, n) in ways {
            let mut b = Bench::open(&[(1, stone(9))]);
            b.boxed(1, button, input);
            assert_eq!(b.slot(1), stone(9).with(9 - n), "前提：{way} 拿走 {n} 个");
            assert_eq!(taken(), [stone(n)], "{way}：调一次，参数是拿走的那些");
        }
    });
}

// container-rules / 拿走时的回调 / 每种拿法都调（物品自己处理右键，像收纳袋：26.3 `Slot.safeTake`）
#[test]
fn an_item_that_grabs_from_the_slot_calls_on_take() {
    with_menu("an_item_that_grabs_from_the_slot_calls_on_take", || {
        for (had, left) in [(9, stone(9).with(7)), (2, None)] {
            let mut b = Bench::open(&[(1, stone(had))]);
            let grabber = Stack::named("rmc_test_five:grabber", 1).expect("登记过");
            b.g.inv.carried = Some(grabber.clone());
            b.boxed(1, 1, ContainerInput::Pickup);
            assert_eq!((b.slot(1), b.g.inv.carried), (left, Some(grabber)), "前提：少了 2 个");
            assert_eq!(taken(), [stone(2)]);
        }
    });
}

// container-rules / 拿走时的回调 / 每种拿法都调（双击收集：每个被收的格子一次）
#[test]
fn collecting_calls_on_take_for_each_slot() {
    with_menu("collecting_calls_on_take_for_each_slot", || {
        let mut b = Bench::open(&[(1, stone(9))]);
        b.g.inv.carried = Some(stone(1));
        let empty = b.num(SlotRef::Inv(0));
        b.click(empty, 0, ContainerInput::PickupAll);
        assert_eq!((b.g.inv.carried.clone(), b.slot(1)), (Some(stone(10)), None), "前提：收走了");
        assert_eq!(taken(), [stone(9)]);

        let mut b = Bench::open(&[(1, stone(9)), (3, stone(4))]);
        b.g.inv.carried = Some(stone(1));
        b.click(empty, 0, ContainerInput::PickupAll);
        assert_eq!(b.g.inv.carried, Some(stone(14)), "前提：两格都收走了");
        assert_eq!(taken(), [stone(9), stone(4)], "从前往后，一格一次");
    });
}

// container-rules / 拿走时的回调 / 每种拿法都调（数字键换：两边都有东西，拿走的是格子里原来的）
#[test]
fn swapping_with_a_hotbar_slot_calls_on_take() {
    with_menu("swapping_with_a_hotbar_slot_calls_on_take", || {
        let mut b = Bench::open(&[(1, stone(9))]);
        b.g.inv.items[2] = Some(dirt(4));
        b.boxed(1, 2, ContainerInput::Swap);
        assert_eq!((b.slot(1), b.g.inv.items[2].clone()), (Some(dirt(4)), Some(stone(9))), "前提：换了");
        assert_eq!(taken(), [stone(9)]);
    });
}

// container-rules / 拿走时的回调（26.3 `AbstractContainerMenu.doClick` 的 PICKUP：手上和格子里是两样东西时直接对调，
// 不调 `onTake`；只放东西的也不调）
#[test]
fn swapping_with_the_cursor_or_placing_does_not_call_on_take() {
    with_menu("swapping_with_the_cursor_or_placing_does_not_call_on_take", || {
        for button in [0, 1] {
            let mut b = Bench::open(&[(1, stone(9))]);
            b.g.inv.carried = Some(dirt(4));
            b.boxed(1, button, ContainerInput::Pickup);
            assert_eq!((b.slot(1), b.g.inv.carried), (Some(dirt(4)), Some(stone(9))), "前提：对调了");
            assert_eq!(taken(), [], "对调不调");
        }
        // 放进空格子、往同样的东西上添、数字键放进空格子
        let mut b = Bench::open(&[(2, stone(1))]);
        b.g.inv.carried = Some(stone(5));
        b.boxed(1, 1, ContainerInput::Pickup);
        b.boxed(2, 0, ContainerInput::Pickup);
        b.g.inv.items[0] = Some(dirt(3));
        b.boxed(3, 0, ContainerInput::Swap);
        assert_eq!([1, 2, 3].map(|k| b.slot(k)), [Some(stone(1)), Some(stone(5)), Some(dirt(3))], "前提：都放进去了");
        assert_eq!(taken(), []);
    });
}
