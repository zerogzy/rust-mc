# 欠的

## 还留在 `client` 的权威代码

| 在哪 | 是什么 | 归哪一块 |
|---|---|---|
| `main.rs`、`gui/` | 容器、合成、机器面板直接改背包和世界；换快捷栏（`ServerboundSetCarriedItemPacket`） | 下一块：容器和界面的动作 |
| `essentials.rs`、`commands.rs`、`vanilla_commands.rs` | 命令执行，宿主要借整个 `Controller`；数据的定义已经在 `game::stored`、`game::cmd` | 命令那一块 |
| `session.rs`、`save.rs` | 开世界、存档读写；物品的 `gun` 字段要用枪的代码换算 | 存档那一块，枪之后 |
| `guns/` | 每帧直接改生物、方块、背包、玩家；`Inventory` 的 `gear`、`draw` 因为查枪留在 `curio.rs`（扩展 trait `Worn`） | 枪单独一块。`Game::act` 任何时候都能调，到时加"打中了谁、哪一格"的动作 |
| `effortless/` | 成片放置，放的那一下直接改世界 | 模组动作 |
| `warborn.rs` 的 `State::tick` | 装备姿态，改玩家，画身体又读它 | 玩家输入包补全时 |
| `backpack/`（除了 `work`） | 背包界面、按键 | 容器和界面的动作 |
| `hooks.rs` | 扫 jar、建事件总线；服务端也要做一遍 | 服务端启动 |

## 动作还不完整

- 准星由本地算，权威一侧照用，不检查距离、挡没挡住。单人没问题，有了服务端以后要检查。
- `PlayerInput` 只有潜行、搬东西的键和镜头偏移；移动键、疾跑、跳还是直接传给 `body_tick`、`steer`。
- 展示框、盔甲架、奶桶用下标指，两边的列表不同步时会指错。做实体同步时给编号。
- `Outcome` 当场返回（右键间隔、方块是不是一下碎了、挥没挥空）。走网络以后没有返回值，要由客户端预测或者等状态包。
- 没有"挖完"（`STOP_DESTROY_BLOCK`）和 `sequence`，做预测时补；`MoveDestroyBlock` 到时换成原版的放弃加开始。

## 一刻的次序还在 `Controller::frame`

`Game` 的各步由它夹着本地的步骤依次调，还没有一个 `Game::tick`。合成一个会改变先后，单独做。

## 权威数据经全局量传给画手

`gui::PULL`、`gui::BITE`、`home::cc` 的 `LOOKS`、`gui::PACKS`、`world::visual` 的指南针和时钟都没动，由本地一侧每刻从 `Game` 抄。读它们的是画物品的代码（`gui::oily`），层数深，参数传不进去。一个进程里开两个客户端时会互相盖掉。
