# 任务

每组是一个功能，组内先写场景测试，再写实现和单元测试，单项测试通过后一起提交，接着做下一组。审查记录写进本目录的 `review.md`，不做的记进 `debt.md`。没有标"需用户"的任务。单项测试推 `-ci` 分支由 CI 跑；本机只跑要读模组 jar 的测试、合回前的本机那一半、截图和跑分，都经过 `cargo-slot.ps1`。

## 1. 身上的粒子（mod-particles）

- [x] 1.1 场景测试：`crates/sim/tests/scenario/mod_effects.rs` 里「玩家身上的原有效果不冒」换成新场景，加「隐身和信标给的少冒」；`crates/client/src/scenario_vanilla_extra.rs` 加「别的客户端看得到」。
- [x] 1.2 实现 D6。验证：`-p sim --test scenario -- mod_effects::`，别的断言"没有粒子"的测试先搜一遍。

## 2. 扔和喷溅（thrown-potions）

- [ ] 2.1 写接口：`ThrownHit` 的三个字段、`GoalCtx::throw_item`、给一片人和生物效果的入口。验证：`cargo check --workspace --all-targets`。
- [ ] 2.2 子代理照规格写场景测试 `mods/vanilla_extra/tests/scenario/thrown_potions.rs`；「生物扔的」用 `crates/modtest` 的测试生物；「另一个客户端看见」放 `scenario_vanilla_extra.rs`。
- [ ] 2.3 实现：扔、发射器、碎裂（D1、D2）、水（D2）、事件和粒子（D3）、酒馆的酒瓶改发颜色。验证：2.2 的测试，酒馆、农夫乐事、森罗厨房的场景测试。
- [ ] 2.4 源码对照：只读子代理对照 `AbstractThrownPotion`、`ThrownSplashPotion`、`ThrowablePotionItem`、`LevelEventHandler.potionSplashParticles`、1053 / 1054。

## 3. 药水云（area-effect-cloud）

- [ ] 3.1 子代理照规格写场景测试 `mods/vanilla_extra/tests/scenario/clouds.rs`；存档和「另一个客户端看到」各放 `server`、`client`。
- [ ] 3.2 实现：`Level::clouds`、每刻、滞留药水留云、存档（D5）、同步（D4）、客户端的粒子。验证：3.1 的测试。
- [ ] 3.3 源码对照：`AreaEffectCloud`、`ThrownLingeringPotion`。

## 4. 死的时候和蜘蛛网（mob-effect-behaviour）

- [ ] 4.1 场景测试 `mods/vanilla_extra/tests/scenario/effect_behaviour.rs`。
- [ ] 4.2 实现 D8 和蜘蛛网；渗浆、编织的粒子换成 `item_slime`、`item_cobweb`。验证：4.1 的测试；源码对照 `Weaving`、`Oozing`、`WindCharged` 三个类。

## 5. 收尾

- [ ] 5.1 跑分：200 瓶同时飞、50 朵云（圈里有生物和没有各一次），和 main 比每刻耗时；`bench_hooks` 不退。验证：数字写进 `review.md`。
- [ ] 5.2 截图：先写原版该显示什么。喷溅的粒子连拍 8 帧（近、远、白天、夜里）；云从出现到缩小连拍；身上的粒子第一人称和第三人称；专用服务器上另一个客户端看到的扔、碎、云、身上的粒子。
- [ ] 5.3 场景对照表；功能审查、稳定性能审查各一个只读子代理。验证：本轮没有采纳的意见，或者采纳的都不改实现。
- [ ] 5.4 合最新的 main，全量测试（CI 两个 job、本机那一半）。
- [ ] 5.5 归档，合回 main，在留言板上写提交号。
