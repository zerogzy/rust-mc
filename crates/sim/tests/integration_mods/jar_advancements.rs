//! 官方 jar 里的进度（openspec 变更 advancements，任务 4.1）。读官方 jar，缺了直接失败；
//! CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。

use modtest::commandhost::CommandGame;
use std::time::Instant;

fn game() -> CommandGame {
    let jar = assets::find_jar(None).expect("找不到 26.3 的官方 jar");
    CommandGame::with_jar(&jar)
}

/// 能力 advancements / 读进度文件 / 载入：26.3 的 1866 份全部读得出来，都接得上父进度
#[test]
fn every_advancement_loads() {
    let mut g = game();
    let bad: Vec<_> = g.commands.failed().iter().filter(|f| f.0.starts_with("进度 ")).collect();
    assert!(bad.is_empty(), "读不懂 {} 份：{bad:#?}", bad.len());
    assert_eq!(g.commands.advancements().len(), 1866);
    // 126 个不是配方的，五棵树的根各自往下数
    let roots = ["story", "nether", "end", "adventure", "husbandry"];
    let shown: i32 = roots.iter().map(|r| g.commands.advancements().iter().filter(|a| a.starts_with(&format!("minecraft:{r}/"))).count() as i32).sum();
    for r in roots {
        g.ok(&format!("advancement grant @s from minecraft:{r}/root"));
    }
    let done = g.commands.advancements().iter().filter(|a| !a.starts_with("minecraft:recipes/") && g.commands.advancement_done(a) == Some(true)).count() as i32;
    assert_eq!(done, shown, "从五个根往下能给到的和文件数对不上：有的没接进树");
    // 返回收回了几个；奖励是配方，学会配方又会完成 recipes/ 里的几个，所以不止这些
    assert!(g.ok("advancement revoke @s everything") >= shown);
    assert_eq!(g.commands.advancements().iter().filter(|a| g.commands.advancement_done(a) == Some(true)).count(), 0);
}

/// 能力 advancements / 起作用的触发器 / 物品栏：原版自己的进度
#[test]
fn vanilla_story_goes_on() {
    let mut g = game();
    g.tick(2);
    assert_eq!(g.commands.advancement_done("minecraft:story/mine_stone"), Some(false));
    g.ok("give @s cobblestone");
    g.tick(1);
    assert_eq!(g.commands.advancement_done("minecraft:story/mine_stone"), Some(true));
    assert_eq!(g.commands.advancement_done("minecraft:story/upgrade_tools"), Some(false));
    // 拿到圆石就学会了石头工具的配方（进度 recipes/ 的奖励）
    assert!(g.commands.knows_recipe("minecraft:stone_pickaxe"));
}

/// 载入多花多少、物品栏变了的一刻要多久（review.md 里的数从这里来）。只打印，不判断。
#[test]
fn timings() {
    let jar = assets::find_jar(None).expect("找不到 26.3 的官方 jar");
    let mut load: Vec<f64> = Vec::new();
    let mut g = CommandGame::with_jar(&jar);
    for _ in 0..5 {
        let t = Instant::now();
        g.reload();
        load.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    g.tick(3);
    let one = |g: &mut CommandGame| {
        let t = Instant::now();
        g.tick(1);
        t.elapsed().as_secs_f64() * 1000.0
    };
    let idle = (0..20).map(|_| one(&mut g)).fold(f64::MAX, f64::min);
    // 用不上的东西：没有哪个进度会完成，一千多条全部判断一遍
    let mut changed: Vec<f64> = Vec::new();
    for i in 0..20 {
        g.host.items[0] = sim::item::Stack::named("bedrock", 1 + i % 2);
        changed.push(one(&mut g));
    }
    changed.sort_by(f64::total_cmp);
    // 一次变 36 格
    for s in g.host.items.iter_mut() {
        *s = sim::item::Stack::named("bedrock", 5);
    }
    let all = one(&mut g);
    println!("载入 {load:.1?} 毫秒；没变的一刻 {idle:.3}，变一格的一刻 中位 {:.3} 最慢 {:.3}，变 36 格 {all:.3} 毫秒", changed[10], changed[19]);
}
