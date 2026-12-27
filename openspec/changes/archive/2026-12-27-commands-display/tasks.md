## 1. 血条和秒表

- [x] 1.1 血条的状态、存读、`/bossbar`、`execute store … bossbar`
- [x] 1.2 秒表的状态、存读、`/stopwatch`、`execute if|unless stopwatch`
- [x] 1.3 画血条；场景测试（子代理写）：`crates/game/tests/scenario/commands_bossbar.rs`；跑 `cargo test -p sim -p game`；提交

## 2. 路标

- [x] 2.1 谁在发信号、图标、存读、`/waypoint`
- [x] 2.2 画定位栏；场景测试（子代理写）：`crates/game/tests/scenario/commands_waypoint.rs`；提交

## 3. 对话框

- [x] 3.1 解析、数据包和 jar 的来源、标签、`/dialog`
- [x] 3.2 界面：五种类型、正文、输入、动作、`after_action`；暂停界面和 G 键的入口
- [x] 3.3 场景测试（子代理写）：`crates/game/tests/scenario/commands_dialog.rs` 和 client 的 `scenario_dialog`；跑 `cargo test -p sim -p game -p client`；提交

## 4. 后处理效果

- [x] 4.1 列表、存读、`/posteffect`；从 `UNDONE` 删掉五个名字，`chat_commands` 里拿它们当例子的测试换例子
- [x] 4.2 `gfx` 的 `PostChain` 和七种着色器，内置光影、光影包两条路都接上；场景测试（子代理写）：`crates/game/tests/scenario/commands_posteffect.rs`、`gfx` 的单元测试；提交

## 5. 画面

- [x] 5.1 视图 `commands:display`、`commands:dialog`、`commands:posteffect` 走真实输入，各跑一次看截图

## 6. 收尾

- [x] 6.1 自查一次写 `review.md`（场景对照、对源码、变异检查）；没做的写 `debt.md`
- [x] 6.2 在自己分支上归档，在留言板报名下一列

归档以后的事（成批合回，`docs/冲刺.md` 续期第 11 条）：轮到时合 main，CI 和本机两半在那一列最上层的提交上跑，过了再合回、推送、删分支；结果写在合并提交的说明里。
