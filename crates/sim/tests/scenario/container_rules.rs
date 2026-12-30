//! container-rules 能力在 sim 层的场景测试（openspec 变更 vanilla-extra-brewing，规格 `specs/container-rules/spec.md`）：
//! 「自带菜单的方块实体」和「漏斗抽走不算」。
//!
//! 点格子的在 `crates/game/tests/scenario/container_rules.rs`；存档再读和空格子的图标在 `crates/client/src/scenario_mod_menus.rs`。
//!
//! 五格的方块是单独的模组 `modtest::testmenu::FIVE`，不能装进这个程序共用的注册表，所以用到它的测试在子进程里跑。

use glam::IVec3;
use modtest::testmenu::{FIVE, NO_SLOTS, TOO_MANY, clear_taken, taken};
use modtest::{Game, RulesDir, block, stack};
use sim::hooks::{Env, ModDef, build};
use sim::level::{View, slot_count};
use sim::place::Edits;
use world::blocks::reg;

const AT: IVec3 = IVec3::new(4, 65, 4);

/// 子进程的标记。
const CHILD: &str = "RMC_TEST_FIVE_CHILD";

/// 在装了 [`FIVE`] 的进程里跑 `body`；`test` 是调它的测试函数的名字。
fn with_five(test: &str, body: fn()) {
    if std::env::var_os(CHILD).is_some() {
        modtest::install_test_mods_with(&[&FIVE]);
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

fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let mut e = Edits::new(&g.world, &mut g.lv);
    let r = f(&mut e);
    e.flush();
    let l = e.finish();
    drop(e);
    for (q, b) in l {
        g.world.set(IVec3::from(q), b);
    }
    r
}

/// 在 [`AT`] 放一个 `five` 的一局。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&FIVE], rules.path()).unwrap_or_else(|e| panic!("五格的方块实体应能登记：{e}"));
    edit(&mut g, |e| e.set(AT, block("rmc_test_five:five")));
    (g, rules)
}

fn build_err(m: &ModDef) -> String {
    let rules = RulesDir::new();
    match build(&[m], &Env { rules_dir: rules.path().to_path_buf() }) {
        Ok(_) => panic!("应启动失败，实际启动成功"),
        Err(e) => e,
    }
}

// container-rules / 自带菜单的方块实体 / 五格的方块实体（摆下、放东西；存档再读在 client）
#[test]
fn own_menu_block_entity_has_exactly_five_slots() {
    with_five("own_menu_block_entity_has_exactly_five_slots", || {
        let (mut g, _rules) = game();
        assert_eq!(slot_count(g.world.block(AT)), 5);
        assert_eq!(g.lv.entities.get(&AT).expect("应有方块实体").items, vec![None; 5]);
        let want: Vec<_> = (1..=5).map(|n| Some(stack("stone", n))).collect();
        edit(&mut g, |e| {
            e.entity(AT).items.clone_from(&want);
            e.inventory_changed(AT);
        });
        g.tick(20);
        assert_eq!(g.lv.entities[&AT].items, want);
    });
}

// container-rules / 自带菜单的方块实体 / 格子太多；需求正文：0 格也不行
#[test]
fn own_menu_slot_count_is_checked() {
    for (m, id) in [(&TOO_MANY, "rmc_test_a:too_many"), (&NO_SLOTS, "rmc_test_a:no_slots")] {
        let e = build_err(m);
        assert!(e.contains(id), "报错里应有 {id}，实际：{e}");
    }
}

// container-rules / 拿走时的回调 / 漏斗抽走不算
#[test]
fn hoppers_do_not_call_on_take() {
    with_five("hoppers_do_not_call_on_take", || {
        let (mut g, _rules) = game();
        let below = AT - IVec3::Y;
        let hopper = reg().parse("minecraft:hopper[facing=down,enabled=true]").expect("有漏斗");
        edit(&mut g, |e| {
            e.set(below, hopper);
            e.entity(AT).items[1] = Some(stack("stone", 2));
        });
        clear_taken();
        g.tick(40);
        assert_eq!(g.lv.entities[&AT].items[1], None, "前提：抽走了");
        assert_eq!(g.lv.entities[&below].items.iter().flatten().map(|s| (s.name(), s.count)).collect::<Vec<_>>(), [("stone", 2)], "前提：在漏斗里");
        assert_eq!(taken(), [], "漏斗抽走的不算玩家拿走");
    });
}
