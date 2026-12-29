# Tasks

照冲刺的做法：不派审查子代理，对照结果写进 `review.md`。每组先写场景测试再写实现，单项测试过了一起提交。

## 1. 账号从命令行来

- [x] 1.1 `account::User` 代替 `Login`；client 的 `user.rs` 挑出账号参数；开单人世界、联机、对局域网开放、皮肤都改用它；去掉账号按钮、账号页和 `account.json`。接口形状变了，断言旧形状的测试（`account_login`、`launcher_account`、`scenario_account_screen`、`scenario_game_directory`、账号服务器的 `account_client`）同一组改。
- [x] 1.2 场景测试：`account` 的 `launcher_account`，`client` 的 `scenario_launch_account`，覆盖两份规格的全部场景。标题画面的样子另在 3.2 看截图。验证：`cargo test -p account -p account_server`，`cargo test -p client`。
- [x] 1.3 账号试玩视图去掉登录的几个，皮肤的几个改成用传来的账号。
- [x] 1.4 README、`docs/总纲/计划.md` 和注释里写游戏内登录、`account.json` 的地方跟着改。
- [x] 1.5 对照原版 `Main`、`User`、`Minecraft.getGameProfile`、`authenticateServer` 逐个分支看一遍，记进 `review.md`。

- [x] 1.6 名字可以有中文（design.md D5）：`protocol`、命令读名字的地方、账号服务器的默认规则和网页文字。场景测试在 `protocol_session`、`scenario_launch_account`、账号服务器的 `players.rs`；总验收的 `account` 一轮里一个人叫小明。验证：`protocol`、`account_server`、`sim`、`game`、`client`、`server` 的测试。

## 2. 总验收加一轮账号

- [x] 2.1 `net_acceptance account`：专用服务器带着账号服务器，用参数起真的客户端，核对名字和 UUID、令牌失效的和没有账号的进不来。验证：release 跑这一轮，不对的 0 处。

## 3. 收尾

- [x] 3.1 变异检查：账号参数不从剩下的里拿走、对局域网开放不带验证、`joiner` 不带令牌，各改坏一处，守着的测试要败。
- [x] 3.2 端到端：release 客户端标题画面截图（离线、有账号各一张），右上角没有按钮；`account:skin`、`account:bag` 看皮肤；`net_acceptance` 全部走一遍。自己看图。
- [x] 3.3 合进最新的 main，全量测试：CI 那一半和本机那一半，在同一个提交上。
- [x] 3.4 参数的最后约定贴留言板；`review.md`；归档，合回 main。
