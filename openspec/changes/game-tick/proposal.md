# game-tick：一刻合成一个入口，命令和关容器搬到权威一侧

## Why

`game-crate`、`menu-actions` 之后，`Game` 的每一步还由 `Controller::frame` 夹着本地的步骤依次调，命令执行、"界面还能不能开着"、移动键、成片放置还在 `client`。下一步要立服务端对象（`embedded-server`），它只拿得到 `Game`，所以一刻里权威的步骤要能不经 `client` 走完。

这是 `第六波范围.md`「联机甲」第 1 步。那一步里的枪、轻松建造的成片放置、`UiAct::Slots`、实体编号拆到下一个变更 `game-mods`，`session.rs`、`save.rs` 等 `streamer-split` 合回以后搬（范围里写明的）。

## What Changes

- `Game::tick`：一刻里权威的步骤照现在的先后收进一个函数。本地的步骤（声音、粒子、手的动画、模组的客户端每刻事件）挪到它前面或后面，要用的东西从返回值里拿。
- 这一刻的动作由宿主（`Host`）在 `Game::tick` 里固定的两处交进来（现在是本地的按键，以后是连接上收到的包）。
- 按住的键（移动、疾跑、跳和 ParCool 的键）、准星指着哪一格进 `Action::PlayerInput`，`Game` 记着，身体和世界那几步读它；骑着时的蓄力由 `Game` 自己数。
- 命令：聊天栏里 `/` 开头的一行交给 `Game::command`，写死的、模组的、原版的三类都在 `game` 里执行；函数文件的每刻也在 `Game::tick` 里。要显示的行从返回值里拿，要开的界面经 `Game::out` 通知。
- 方块拆了、走远了关容器（`stillValid`）由 `Game` 每刻判断，界面收到"关掉"再关。不走容器的界面（告示牌、工作站页、打印机、口袋电脑）还由本地判断，记 `debt.md`。
- 装备姿态里改玩家的那一步（护甲值、穿脱的声音）搬进 `game`。
- 玩家看不到变化。

## Capabilities

### Modified Capabilities

- `game-authority`：加四条需求（一刻一个入口、移动键经动作、命令在权威一侧、关容器在权威一侧）。

## Impact

- `crates/game`：新文件 `step.rs`（`Game::tick`、`Host`、`Ticked`）、`command.rs`、`essentials.rs`、`still_valid.rs`、`gear.rs`。
- `crates/client`：`camera.rs` 的 `frame`、`commands.rs`、`vanilla_commands.rs`、`essentials.rs`、`main.rs` 的 `check_screen`、`warborn.rs`、`interact.rs`。
- 存档不变。测试的断言不改；直接调 `body_tick` 之类的测试改调用方式。
