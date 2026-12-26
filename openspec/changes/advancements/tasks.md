## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate advancements --strict` 通过，提交。

## 2. 进度文件和命令（sim）

- [ ] 2.1 `commands/advancement/`：读文件、校验、树；58 种触发器的写法；载入时算出有谁在听。
- [ ] 2.2 玩家的进度：给、收、存档、重载；奖励；聊天栏。
- [ ] 2.3 `cmd/advancement.rs`；选择器和玩家谓词的进度条件；从 `UNDONE` 里删掉。
- [ ] 2.4 场景测试（子代理）：「读进度文件」「完成时」「进度的存档」「advancement 命令」「按进度选玩家」；改断言了旧行为的测试。验证：`cargo test -p sim --test scenario_advancements`。

## 3. 触发（sim、game）

- [ ] 3.1 `Level::notes` 队列；引擎自己比的几种：物品栏、走进方块、效果、每刻、位置。
- [ ] 3.2 各处动作记一条：点方块、放方块、吃、桶、耐久、合成、打伤打死、摸生物、繁殖、驯服、睡觉、骑、摔、开战利品箱、学会配方。
- [ ] 3.3 场景测试（子代理）：「进度的条件」，走玩家真实的动作。验证：`cargo test -p game --test scenario_advancement_triggers`。

## 4. 官方 jar 和画面

- [ ] 4.1 `jar_` 测试：官方 jar 的 1866 份进度全部读得出来；量载入和物品栏变化最坏一刻的时间。加进 `tools/ci/test.ps1` 本机清单。
- [ ] 4.2 右上角的提示（`gui/toasts.rs`）；测试数据包 `rmc_demo` 加一个进度，`commands:show` 跑一次看截图。

## 5. 收尾

- [ ] 5.1 自查一次，写 `review.md`、`debt.md`；Factory Mechanics 的缺口清单重新生成。验证：`cargo test -p sim -p modtest -p game`、`-p client`。
- [ ] 5.2 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 5.3 拿 `merge.lock`，归档，合回 main，推送，删分支；留言板和收尾说明。
