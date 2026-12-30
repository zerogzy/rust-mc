# 任务

每组是一个功能：先写场景测试，再写实现和单元测试，单项测试通过后一起提交，再做下一组。审查记录写进本目录的 `review.md`，没照搬的写进 `debt.md`。编译一律经 `cargo-slot.ps1`，带 `CARGO_INCREMENTAL=0`。

## 1. 注册表和 enchant 命令

- [x] 1.1 写接口：`sim::enchantment`（`Enchantments`、`Enchantment`）、`Registrar::vanilla_enchantments`、`Commands::enchantments()`。验证：`cargo check -p sim` 通过。
- [x] 1.2 子代理写场景测试：「登记原版的附魔」四个和「enchant 命令」新加的两个，放 `mods/vanilla_extra/tests/scenario/enchantments.rs`（手写数据包，CI 上跑）和 `enchantments_jar.rs`（读官方 jar，加进 `tools/ci/test.ps1` 的本机清单）。验证：编译通过，因为没实现而失败。
- [x] 1.3 实现 D1、D2：解析和挑选挪到 `sim::enchantment`，开关接到 `Loot`，`vanilla_extra` 打开。验证：1.2 的测试通过；`commands_items` 的 `enchant_*` 照旧通过。
- [x] 1.4 提交前自查，跑 `cargo test -p sim`、`cargo test -p vanilla_extra`。验证：全部通过，`git diff` 里没有改弱的断言。
- [x] 1.5 源码对照（子代理，只读）：本组的改动对 design.md 列的源文件。验证：`review.md` 里有意见和处理。

## 2. 附魔书、提示框、战利品

- [x] 2.1 子代理写场景测试：「提示框里的附魔」「附魔书」「战利品里的附魔」「存在物品上 / 存了再读」。提示框和创造模式页的放 client 的单元层，其余放 `vanilla_extra`。验证：编译通过，因为没实现而失败。
- [x] 2.2 实现 D4、D5，`loot_rolls.tsv` 里缺带附魔的表就补导出。验证：2.1 的测试通过；`jar_loot_tables` 通过。
- [x] 2.3 提交前自查，跑 sim、client、vanilla_extra 的测试。验证：全部通过。
- [x] 2.4 源码对照（子代理，只读）。验证：`review.md` 里有意见和处理。

## 3. 同步给客户端

- [x] 3.1 先读「审查循环」的稳定性能审查必查项。子代理写场景测试：「同步给客户端」三个、「另一个客户端看得到」。验证：编译通过，因为没实现而失败。
- [x] 3.2 实现 D3，提示框和创造模式页改用收到的表。验证：3.1 的测试通过；对话框的测试照旧通过。
- [x] 3.3 提交前自查，跑 protocol、server、client 的测试。验证：全部通过。

## 4. 收尾

- [x] 4.1 端到端：物品栏里看锋利剑、诅咒剑、附魔书的提示框，创造模式材料页；单人（服务端自己一条线程）和专用服务器各一遍。先写下原版该显示什么再逐条对。验证：`review.md` 里有清单、截图路径和逐条结果。
- [x] 4.2 场景对照表，统一审查（功能、稳定性能两个子代理）。验证：没有要改实现的意见。
- [x] 4.3 合最新的 main，全量测试：CI 两个 job、本机 `tools/ci/test.ps1 -Local`。验证：同一个提交上全部通过。

## Workflow follow-up

- 归档，按 CLAUDE.md 的格式 `git merge --no-ff` 合回 main，推送，删分支，在留言板写上 main 的提交和物品还没有的附魔清单。
