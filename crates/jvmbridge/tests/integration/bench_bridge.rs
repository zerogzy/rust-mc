//! 计时程序（compat-bridge-3 design.md D9、D10）：方块实体每刻回调、一次事件回调、一次吃完回调各要多久。只打印，不断言时间。
//!
//! 默认不跑（时间和机器有关，数字记在 openspec 变更的 bench.md）。跑法：
//! `cargo test --release -p jvmbridge --test integration -- bench_bridge:: --ignored --nocapture`

use crate::common::*;
use glam::IVec3;
use modtest::Game;
use sim::item::{Name, Stack};
use sim::item_use;
use sim::vitals::food;
use std::time::Instant;
use world::blocks::reg;

const MOD: &str = "rmc_test_bench";
/// 量之前先跑这么多次，让 JIT 编好。
const WARM: u32 = 20_000;
/// 量几轮，取中位数。
const ROUNDS: usize = 9;

/// 跑 `n` 次 `f` 平均一次多少纳秒，几轮的中位数和最小、最大。
fn time(what: &str, n: u32, mut f: impl FnMut()) -> f64 {
    let mut v: Vec<f64> = (0..ROUNDS)
        .map(|_| {
            let t = Instant::now();
            for _ in 0..n {
                f();
            }
            t.elapsed().as_nanos() as f64 / n as f64
        })
        .collect();
    v.sort_by(f64::total_cmp);
    println!("{what}：{:.0} 纳秒（{:.0}～{:.0}，{ROUNDS} 轮各 {n} 次）", v[ROUNDS / 2], v[0], v[ROUNDS - 1]);
    v[ROUNDS / 2]
}

/// 方块实体的格子里放什么。
#[derive(Clone, Copy, PartialEq, Debug)]
enum Fill {
    Empty,
    Plain,
    /// 每格一个不同的名字，方块实体之间相同。
    Named,
}

/// 世界里放 `n` 个 `name`（空的话一个也不放），走一刻要多久，和进了几次 JVM。
fn world_tick(s: &Started, name: &str, n: i32, fill: Fill) -> (f64, u64) {
    let mut g = game(s);
    if !name.is_empty() {
        let id = reg().parse(&format!("{MOD}:{name}")).expect("测试模组的方块");
        let Game { world, lv, .. } = &mut g;
        let mut e = sim::place::Edits::new(&*world, lv);
        for i in 0..n {
            e.set(IVec3::new(i % 16, 64 + i / 256, i / 16 % 16), id);
        }
        e.flush();
        let changed = e.finish();
        drop(e);
        for (p, b) in changed {
            world.set(IVec3::from(p), b);
        }
        for be in lv.entities.values_mut().filter(|_| fill != Fill::Empty) {
            for (i, s) in be.items.iter_mut().enumerate() {
                let plain = Stack::named("minecraft:stick", 1).expect("木棍");
                *s = Some(if fill == Fill::Named { plain.with_title(Name::new(&format!("第 {i} 格"))) } else { plain });
            }
        }
    }
    g.tick((WARM / n as u32).max(200));
    let before = jvmbridge::upcalls();
    g.tick(1);
    let calls = jvmbridge::upcalls() - before;
    (time(&format!("世界走一刻，{} 个 {name:?}（{fill:?}）", if name.is_empty() { 0 } else { n }), 100, || g.tick(1)), calls)
}

#[test]
#[ignore = "计时程序，不断言；跑法见文件头"]
fn bench() {
    let dir = TempDir::new();
    copy_test_jar(&subdir(&dir.0, "mods"), MOD);
    let s = start(&dir.0);

    const N: i32 = 512;
    let (none, base) = world_tick(&s, "", N, Fill::Empty);
    for (name, fill) in [("bare", Fill::Empty), ("chest", Fill::Empty), ("chest", Fill::Plain), ("chest", Fill::Named)] {
        let (t, calls) = world_tick(&s, name, N, fill);
        assert_eq!(calls - base, N as u64, "前提：每个方块实体每刻进一次 JVM");
        println!("→ {name}（{fill:?}）每个每刻 {:.0} 纳秒", (t - none) / N as f64);
    }

    let mut g = game(&s);
    let mut n = 0;
    let mut event = || {
        n += 1;
        g.player_tick(n);
    };
    (0..WARM).for_each(|_| event());
    time("一次事件回调（PlayerTickEvent.Post，一个监听）", 20_000, event);

    let mut g = game(&s);
    let held = Stack::named(&format!("{MOD}:bite"), 64).expect("测试模组的食物");
    let f = food(held.name()).expect("bite 应能吃");
    let before = jvmbridge::upcalls();
    let mut eat = || {
        g.player.vitals.food = 0;
        g.lv.events.clear();
        std::hint::black_box(item_use::finish(&mut g.player, &mut g.lv, held.clone(), &mut |p, _, s| p.consume(s.name(), &f)));
    };
    eat();
    assert_eq!(jvmbridge::upcalls() - before, 1, "前提：吃完进一次 JVM");
    (0..WARM).for_each(|_| eat());
    time("一次吃完回调（finishUsingItem，里面调 super）", 20_000, eat);
}

/// 生物每刻回调的代价（openspec 变更 bridge-hooks 3.3）：1000 只猪、1000 只什么都没重写的、1000 只三个每刻的方法都重写成空的。
#[test]
#[ignore = "计时程序，不断言；跑法见文件头"]
fn mobs() {
    use glam::DVec3;
    use sim::mob::Kind;
    let dir = TempDir::new();
    copy_test_jar(&subdir(&dir.0, "mods"), MOD);
    let s = start(&dir.0);
    const N: usize = 1000;
    let mut tick = |name: &str| {
        let mut g = game(&s);
        let kind = Kind::named(name).expect("种类");
        for i in 0..N {
            // 都在 64 格以内：离得更远的会冻住，不走
            g.mobs.spawn(kind, DVec3::new((i % 32) as f64 * 2.5 - 38.75, 64.0, (i / 32) as f64 * 2.5 - 38.75), false, true);
        }
        g.mob_ticks(300);
        let before = jvmbridge::upcalls();
        g.mob_ticks(1);
        let calls = jvmbridge::upcalls() - before;
        (time(&format!("走一刻，{N} 只 {name}，进 JVM {calls} 次"), 20, || g.mob_ticks(1)), calls)
    };
    tick("pig");
    let (plain, calls) = tick("rmc_test_bench:plain");
    assert_eq!(calls, 0, "没重写的不该进 JVM");
    let (hollow, calls) = tick("rmc_test_bench:hollow");
    assert_eq!(calls, 3 * N as u64, "前提：三个方法每只每刻各进一次");
    println!("→ 每次回调 {:.0} 纳秒", (hollow - plain) / (3 * N) as f64);
}
