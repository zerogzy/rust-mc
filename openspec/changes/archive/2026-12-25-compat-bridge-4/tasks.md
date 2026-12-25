# Tasks

例外和规矩照 `docs/冲刺.md`「2026-12-25 当天的做法」：不派审查子代理，全部做完主代理自查一次；全量测试过了自己归档、合回 main。标"需用户"的没有。原先写的"2026-12-25 22:00 到 2026-12-26 06:36 不往 main 合"规划会话 21:36 取消了，两半全量通过就合回。

场景测试由子代理写，只看 `specs/`、`design.md`、接口定义、测试模组源码和公共辅助，一个子代理一个文件，只写测试文件。每组开始前 `git fetch origin`，main 有新合并就 `git merge origin/main`。所有 cargo 命令前面加排队脚本 `pwsh -NoProfile -File C:\Users\12953\Desktop\rust-mc-wt\demo\plan\cargo-slot.ps1`，`-j` 到 8；跑客户端前拿 `e2e.lock`。

单项测试：`cargo test -p jvmbridge --lib --test scenario_compat_bridge_mobs`（渲染那组换成 `scenario_compat_bridge_mob_render`）；动了 `sim` 的组提交前加 `cargo test -p sim`，动了 `modapi`、`client` 的加 `cargo test -p modapi`、`cargo test -p client --bin client` 里相关的，动了接口的加 `cargo test -p waddles`。

砍线（砍了的记 `debt.md`，jar 都要装得上，调到没做的写警告）：

1. 先保第 1～4 组（类型、属性、AI、模型）。
2. 第 5 组里群系修改器最先砍：Codec 类链接得上，读 json 那一步不做，这份修改器不生效；规格 `compat-bridge-mob-spawn` 的「群系修改器」和 Waddles 的「生成」场景留到下一个变更。
3. 其次砍生成规则，再次砍繁殖的视图。

## 1. 提案

- [x] 1.1 提案四件套，`openspec validate compat-bridge-4 --strict` 通过，提交

## 2. 引擎接口加的几处

- [x] 2.1 `sim`：`Goal::CustomWith { name, arg, new }`、`ai::build_goal` 公开；`WalkTarget` 给种类和读方块、亮度；`SpawnCtx` 给种类、位置和读方块、亮度。原有调用和行为不变。`cargo test -p sim` 里相关的测试过，提交
- [x] 2.2 `modapi`、`client`：`register_layer_definition` 收闭包，`EntityRenderContent::layer` 跟着改。`cargo test -p modapi`、`cargo test -p waddles` 过，提交

## 3. Java 类和注册

- [x] 3.1 Java 同名类补到 Waddles 的链接检查只剩要 Rust 配合的本地方法：实体父类链、属性、Goal 一族（只记参数）、模型一族（真数据）、渲染器和渲染状态、刷怪蛋、物品页、生成、NeoForge 的几个事件、第三方库的桩（guava、slf4j、注解）、小 Codec。javac 通过，提交
- [x] 3.2 测试模组 `testmod/rmc_test_mobs`（design.md D9）和公共辅助里放生物、走几刻、读日志的函数，提交
- [x] 3.3 注册（D2）：`Commit` 造原型、取属性、问一遍，`Native.registerMob`，Rust `src/mob.rs` 拼 `EntityTypeBuilder`；刷怪蛋、物品页、声音。场景测试（子代理）：规格 `compat-bridge-mobs` 的「生物类型和属性」「原版的 Goal 对到引擎的」「注册时问一遍的东西」，`compat-bridge-mob-spawn` 的「刷怪蛋和物品页」「声音」。单项测试过，提交

## 4. AI 和副本

- [x] 4.1 副本（D3）：`JavaMob` 字段、建和清、进 Java 前填值、存档读写、`SynchedEntityData`
- [x] 4.2 Goal（D4）：包着引擎那条的壳、直接继承 `Goal` 的、导航和看、跳
- [x] 4.3 每刻回调（D5）：`aiStep`、`getWalkTargetValue`、`shouldDropLoot`；出错（D8）
- [x] 4.4 场景测试（子代理）：规格 `compat-bridge-mobs` 其余的需求。变异检查：去掉"进 Java 前填值"、去掉 `super` 回引擎、去掉出错只写一次，各自有测试失败。单项测试、`cargo test -p sim` 过，提交（4.1～4.3 各自能编过就各自提交）

## 5. 模型和渲染

- [x] 5.1 层（D6）：发 `RegisterLayerDefinitions`，摊成数组，Rust 重建登记
- [x] 5.2 渲染器（D6）：`JavaRenderer`、每帧一次进 JVM、贴图声明
- [x] 5.3 场景测试（子代理）：规格 `compat-bridge-mob-render`。单项测试过，提交

## 6. 生成（可砍）

- [x] 6.1 生成规则（D7），场景测试「生成规则」，提交
- [x] 6.2 群系修改器（D7）：小 Codec 读 json、`modify`、`addSpawn`，场景测试「群系修改器」，提交

## 7. Waddles

- [x] 7.1 链接检查清零，Waddles 加进 `pilot_jars_link`；剩下的写进 `debt.md`
- [x] 7.2 `tests/jar_compat_bridge_waddles.rs`（规格 `compat-bridge-waddles` 前两个需求），加进 `tools/ci/test.ps1` 本机清单，找不到 jar 失败。和移植版不一致的地方：桥的问题改桥；移植版和 jar 不一致的改移植版（单独提交，带「引入：」），列进收尾说明
- [x] 7.3 试玩视图 `bridge-play:penguin-egg|tempt|hit|breed`（`client/src/bridge_penguin.rs`），拿 `e2e.lock` 跑、看截图；现有四个企鹅视图只装 jar 再各跑一遍、看截图
- [x] 7.4 提交

## 8. 收尾

- [x] 8.1 数字（只记不设线，release，钉 P 核）：一只走桥企鹅每刻进 JVM 几次、多久；20 只时一刻多花多少；每帧算动画多久；装 jar 前后进程内存；和移植版并排。记 `bench.md`
- [x] 8.2 自查一次，记 `review.md`；欠的记 `debt.md`；踩坑记 `docs/lessons.md`（单独提交）
- [x] 8.3 `git merge origin/main`，全量两半在同一个提交上过：推分支等 CI；本机 `tools/ci/test.ps1 -Local`
- [x] 8.4 拿 `merge.lock`，归档，`git merge --no-ff -F` 合回 main、推、核对三件事、删分支和 worktree
- [x] 8.5 写 `rust-mc-wt\demo\compat-bridge-4收尾说明.md`
