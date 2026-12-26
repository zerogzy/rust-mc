# 任务

照 `docs/冲刺.md`「续期」的做法和 `第六波范围.md`「规矩」。cargo 经排队脚本。

## 1. 文字和命令树

- [ ] 1.1 `protocol`：`Component::Styled`，协议版本 4（D3）。验证：「颜色能编码」通过，`protocol` 全部测试通过。
- [ ] 1.2 `sim`：`commands/share.rs`，`Commands::share`、`CommandDispatcher::share`、`ClientTree`（D4、D5）。验证：单元测试：每条命令发出去再建回来，补全和引擎自己的一样（要问服务端的除外）。

## 2. 服务端

- [ ] 2.1 `game`：`run_line`、`command_tree`、`completions`（D2、D4）。验证：`game` 全部测试通过，不改断言。
- [ ] 2.2 `server`：`chat.rs`、`sync/commands.rs`，`Server` 收发（D1、D4、D6）。验证：`server` 的场景测试。
- [ ] 2.3 专用服务器改用同一份，发命令树、回答补全（D4）。验证：`dedicated_server`、`commands_admin` 全部通过，不改断言。

## 3. 客户端

- [ ] 3.1 `replica/{chat,commands}.rs`、`component.rs`，`Controller::say`、`pump`、`ask`，聊天栏和标题改读副本（D1、D5、D7）。验证：现有的聊天栏、模组指令、原版命令场景测试通过，只改取数的地方，不改断言。
- [ ] 3.2 守护测试（D7）。验证：故意加一处直接调，测试失败。

## 4. 场景测试和收尾

- [ ] 4.1 场景测试由子代理按规格写：`server` 一个文件、`client` 一个文件。
- [ ] 4.2 自查，写 `review.md`（场景对照、变异检查）、`debt.md`。
- [ ] 4.3 端到端：`commands:show`、`commands:spectate`、`ui` 截图对照，另走真实输入打开聊天栏、补全、发命令，看图。
- [ ] 4.4 合 main，CI 和本机全量在同一个提交上通过。
- [ ] 4.5 拿 `merge.lock`，归档，合回，推送，删分支；写收尾说明，留言。
