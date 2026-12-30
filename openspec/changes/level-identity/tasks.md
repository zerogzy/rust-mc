# 任务

每组是一个功能：先写场景测试，再写实现和单元测试，单项测试通过后一起提交，接着做下一组。审查记录写进本目录的 `review.md`。没有标"需用户"的任务。

改 `level.rs`、`mob/mod.rs`、`step.rs`、`tick.rs` 之前先在留言板说一声。

## 1. 维度类型和世界的身份

- [x] 1.1 写接口：`DimensionType` 的全部字段、`from_json`（`todo!()`）、`levelgen` 的 `IntProvider` 公开的读法、`Level::dimension`、`Level::kind`。`DimensionType` 不再是 `Copy`，把用到复制的地方改掉。验证：`cargo check --workspace --tests` 通过。
- [x] 1.2 派子代理按 `specs/levels` 前两条需求写场景测试：读 JSON 的放 `crates/world/tests/scenario/levels.rs`（官方 jar 用 `assets::find_jar` 或同等办法，找不到就失败）；新建、重开、`login` 的放 `crates/server` 或 `crates/client` 已有存档场景的那一层，文件名 `levels`。验证：能编译，读 JSON 的因为没有实现而失败。
- [x] 1.3 实现 `from_json` 和单元测试（每个可缺省字段的默认值、每条校验），`Prepared::restore` 设 `kind`，`login`、`respawn` 的包用世界自己的维度（`play::login` 和 `spawn_info` 合用一份，单元测试守着 `login`）。验证：1.2 的场景通过；`cargo test -p world`、`-p server` 通过。
- [x] 1.4 提交前自查。验证：每个场景有测试，`git diff` 的测试文件里没有删掉的断言。
- [x] 1.5 源码对照：派只读子代理对照 `DimensionType.java`、`CardinalLighting.java`、`IntProviders.java`。验证：`review.md` 有这一组的意见和处理。

## 2. 编号

- [x] 2.1 写接口：`sim::ids::Ids`，`Mobs::share_ids`、`Drops::share_ids`、`Level::share_ids`。验证：`cargo check --workspace --tests` 通过。
- [x] 2.2 派子代理写「几个世界的实体不重号」的场景测试：生物、展示框放 `crates/sim/tests/scenario/levels.rs`，掉落物放 `crates/game` 的场景或 `crates/client` 已有掉落物场景的那一层。验证：能编译，因为没有实现而失败。
- [x] 2.3 实现和单元测试。验证：2.2 的场景通过；`cargo test -p sim`、`-p game` 通过。
- [x] 2.4 提交前自查，按稳定性能审查必查项过一遍（自然生成是热路径）。验证：同 1.4。
- [ ] 2.5 用 `bench_hooks` 量挖方块、自然生成、随机刻，和本变更开始时的 main 比，按 `docs/review-and-testing.md`「性能怎么判定」跑。验证：`bench.md` 有两边的提交号和数字，差别在布局波动（4%）以内，超过的查明原因。

## 3. 挂在服务器上的数据和维度接口

- [x] 3.1 先读 `docs/review-and-testing.md` 的稳定性能审查必查项（动存档）。写接口：`Shared`、`Level::pass_shared`、`Holder::Server`、各上下文的 `server_data` 和 `dimension()`、`WorldData::server_data`。先找出断言了旧形状的测试（写全字段的 `hooks::World`），同一组里补 `..Default::default()`，不改断言。验证：`cargo check --workspace --tests` 通过。
- [x] 3.2 派子代理按 `specs/mod-server-data` 的第 1、2、4 条需求写场景测试：不用存档的放 `crates/sim/tests/scenario/mod_server_data.rs`，存档和加载、保存、卸载的放 `crates/client/src/scenario_mod_attachments.rs` 旁边，新文件 `scenario_mod_server_data.rs`。验证：能编译，因为没有实现而失败。
- [x] 3.3 实现和单元测试。验证：3.2 的场景通过；`cargo test -p sim`、`-p server`、`-p modapi`、`-p incontrol` 通过。
- [x] 3.4 提交前自查，按稳定性能审查必查项过一遍。验证：同 1.4；没有这个字段的存档能打开，有单元测试。

## 4. 三个模组搬过去

- [x] 4.1 派子代理写「共用的模组数据在服务器上」的场景测试：各放 `mods/<模组>/tests/scenario/` 或模组已有的场景文件。验证：能编译，因为数据还在世界上而失败。
- [x] 4.2 改精妙背包和 FTB Essentials。测试辅助里直接读世界附件的地方（`sophisticatedbackpacks/src/testkit.rs`、`ftbessentials/tests/scenario/` 的 `console.rs`、`essentials.rs`、`kits.rs`，`crates/client/src/scenario_mod_gaps.rs`）换成读服务器的，断言不变。验证：4.1 对应的场景通过；这两个包的测试通过。
- [x] 4.3 改方块电脑（design.md D5）。验证：4.1 对应的场景通过；`cargo test -p cc_system_devices` 通过。
- [x] 4.4 提交前自查。验证：同 1.4；`git grep 'Holder::Level'` 剩下的每一处都是属于那个世界的数据。

## 5. 收尾

- [ ] 5.1 统一审查：功能、稳定性能各一个只读子代理，改动从提案提交算起。验证：本轮没有采纳的意见，或采纳的都不改实现。
- [ ] 5.2 合最新的 main，全量测试（CI 两个 job、本机那一半）。验证：全部通过。
- [ ] 5.3 端到端：release 客户端单人默认选项，新建世界，放背包、往里放东西、`/setwarp`、开一台电脑，退出重进；专用服务器同样走一遍。验证：`review.md` 列出每张截图和核对的点，重进后背包的东西、传送点都在。
- [ ] 5.4 归档，合回 main，在留言板报提交号，合并说明写明旧存档的背包内容、传送点、工具包读不回来，旧背包会串、可能崩（proposal.md）。验证：`openspec validate --strict` 通过，main 上有合并提交。
