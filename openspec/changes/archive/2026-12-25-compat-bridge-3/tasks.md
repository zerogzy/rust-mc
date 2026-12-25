# Tasks

例外和规矩照 `docs/冲刺.md`「2026-12-25 当天的做法」：不派审查子代理，全部做完主代理自查一次；全量测试过了自己归档、合回 main。标"需用户"的没有。2026-12-25 22:00 到 2026-12-26 06:36 不往 main 合。

场景测试由子代理写，只看 `specs/`、`design.md`、接口定义、测试模组源码和公共辅助，一个子代理一个文件，只写测试文件。每组开始前 `git merge origin/main`。编译带 `-j 8`；编译、跑测试、跑客户端前先看 `e2e.lock`。

单项测试：`cargo test -p jvmbridge --lib --test scenario_compat_bridge_menus`；动了 `sim` 的组提交前加 `cargo test -p sim`，动了 `client` 的加 `cargo test -p client --bin client` 里相关的。

砍线（砍了的记 `debt.md`）：

1. 第 5 组（座位）到 2026-12-25 19:00 还没开始就不做：实体类型照样收下，`addFreshEntity` 返回假、写一条警告，椅子右键没反应，jar 装得上；对应的规格 `compat-bridge-seats` 和家具里椅子的场景留到下一个变更，收尾说明里写。
2. 比较器、物品能力里除了家具用到的以外的部分。

第 1 到 4 组、第 6 组不砍。

## 1. 底子：Java 类和注册

- [x] 1.1 `sim`：`MenuLogic` 和 `MenuType.logic`、`BlockCtx` 要的取值方法、`Did::Ride`；`modapi`：`MenuPainter`、`GuiGraphics::translate`（D5、D6、D7）。验证：`cargo test -p sim`、`cargo build --workspace` 通过，移植版没有改动。
- [x] 1.2 Java 同名类：方块实体、容器、菜单、界面、实体、能力、存档读写、`SinkCounter` 用到的几个；签名照 26.3 和 NeoForge 参考源码。验证：`javac` 编过，`tools/链接检查` 对家具 jar 清零，剩下的逐条记 `debt.md`（场景「链接检查」）。
- [x] 1.3 `ModLoading`、`Commit` 收集并注册三个新注册表，触发 `RegisterCapabilitiesEvent`、`RegisterMenuScreensEvent`、`EntityRenderersEvent.RegisterRenderers`（D2）。验证：`cargo test -p jvmbridge` 原有测试全过，家具 jar 装上没有错误。提交。

## 2. 方块实体

- [x] 2.1 测试模组 `testmod/rmc_test_menus`；派子代理写 `scenario_compat_bridge_menus.rs`（`compat-bridge-block-entities`、`compat-bridge-menus`、`compat-bridge-seats` 里 Java 那半的场景）。验证：能编译，因为没实现而失败。
- [x] 2.2 `JavaData`、`BlockEntities` 缓存和同步、存档（D3）。验证：「格子和引擎是同一份」「自己的数据和存档」的场景通过。
- [x] 2.3 每刻、开关、能力、比较器、出错（D4、D8）。验证：`compat-bridge-block-entities` 的场景全过，`cargo test -p sim` 通过。自查，提交。

## 3. 菜单

- [x] 3.1 `openMenu`、`MenuLogic` 的 Java 实现、Shift 点击、`stillValid`、`removed`（D5）。验证：`compat-bridge-menus` 前四个需求的场景通过。
- [x] 3.2 客户端 `modmenu.rs` 用 `MenuLogic`，每刻 `stillValid`。验证：`cargo test -p client --bin client scenario_mod_menus`、`scenario_mcwfurnitures` 通过（移植版没变）。自查，提交。

## 4. Java 画的界面

- [x] 4.1 `Screen`、`AbstractContainerScreen`、`GuiGraphicsExtractor`、`Font`，记下来再放（D6）。验证：「界面由 Java 画」「菜单和界面出错」的场景通过。
- [x] 4.2 客户端 `modmenu.rs` 用 `MenuPainter`。验证：同 3.2。自查，提交。

## 5. 座位（可砍）

- [x] 5.1 派子代理写 `scenario_bridge_seat.rs`（`client`，「起来」的场景）。验证：能编译，因为没实现而失败。
- [x] 5.2 Java 的实体表、`Did::Ride`、客户端坐下和起来（D7）。验证：`compat-bridge-seats` 的场景全过。自查，提交。

## 6. 家具

- [x] 6.1 派子代理写 `jar_compat_bridge_furniture.rs`（`compat-bridge-furniture` 除「链接检查」「试玩」以外的场景），进 `tools/ci/test.ps1` 的本机清单。验证：能编译。
- [x] 6.2 逐项对上；对不上的查 jar 的字节码定谁错，移植版错的记下来、不在这里改。验证：全部通过。提交。
- [x] 6.3 试玩视图 `bridge-play:furniture`、`bridge-play:seat`、`bridge-play:chest-screen`（D10）。验证：release 客户端 `--offscreen` 退出码 0，截图符合「试玩」。提交。

## 7. 收尾

- [x] 7.1 数字：方块实体每刻回调进一次 JVM、一次事件回调、一次吃完回调的时间，装家具 jar 前后进程的内存，记 `bench.md`，不设线。验证：`bench.md` 写明机器、命令、负载。
- [x] 7.2 主代理自查一次（场景和测试对照、通读改动找崩溃和坏存档、抽查 jar 字节码的数值），写 `review.md`；没做的记 `debt.md`。
- [x] 7.3 `demo/run.ps1` 的 16 个视图和自己的视图各跑一次，看截图。验证：全部退出码 0，画面没变。
- [x] 7.4 `git merge origin/main`；全量测试：推分支跑 CI，本机 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [x] 7.5 拿 `merge.lock`：再合一次 main，代码没有差别就归档、合回、推送、删分支、放锁；有差别放锁重跑 7.4。
- [x] 7.6 写收尾说明 `rust-mc-wt\demo\compat-bridge-3收尾说明.md`：视图怎么跑、数字、还缺什么、要用户定的事。
