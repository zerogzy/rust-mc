# Tasks

每组先写场景测试、再实现，单项测试通过后自查、提交。例外和规矩照 `docs/冲刺.md`「临时例外」「几个会话同时做时的规矩」「第二波」：不派审查子代理、不排源码对照和逐组跑分，全部做完主代理自查一次；全量测试和端到端过了自己归档、合回 main。标"需用户"的没有。最晚合回 2026-12-25 14:00。

砍线（砍了的记 `debt.md`）：

1. 08:00 第 2 组还有没做完的事件：只留每刻、破坏、放置、右键，其余进"引擎没有的事件"那条警告，对应场景留到下一个变更（先报告）。
2. 10:00 第 7 组（方块实体和菜单）没开始就不做。
3. 11:00 开始收尾，不再加功能。

第 1、3、4、5、6 组不砍。场景测试由子代理写，只看 `specs/`、`design.md`、接口定义、测试模组源码和公共辅助，一个子代理一个文件。单项测试：`cargo test -p jvmbridge --lib --test scenario_compat_bridge_events --test scenario_compat_bridge_items`；动了 `sim`、`world` 的组提交前加 `cargo test -p sim`、`cargo test -p world`。

## 1. 底子：上下文、线程组、命令

- [ ] 1.1 `context.rs` 加三种上下文（D5），`Native` 的读世界、随机数、手上物品的方法改成对每一种都有结果；`BlockCtx::cmd`；线程组（D9）。验证：`cargo test -p jvmbridge` 原有测试全过。
- [ ] 1.2 Java 类：`MobEffect` 一族、`FoodProperties`、`Consumable` 一族、`EntityTypes`、`Mob`、`Inventory`、`MinecraftServer`、`TickTask`、`SidedThreadGroups`、fastutil 和 log4j 用到的几个；命令的本地方法（D8）。验证：`javac` 编过，桥这一边的链接检查没有写错的。

## 2. 事件

- [ ] 2.1 测试模组 `testmod/rmc_test_events`，`tests/common/mod.rs`。
- [ ] 2.2 派子代理写 `scenario_compat_bridge_events.rs`。验证：能编译，因为没实现而失败。
- [ ] 2.3 总线、探针、`@EventBusSubscriber`、造空的事件类（D1、D3）。
- [ ] 2.4 事件表和 Rust 的订阅（D2）、玩家换对象（D6）、启动阶段（D4）。验证：除配置外的场景通过。
- [ ] 2.5 自查，提交。

## 3. 物品

- [ ] 3.1 测试模组 `testmod/rmc_test_items`；派子代理写 `scenario_compat_bridge_items.rs`。验证：能编译，因为没实现而失败。
- [ ] 3.2 属性、`JavaItem`、`super`、出错处理（D7）。验证：场景通过，`cargo test -p sim`、`cargo test -p world` 通过。
- [ ] 3.3 自查，提交。

## 4. 配置

- [ ] 4.1 `define_checked`、`define_names` 和单元测试；`ModConfigSpec` 和交接（D4）。验证：「配置」四个场景通过，`cargo test -p sim` 通过。
- [ ] 4.2 自查，提交。

## 5. Spooky Foods

- [ ] 5.1 `hooks::load_with` 按本次选中的模组算"有移植版"。验证：`cargo test -p client --bin client scenario_` 里走 `hooks::load` 的通过。
- [ ] 5.2 派子代理写 `jar_compat_bridge_foods.rs`，进 `tools/ci/test.ps1` 的本机清单。
- [ ] 5.3 逐项对上；对不上的查 jar 的字节码定谁错。验证：前四个场景通过。提交。

## 6. 试玩

- [ ] 6.1 `bridge-play:eat`（写在 `bridge_play.rs`）。验证：release 客户端 `--offscreen` 退出码 0，截图符合「试玩」。提交。

## 7. 来得及再做：方块实体和菜单

- [ ] 7.1 家具原 jar 的柜台：先跑链接检查看缺口，再定做不做；不做就把缺口记进 `debt.md`。

## 8. 收尾

- [ ] 8.1 主代理自查一次（场景和测试对照、通读改动找崩溃和坏存档、抽查 jar 字节码的数值），写 `review.md`；`debt.md`。
- [ ] 8.2 性能：一次事件回调、一次吃完回调的时间；`bench_hooks` 四项、客户端 `--bench` 和 main 对照一次，写 `bench.md`。
- [ ] 8.3 拿 `merge.lock`，`git merge origin/main`；全量测试：推分支跑 CI，本机 `pwsh tools/ci/test.ps1 -Local`。
- [ ] 8.4 端到端：release 编译，`bridge-play:eat`、第一步的三个视图、展示清单 `rust-mc-wt\demo\run.ps1 -Root <本 worktree> -Who compat-bridge-2`，截图逐张看。
- [ ] 8.5 归档、合回 main、推送、删分支、放开锁，写收尾说明。
