# Tasks

每组是一个功能，组内先写场景测试、再写实现和单元测试，单项测试通过后一起提交，接着做下一组；审查记录写进本变更目录的 `review.md`；标"需用户"的任务要先经用户同意或由用户完成（本变更没有这样的任务）。

本变更在三天冲刺里做，例外和规矩照 `docs/冲刺.md`「临时例外」「几个会话同时做时的规矩」「第二波」，和本文件对不上时以它为准：不派审查子代理，不排源码对照和逐组跑分，任务做完主代理自查一次；全量测试和端到端过了不等用户确认，直接归档合回 main。最晚合回 2026-12-25 10:00。

分工：标 **[帮手]** 的组由帮手会话在 `change/compat-bridge-java`（`rust-mc-wt\bridge-java`）做，其余由主会话在 `change/compat-bridge`（`rust-mc-wt\bridge`）做。边界照 design.md D4：帮手只写 `crates/jvmbridge/java/net/**` 和链接检查工具。帮手每做完一个能编译的阶段就提交，主会话随时可以把它的分支 merge 进来，不等全做完。

砍线（按顺序，砍了的记 `debt.md` 和收尾说明）：

1. 12-25 04:00 第 8 组（其余六个 jar）还没开始：只跑一遍链接检查、把缺的记进 `debt.md`，不补。
2. 12-25 05:00 窗户的"放置和右键一致"还有对不上的：对不上的方块类逐个列进 `debt.md`，场景的测试照样留着、不改弱，这一条没过就不合回，报告用户。
3. 12-25 06:00 `bridge-play:path` 还没做：只做 `bridge-play:trapdoor`，小径的试玩记 `debt.md`。

第 1～5 组和活板门、小径不砍。

场景测试由子代理写（只看 `specs/`、`design.md`、接口定义、测试模组源码和公共测试辅助），一个子代理只写一个文件或一个需求。测试注释按「能力 / 需求 / 场景名」写。单项测试的命令：`cargo test -p jvmbridge --lib --test scenario_compat_bridge`；动了 `sim`、`world` 的组，提交前加 `cargo test -p sim`、`cargo test -p world`。cargo 用 PowerShell 跑，`e2e.lock` 是 `跑分` 时不编译。

## 1. 骨架：crate、build.rs、找 Java、启动 JVM

- [x] 1.1 新 crate `crates/jvmbridge`：`Native.java` 照 design.md D5 原样写，`Loader.java`；Rust 的接口定义（`load`、`Options`、`upcalls`、`started`）。验证：`cargo check -p jvmbridge` 通过。
- [x] 1.2 `build.rs`：找 JDK 25、编 `java/` 嵌进程序、编测试模组的 jar。验证：有 JDK 时 `cargo build -p jvmbridge` 后嵌进去的 zip 里有 `rmc/bridge/Native.class`；`RMC_JAVA_HOME` 指到不存在的目录、`JAVA_HOME` 是 17 时照样编过，有 `cargo:warning`。
- [x] 1.3 派子代理写「哪些 jar 走兼容桥」「Java 运行时和 JVM 参数」两个需求的场景测试（`scenario_compat_bridge.rs`，集成层，要不同装法的用子进程）。验证：能编译，因为没实现而失败。
- [x] 1.4 实现挑 jar、找 Java、启动 JVM、`Loader.bytes`、`log`；单元测试：版本号解析、Mixin 判断、常量池里找 `@Mod`。验证：「Java 运行时和 JVM 参数」三个场景、「哪些 jar 走兼容桥」里不要注册的三个场景（有移植版、Mixin、没有要跑的）通过；其余两个在第 2 组通过。
- [x] 1.5 CI 的 `test` job 装 Java 25；`run/java-home.txt`、`run/jre/` 进 `.gitignore`。提交前自查。验证：推分支后 CI 的两个 job 都编过。

## 2. 注册和形状

- [x] 2.1 `Ids`、`VanillaDef`、`ModLoading`、`Commit`；`Registrar::mod_id`、`BlockProps::engine_class`、每个状态的发光；`modlist::start_with`；`client::hooks::load` 和 `--no-java`。帮手的类还没到时先用自己分支上临时的最小版本，不提交。验证：`cargo check --workspace --all-targets` 通过。
- [x] 2.2 测试模组 `crates/jvmbridge/testmod/`：规格里点名的方块 `plain`、`lamp`、`column`、`timer`、`carved`、`trap`、`trap_iron`、`trap_counted`、`slab`、`broken`，物品 `tool`，分页 `tab`；第二个会抛异常的模组。验证：`build.rs` 编出两个 jar。
- [x] 2.3 派子代理写「Java 模组注册内容」「形状在注册时算好」的场景测试。验证：能编译，因为没实现而失败。
- [x] 2.4 实现，单元测试：状态顺序的换算（默认值排第一）、形状去重。验证：第 1、2 组的场景全部通过；`cargo test -p sim`、`cargo test -p world`、`cargo test -p modlist` 通过。
- [x] 2.5 提交前自查，提交。

## 3. 行为回调和出错处理（涉及 `unsafe` 和每刻的路径）

