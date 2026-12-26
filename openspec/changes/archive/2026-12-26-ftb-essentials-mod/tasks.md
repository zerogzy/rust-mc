## 1. 模组接口

- [x] 1.1 `PlayerLoggedIn` 事件：`sim` 的事件表，`Life` 里记"还没触发过"，`game` 和 `modtest` 都走 `life_events`
- [x] 1.2 `Text::Styled` 和颜色，聊天栏按最外层的颜色画
- [x] 1.3 `ServerView`、`CommandSource::server`、`CommandContext::with_level`、`SavedStacks`；宿主在 `game::mod_host`，`modtest` 用 `NoServer`，要看结果的测试走 `game::Game::command`
- [x] 1.4 玩家命令：传送、开菜单、血量、吃、灭火、清效果、飞行无敌、速度、物品栏格子；`Player` 的 `wings`、`god`、`quick` 不再从 `ess` 抄
- [x] 1.5 `Registrar::language`，`Gui` 载入语言时并进去
- [x] 1.6 场景测试（子代理写）：`crates/game/tests/scenario_mod_server_commands.rs`（语言那条在 `client`）；跑 `cargo test -p sim -p game -p modtest`；提交

## 2. 模组

- [x] 2.1 `mods/ftbessentials`：数据（附件和序列化）、时长、传送、家和路径点、返回、随机传送、跳
- [x] 2.2 改玩家状态的、随身界面、帽子、垃圾桶、末影箱
- [x] 2.3 套件 13 个子命令、`give_me_kit`、登录时自动发
- [x] 2.4 文字从 `client/data/ftb` 搬进模组，补上新键；`modlist` 的 `ALL`、`OPTIONAL`；`README.md` 模组表
- [x] 2.5 场景测试（子代理写）：`mods/ftbessentials/tests/scenario_ftb_essentials.rs`、`scenario_ftb_kits.rs`；提交

## 3. 去掉底层的

- [x] 3.1 删 `game/src/essentials.rs`、`stored::{Ess, Kit, Spot}`、`Game::ess`、存档的 `ess`、客户端的调用、`more_usage` 的 FTB 一段；`client/src/essentials.rs` 改名并只留通用的
- [x] 3.2 需求删掉或换掉的场景，对应的旧测试跟着改（`scenario_game_tick`、`scenario_chat_commands`、`scenario_world_rules`、`command_play` 里用 `/heal` 当例子的）；提交

## 4. 视图和收尾

- [x] 4.1 视图 `commands:ftb`（装上模组跑），走真实输入；跑一次看截图
- [x] 4.2 自查一次写 `review.md`（场景对照、通读差异、数值对 jar、变异检查）；没做的写 `debt.md`；`bench_hooks` 跑一次写 `bench.md`
- [x] 4.3 合 main，CI 和本机两半在同一个提交上通过（`1cd863fc`：CI 51936549118，本机 387 条）
- [x] 4.4 拿 `merge.lock` 归档、合回、推送、删分支；收尾说明和留言板
