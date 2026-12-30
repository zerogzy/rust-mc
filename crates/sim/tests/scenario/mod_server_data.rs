//! 场景测试：挂在服务器上的模组数据（openspec 变更 level-identity，`specs/mod-server-data/spec.md`），不用存档的部分。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。这里是「挂在服务器上的数据」3 个；「服务器上的数据随存档保存」和
//! 「模组问得到维度」在 `crates/client/src/scenario_mod_server_data.rs`：世界每刻、服务端任务、当场改世界的一步由 `game` 触发，
//! 本 crate 的测试够不着；没有玩家的世界里生物的事件在这里。
//!
//! 约定同 `mod_attachments.rs`：模组列表里放 `modtest::TEST_A`，键用 `modtest::counter` 取，处理器从本线程的 `KEY` 里拿键。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, TEST_A, counter};
use sim::hooks::{Actor, AttachKey, Cmd, Holder, LivingIncomingDamage, ModDef, Prio, Registrar, UseItemOn};
use sim::level::Level;
use sim::mob::Kind;
use sim::place::UP;
use std::cell::Cell;

/// 用 `rmc_test_a` 加上这些模组建一局。规则目录随返回值一起活着。
fn game(extra: &[&ModDef]) -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut mods: Vec<&ModDef> = vec![&TEST_A];
    mods.extend_from_slice(extra);
    let g = Game::new(&mods, rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    (g, rules)
}

thread_local! {
    /// 本测试这一局里 `rmc_test_a:counter` 的键（处理器用）。
    static KEY: Cell<Option<AttachKey<u32>>> = const { Cell::new(None) };
}

fn key() -> AttachKey<u32> {
    KEY.get().expect("测试要先放好键")
}

/// mod-server-data / 挂在服务器上的数据 / 和世界上的互不相干
#[test]
fn 和世界上的互不相干() {
    let (mut g, _r) = game(&[]);
    let k = counter(&g.hooks);
    // 模组的写法：用命令设，从事件上下文读
    g.apply(vec![Cmd::set_data(Holder::Server, k, 1), Cmd::set_data(Holder::Level, k, 2)]);
    let (read, _) = g.lv.with_ctx(&g.world, None::<&Actor>, |ctx| (ctx.data(Holder::Server, k), ctx.data(Holder::Level, k)));
    assert_eq!(read, (1, 2), "事件上下文里取到的（服务器上的，世界上的）rmc_test_a:counter");
    let held = (g.lv.shared.attachments.get(k).copied(), g.lv.attachments.get(k).copied());
    assert_eq!(held, (Some(1), Some(2)), "存着的（服务器上的，世界上的）rmc_test_a:counter");
}

/// mod-server-data / 挂在服务器上的数据 / 换一个世界还是同一份
#[test]
fn 换一个世界还是同一份() {
    let (mut g, _r) = game(&[]);
    let k = counter(&g.hooks);
    let mut other = Level::new(2);
    other.set_hooks(g.hooks.clone());
    g.lv.shared.attachments.set_data(k, 5);
    g.lv.attachments.set_data(k, 6);

    g.lv.pass_shared(&mut other);

    assert_eq!(other.shared.attachments.get(k).copied(), Some(5), "轮到世界乙走，服务器上的 rmc_test_a:counter");
    assert!(!other.attachments.has_data(k), "世界乙上不应有 rmc_test_a:counter");
}

/// 右键方块事件：读出服务器上的 counter，交出设成它加 1 的命令。
fn count_on_server(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |_, ctx| {
        let n = ctx.data(Holder::Server, key());
        ctx.cmd(Cmd::set_data(Holder::Server, key(), n + 1));
    });
}
const COUNT_ON_SERVER: ModDef = ModDef { id: "rmc_test_count_on_server", deps: &[], init: count_on_server };

/// mod-server-data / 挂在服务器上的数据 / 处理器读和改
#[test]
fn 处理器读和改() {
    let (mut g, _r) = game(&[&COUNT_ON_SERVER]);
    let k = counter(&g.hooks);
    KEY.set(Some(k));
    let floor = IVec3::new(0, 63, 2);
    for _ in 0..3 {
        g.right_click(floor, UP, floor.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
    }
    assert_eq!(g.lv.shared.attachments.get(k).copied(), Some(3), "右键 3 次以后服务器上的 rmc_test_a:counter");
    assert!(!g.lv.attachments.has_data(k), "世界上不应有 rmc_test_a:counter");
}

thread_local! {
    /// 受伤事件里问到的维度。
    static HURT_IN: Cell<Option<world::Identifier>> = const { Cell::new(None) };
}

fn note_hurt(r: &mut Registrar) {
    r.on::<LivingIncomingDamage>(Prio::Normal, |_, ctx| HURT_IN.set(Some(ctx.dimension())));
}
const NOTE_HURT: ModDef = ModDef { id: "rmc_test_note_hurt", deps: &[], init: note_hurt };

/// mod-server-data / 模组问得到维度 / 需求正文：世界里一个玩家都没有，生物的事件也问得到
#[test]
fn 没有玩家的世界里生物受伤() {
    let (mut g, _r) = game(&[&NOTE_HURT]);
    let cave = world::Identifier::parse("rmc_test:cave").unwrap();
    g.lv.dimension = cave;
    g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 0.5), false, false);
    // 和 `game` 走一刻的次序一样
    g.lv.brief_mobs(&mut g.mobs);
    g.mobs.tick_all(&g.world, &[]);

    assert!(g.mobs.hurt(&g.world, 0, 1.0, 0, None, 0.0), "前提：牛受了伤");
    assert_eq!(HURT_IN.get(), Some(cave), "受伤事件的上下文给出的维度");
}