- [x] 3.1 先读 `docs/review-and-testing.md`「审查循环」的稳定性能审查必查项；定下 `Callbacks.java` 的签名和上下文栈。
- [x] 3.2 派子代理写「方块行为回调到 Java」「回调出错不影响游戏」的场景测试。验证：能编译，因为没实现而失败。
- [x] 3.3 实现 `JavaBlock`（`BlockBehaviour`）、`Native` 的世界和玩家方法、右键里手的磨损和增减。单元测试：上下文栈嵌套、栈空时报错。验证：第 3 组的场景通过。
- [x] 3.4 提交前自查：逐条过稳定性能必查项（panic 不穿过 JVM、局部引用不泄漏、没重写的不进 JVM）。提交。

## 4. 原版类的行为和 super

- [x] 4.1 `BlockBehaviour::overrides`、各派发点的判断、"跳过一次重写"、`door_set`。验证：`cargo test -p sim` 通过，现有断言没改。
- [x] 4.2 派子代理写「继承原版方块类」的场景测试。验证：能编译，因为没实现而失败。
- [x] 4.3 实现 `superXxx` 和 `Ids.vanillaShape`。验证：`scenario_compat_bridge` 全部通过。
- [x] 4.4 提交前自查，提交。

## 5. [帮手] 同名类和链接检查工具

- [x] 5.1 纯数据的类：`BlockPos`、`Vec3i`、`Vec3`、`Direction`、`Rotation`、`Mirror`、`Identifier`、`ResourceKey`、`Component` 一族、`DyeColor`、`MapColor`、`SoundType`、`SoundEvents`、属性一族、`VoxelShape`、`Shapes`，照 26.3 源码。验证：`javac` 编过；形状的合并和相减有自测。
- [x] 5.2 链接检查工具：读 jar 的常量池对照编出来的类，重写的原版方法对照 `reference/原版源码-26.3` 的方法表；缺的逐条列出、非 0 退出。验证：规格「链接检查 / 缺了会报」的测试通过。
- [x] 5.3 照 design.md D6 写 `Block`、`BlockBehaviour`、`StateDefinition`、`BlockState`、`Level`、`Player`、`ItemStack`、`Item`、`CreativeModeTab`、`DeferredRegister` 一族和原版方块类的壳。验证：对窗户、活板门、小径三个 jar 跑链接检查退出码 0。
- [x] 5.4 其余六个 Macaw jar 引用到的类和成员。验证：链接检查的输出，补不了的列给主会话。

## 6. 窗户原 jar 对照

- [x] 6.1 merge 帮手分支。验证：`cargo test -p jvmbridge` 通过。
- [x] 6.2 派子代理写「窗户原 jar 和移植版一致」「活板门和小径直接能用」前四个场景、「链接检查 / 试点 jar 不缺」的测试（`crates/jvmbridge/tests/jar_compat_bridge.rs`），进 `tools/ci/test.ps1` 的本机清单。验证：能编译运行。
- [x] 6.3 逐项对上；对不上的先查 jar 的字节码，是桥错改桥，是移植版错记 `review.md` 和 `debt.md`。验证：窗户的三个场景通过。
- [x] 6.4 提交前自查，提交。

## 7. 活板门和小径

- [x] 7.1 两个 jar 复制到本 worktree 的 `run/mods/`。验证：`jar_compat_bridge` 全部通过。
- [x] 7.2 测试视图 `bridge:show`、`bridge-play:trapdoor`、`bridge-play:path`（新文件 `crates/client/src/bridge_play.rs`）。验证：release 客户端 `--offscreen` 跑三个视图退出码 0，截图符合规格「画面和试玩」。
- [x] 7.3 提交前自查，提交。

## 8. 其余 Macaw jar

- [x] 8.1 楼梯、屋顶、栅栏、灯、门、桥各装一次：能不能装上、注册了多少、放和右键有没有报错。验证：结果逐个写进 `debt.md`（跑起来的写还缺什么，跑不起来的写缺哪些）。
- [x] 8.2 照"改得少、跑起来多"的顺序补。验证：补好的 jar 在 `jar_compat_bridge` 里有一条装得上、方块数对得上的测试。

## 9. 收尾

- [x] 9.1 场景对照表写进 `review.md` 开头；端到端的场景已在 7.2 做。
- [x] 9.2 主代理自查一次（`docs/冲刺.md`「临时例外」第 2 条的三样），记 `review.md`，查出的返工。
- [x] 9.3 （`bench_hooks` 过；客户端跑了但数字不能用、内存峰值没量准，记进 `debt.md`）内存和性能：装和不装 Java 模组时进程的私有提交、JVM 启动多花的时间；`bench_hooks` 四项、客户端 `--bench` 和 main 对照一次。验证：`bench.md` 里有数字，没有比 main 慢到 1.5 倍的。
- [x] 9.4 拿 `merge.lock`；帮手分支 `git merge --no-ff` 进来；`git fetch origin`、`git merge origin/main`；全量测试：推分支跑 CI，本机 `pwsh tools/ci/test.ps1 -Local`。验证：两半在同一个提交上通过。
- [ ] 9.5 （没做：用户 2026-12-25 定的，全部合完后在 main 上统一跑，见 `debt.md`）端到端：本机 `cargo build --release --workspace`，跑 7.2 的三个视图和展示清单 `rust-mc-wt\demo\run.ps1 -Root <本 worktree> -Who compat-bridge`，截图逐张看。验证：全部退出码 0，截图符合规格。
- [x] 9.6 归档、合回 main、推送、删两个分支、放开 `merge.lock`，写收尾说明（含要用户定的事、砍掉的、用户主工作区要放 `run/java-home.txt`）。
