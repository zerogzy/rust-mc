# Tasks

每组是一个功能：先写场景测试，再写实现和单元测试，单项测试通过后一起提交，接着做下一组。审查记录写进本目录的 `review.md`；标「需用户」的先经用户同意。冲刺期间不派审查子代理，第 7 组的统一审查由主代理自查代替，在 `review.md` 里写明；冲刺以外照 `docs/review-and-testing.md` 派。

开工的前提：`parallel-tick` 已经合回 main（`dedicated.rs`、`step.rs` 改的是同一处）；现在客户端多走一遍每刻事件的 bug 已经在 `fix/` 分支上修掉。

第 1～4 组的场景测试是主代理和实现一起写的，没有派子代理，也没有先看它们因为没有实现而失败；补救是在自查（1.5、2.5、3.4、4.4）里各做一遍变异检查。第 5 组也是主代理自己写的，先看它们因为没有实现而失败，再写实现，自查（5.5）里照样做变异检查。

场景测试都不读本机的模组 jar，测试模组在 `crates/jvmbridge/testmod/` 里现编。

## 1. 线程的身份

- [x] 1.1 写接口：`Role`、说明身份的函数，Java 的 `MinecraftServer.isSameThread`、`getRunningThread`，`Minecraft`、`RenderSystem`、`EffectiveSide` 的空壳。验证：`cargo check -p jvmbridge` 通过。
- [x] 1.2 派子代理写场景测试：`compat-bridge-threads / 在哪条线程上` 两个场景、`compat-bridge-events / 每刻和延后执行` 里线程组的部分。放 `crates/jvmbridge/tests/scenario_compat_bridge_threads.rs`（单独成一个程序：装的测试模组是 `rmc_test_threads`），照 `scenario_compat_bridge_players.rs` 的 `both`、`in_child`。验证：能编译，因为没有实现而失败。
- [x] 1.3 实现 D1；`follows` 并进 `Role::Client`，先 `grep` 出断言了「线程组是 SERVER」的测试一起改。验证：1.2 的测试和 `scenario_compat_bridge_players` 全部通过。
- [x] 1.4 客户端线程在第一次进 Java 之前说明身份。派子代理写 `compat-bridge-players / 同一个进程里跟着服务端的客户端 / 真的单人世界` 的测试视图。验证：`--offscreen` 跑出来 40 刻是 40 次。
- [x] 1.5 提交前自查：场景都有测试，没有改弱断言。验证：问题已改掉。

## 2. 任务队列

- [x] 2.1 先读「审查循环」的稳定性能审查必查项。写接口：Java 的 `BlockableEventLoop`、`ReentrantBlockableEventLoop`、`TickTask`，引擎的 `Game::run_mod_tasks`，叫醒的登记。验证：`cargo check --workspace` 通过。
- [x] 2.2 派子代理写场景测试：`服务端的任务队列` 四个、`来不及时任务往后放`、`服务器停了以后交任务`、`任务里读写世界` 两个、`客户端的任务队列` 两个。先后、执行、停了以后、叫醒在 jvmbridge 测；等下一刻、暂停在 `crates/server/tests/scenario/compat_bridge_threads.rs` 用真的主循环测，排任务的是走同一个 `Hooks::tasks` 的 Rust 队列，不启动 JVM。「放一块石头」里给记下的玩家加速度的那一半要按编号改玩家，在 3.2 写。验证：能编译，因为没有实现而失败。
- [x] 2.3 实现 Java 一侧的队列，逐个方法照 26.3 的 `BlockableEventLoop`、`MinecraftServer`。验证：jvmbridge 的「当场和排队」「别的线程交来的」通过。
- [x] 2.4 实现 `Frame::Level` 和 `run_mod_tasks`，接进 `integrated.rs`、`dedicated.rs`、客户端每帧开头。验证：2.2 的测试全部通过；没有模组时不进 JVM（`UPCALLS` 不变的单元测试）。
- [x] 2.5 自查，并在提交后派只读子代理对照源码（`BlockableEventLoop`、`ReentrantBlockableEventLoop`、`MinecraftServer`、`TickTask`）。验证：`review.md` 里有对照意见和处理。

## 3. 改不在处理的玩家

