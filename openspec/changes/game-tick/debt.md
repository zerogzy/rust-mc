# 欠的

## 还在 `client` 的权威代码

| 在哪 | 是什么 | 归哪一块 |
|---|---|---|
| `guns/`（除了 `ui.rs`） | 枪的一刻经 `Host::guns` 回调，位置没变，还直接改生物、方块、背包、玩家；每帧的那一段（`guns.frame`）也直接改 | `game-mods` |
| `effortless/` | 成片放置的点击在 `Host::input` 里直接写世界；撤销、重做由按键直接调 | `game-mods` |
| `guns/ui.rs`、`projector.rs`、`warborn.rs` | `UiAct::Slots`（同 `menu-actions` 的 `debt.md`） | `game-mods` |
| `main.rs` 的 `check_screen` | 告示牌、工作站页、打印机页、口袋电脑：`Game` 不知道它们开没开着，还由本地判断该不该关。它们的 `UiAct` 带着位置，服务端收到时要查距离 | `embedded-server`「背包和容器」那一批 |
| `vanilla_commands.rs` 的 `save`、`save.rs`、`session.rs` | 存档；`Game::codec`（物品和存档写法互换）因此是本地给的一对函数指针 | 等 `streamer-split` 合回以后搬 |
| `commands.rs` 的 `hints` | 补全直接读 `Game` | `embedded-server`「命令」那一批，换成命令树的包 |
| `main.rs` 里取 `streamer.store.spawned` 的那一段（`terrain-structures`） | 新生成的列里结构带的生物，每帧直接放进 `Game::mobs`、记 `absent_mobs` | `embedded-server`「方块和区块」那一批 |
| `hooks.rs` | 扫 jar、建事件总线；服务端也要做一遍 | `embedded-server` |

## 输入还不完整

- `PlayerInput` 里的 `shift`（算不算潜行）由本地算好发来，和 `keys.shift` 并存；服务端应当自己照骑没骑着、坐没坐着算。`prediction` 重新定移动的包时改。
- 准星 `aim` 由本地算，权威一侧照用，不检查（同 `game-crate` 的 `debt.md`）。
- 转头（`player.turn`）、藏进方块时的 `parkour_frame` 还是 `Controller::frame` 每帧直接写玩家。`prediction` 时进移动包。
- `Game::client`（语言、视距、自动跳、双击疾跑的窗口）由本地直接写，以后是 `ServerboundClientInformationPacket`。
- `Outcome` 当场返回、没有 `sequence`（同 `game-crate` 的 `debt.md`）。

## 刻速

`client/src/tick_rate.rs` 的 `rate_frame` 还在本地：每帧补跑几刻世界、冲刺多快、冲刺完说一句，都由画面的循环决定。`server-thread` 时归服务端自己的循环。

## 命令

- `Game::command` 要调用方给翻译函数，返回的是翻译好的字。服务端和客户端语言不一样时，应当发可翻译的文字由客户端翻。`embedded-server`「命令」那一批定。
- 写死的 FTB 指令不看"允许作弊"（用户还没定，照原样搬）。
- `/rtp` 的骰子、传送的冷却是进程里的全局量和 `Instant`，多个玩家时要按玩家分。`multi-player`。

## 关容器

- 原来每帧查，现在每刻查，界面最多晚不到一刻关。
- 开界面还是本地先开界面、再叫 `Game::open_menu`（指令开的随身界面除外，那个是权威一侧先开）。服务端以后应当由 `UseItemOn` 的处理开容器、发 `OpenScreen`。`embedded-server`「背包和容器」那一批。

## 收尾没做的（照冲刺当天的做法）

- 16 个视图和几组界面视图只跑了一遍看退出码和截图，没有和 main 逐张比。
- 跑分合回以后补一轮。

## 权威数据经全局量传给画手

同 `menu-actions` 的 `debt.md`，没动。
