//! client 层的方块行为场景测试（openspec 变更 mod-registry，任务 7.2，
//! 规格 `openspec/changes/mod-registry/specs/block-behavior/spec.md`）。
//!
//! 只有「计划刻 / 计划刻随存档」：计划刻存在 `LevelData` 里，存档在 client。其余场景在 sim、world 的场景测试里。
//!
//! 要用测试模组 `rmc_test_a` 的 `delay`，所以测试本体用 `testkit::with_test_mods` 在子进程里跑（design.md D13）。
//! 世界目录建在系统临时目录下的 `rmc-test-*`（`save::testkit::temp_root`），由 `Root` 守卫在测试结束（包括断言失败）时删掉。

use crate::inventory::Inventory;
use crate::save::testkit::{self, put, temp_root};
use crate::save::{self, LevelData};
use crate::testkit::with_test_mods;
use glam::IVec3;
use modtest::{Call, Game, RulesDir, calls, clear_calls, stack};
use sim::level::{Level, View};
use std::fs;
use std::path::PathBuf;
use world::blocks::reg;

/// 临时世界根目录；丢掉时整个删掉（断言失败时也删）。
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// block-behavior / 计划刻 / 计划刻随存档：`delay` 的 `on_place` 排下 5 刻后的计划刻；在第 100 刻放下，
/// 放下后第 2 刻保存，重新读档后再推进 3 刻，`tick` 被调用 1 次（在第 105 刻）。
#[test]
fn 计划刻随存档() {
    with_test_mods(concat!(module_path!(), "::计划刻随存档"), || {
        clear_calls();
        let rules = RulesDir::new();
        let mut g = Game::new(&[], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
        let at = IVec3::new(0, 64, 0);
        // 玩家默认站在 (0.5,64,0.5)，正好占着 (0,64,0)，放 delay 会被自己挡住；挪开（规格没说玩家站在哪）
        let stand = glam::DVec3::new(2.5, 64.0, 2.5);
        g.player.pos = stand;
        g.player.old_pos = stand;

        // 第 100 刻放下
        g.lv.time = 100;
        let delay = stack("rmc_test_a:delay", 1);
        assert_eq!(g.place(delay.id, IVec3::new(0, 63, 0)).map(|(p, _)| p), Some(at), "delay 应放在 (0,64,0)");
        let id = g.world.block(at);
        assert_eq!(reg().block(id).name, "rmc_test_a:delay", "(0,64,0) 应是 delay");
        assert_eq!(calls().iter().filter(|c| matches!(c, Call::OnPlace { block: "delay", .. })).count(), 1, "前提：delay 的 on_place 被调用 1 次（排下计划刻）");

        // 放下后第 2 刻保存（走一遍真的存档：写进 rmc-test- 世界目录，再 open 读回来）
        g.tick(2);
        assert!(!calls().iter().any(|c| matches!(c, Call::Tick { .. })), "前提：保存前 tick 还没被调用");
        let root = Root(temp_root("bb-ticks"));
        let mut edits = std::collections::HashMap::new();
        put(&mut edits, at, id);
        let world = testkit::world(&Inventory::default(), LevelData::capture(&g.lv, None));
        testkit::write(&root.0, "w", &edits, world).unwrap_or_else(|e| panic!("保存失败：{e}"));

        // 重新读档：新建 Level，restore 读回来的 LevelData，换进这一局
        let l = save::open(&root.0, "w").unwrap_or_else(|e| panic!("读存档失败：{e}"));
        let w = l.world.as_ref().expect("存档里应该有 world.json");
        let mut lv = Level::new(w.seed as u64);
        w.level.restore(&mut lv, &l.edits);
        drop(l);
        lv.set_hooks(g.hooks.clone());
        assert_eq!(lv.time, 102, "读回来的世界刻应是保存时的第 102 刻");
        g.lv = lv;

        // 再推进 3 刻
        g.tick(3);
        let got: Vec<u64> = calls().into_iter().filter_map(|c| if let Call::Tick { block: "delay", pos, time } = c { (pos == at).then_some(time) } else { None }).collect();
        assert_eq!(got.len(), 1, "重新读档后推进 3 刻，tick 应被调用 1 次；实际记下的世界刻：{got:?}");
        assert_eq!(got, vec![105], "tick 应在第 105 刻被调用");
    });
}