- [x] 3.1 写接口：`Cmd::To`、`Riders::seen`，本地方法收编号。验证：`cargo check --workspace` 通过。
- [x] 3.2 派子代理写场景测试：`compat-bridge-players` 新加的两条需求，三个场景，放 `scenario_compat_bridge_players.rs`；补上 `compat-bridge-threads / 任务里读写世界 / 放一块石头` 里给记下的玩家加速度效果的那一半。验证：能编译，因为没有实现而失败。
- [x] 3.3 实现 D5。验证：`scenario_compat_bridge_players`、`scenario_compat_bridge_events` 全部通过。
- [x] 3.4 自查。验证：问题已改掉。

## 4. 别的线程读写世界，后台线程池

- [x] 4.1 派子代理写场景测试：`别的线程读写世界` 三个、`别的线程大片地读`、`互相等住要说出来`、`后台线程池` 两个（「占满了」也放 jvmbridge：要装测试模组，用真的单人服务端；世界是超平坦，原版地形要本机的官方 jar，新的列一样由引擎的后台线程编）。验证：能编译，因为没有实现而失败。
- [x] 4.2 实现 D4：先一格一等，通过前三个场景，再加区段副本。验证：「找矿」通过，`review.md` 里记下加副本前后的耗时。
- [x] 4.3 实现 D8 和 D9 里看着的线程。验证：本组场景全部通过。
- [x] 4.4 自查。验证：问题已改掉。

## 5. 每刻事件、启动阶段、网络线程

- [x] 5.1 拿 26.3 的 FML 对一次 `DeferredWorkQueue`、`EffectiveSide`。验证：`review.md` 里写明版本和有没有出入；有出入先单独提交规格修改。
- [x] 5.2 派子代理写场景测试：`compat-bridge-events` 新加的三个场景、`compat-bridge-payloads` 新加的两个。验证：能编译，因为没有实现而失败。
- [x] 5.3 引擎加四个事件点，桥接上，去掉 `Events.tick()` 里一口气发六个的写法。验证：`compat-bridge-events` 的每刻场景通过，`cargo test -p game` 通过。
- [x] 5.4 启动阶段的 `enqueueWork` 排队，`executesOn(NETWORK)` 走网络线程。验证：`compat-bridge-events`、`compat-bridge-payloads` 的全部场景通过。
- [x] 5.5 自查，提交后派只读子代理对照 `PayloadRegistrar`、`MainThreadPayloadHandler`、`IPayloadContext`、`MinecraftServer.tickServer`、`tickChildren`。验证：`review.md` 里有对照意见和处理。

## 6. 两把锁，量代价

- [x] 6.1 先读稳定性能审查必查项。逐个列出 `rmc.bridge` 的静态表和 jvmbridge 的静态量，标明哪边碰，写进 `review.md`。验证：没有标成「不清楚」的。
6.2、6.3 推迟：一把锁的代价量过，很小（`bench.md`、design.md D9）。规格「两条线程不互相挡」靠这两项，留不留要用户定，定之前不勾也不删。

- [ ] 6.2 派子代理写场景测试：`两条线程不互相挡` 两个场景，加一个两条线程同时进出 20 秒的压力测试。验证：两个场景因为只有一把锁而失败。
- [ ] 6.3 实现 D9 的两把锁：先把「现在」的那些分成各边一份（玩家对象、菜单、方块实体的缓存），两边都碰的表换成并发的，生物每只一把锁，最后分锁。验证：6.2 和全部 `scenario_compat_bridge*` 通过。单独提交，能整组回退。
- [ ] 6.4 按模组统计一刻里在 Java 花的时间；跑一个 5000 个走桥方块实体的场景。验证：`bench.md` 里有改前改后的一刻耗时、一次事件回调的耗时，和 D10 的推算对比。

## 7. 收尾

- [ ] 7.1 端到端测试：单人默认选项和专用服务器各跑一遍装了测试模组的世界，读日志核对次数、线程名。验证：两种都符合规格，写明看了哪些。
- [ ] 7.2 统一审查（功能、稳定性能），改动从提案提交算起。验证：没有采纳的要改实现的意见。
- [ ] 7.3 merge 最新的 main，跑全量测试，两半都过。验证：同一个提交上 CI 和本机都是绿的。
- [ ] 7.4 用真 jar 核对：`rust-mc-wt\jars` 里的 17 个 26.3 的 jar 装上开一次世界。验证：和改之前相比没有新的错误日志，`ls_spooky_foods` 的延后任务按时执行。
- [ ] 7.5 欠账写进 `debt.md`，报告，归档，合回 main。验证：main 的 CI 是绿的。
