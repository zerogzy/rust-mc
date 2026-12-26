## Why

时间、天气、区块、生物、掉落物、聊天和命令已经走包，背包和容器还没有：界面每帧把 `Game::menu` 整份抄过来，快捷栏直接读 `Game::inv`，点一下直接调 `Game::act`。连上别人的服务器时这些都没有，界面是空的，点了也没用。

## What Changes

- 服务端照 26.3 `AbstractContainerMenu.broadcastChanges` 每刻比出变了的格子和数值，发 `container_set_content`、`container_set_slot`、`container_set_data`、`set_cursor_item`；开着的容器管不到的格子（护甲、副手、饰品栏）发 `set_player_inventory`；换快捷栏格子发 `set_held_slot`。
- 打开容器发 NeoForge 的 `advanced_open_screen`（要多告诉客户端是哪种方块、在哪），关掉发 `container_close`。
- 客户端的副本里有一份背包和开着的容器，只照包更新。连着别人的服务器时写进界面读的那一份；单人时每刻和 `Game` 相同，界面照旧读 `Game`。
- 在界面里点击、按钮、改名、合成器停用格子、创造模式放物品、配方书、换快捷栏、中键取物、丢东西、换副手，都有上行包，由服务端检查、结算。单人照旧当场调 `Game::act`，手感不变。

## 不做的

- 客户端先算、服务端核对（`prediction`）：这次点击的结果一律等服务端发回来。`container_click` 里客户端预测的那两项照实填"没有预测"，以后填上就行，包不用改。
- 机器面板的液体、电量、进度，精妙背包的升级卡和设置，枪的工作台：这些界面读的是方块实体和背包表，照旧直接读 `Game`，下一个变更做。
- 没有原版包的界面动作（`UiAct`）还是直接调，连着别人的服务器时点了没有反应，下一个变更做。蜂箱的准星提示也是。
- 物品堆怎么写成包归 `net-id-tables`，这里只用它的编码。

## Capabilities

### New Capabilities

- `net-inventory`：背包和容器经包同步，点击经包上来，由服务端说了算。

### Modified Capabilities

（无）

## Impact

- `crates/server`：新 `sync/inventory.rs`，上行包转成动作的一层；`level_server.rs` 收包处加一支。
- `crates/client`：新 `replica/inventory.rs`，`replica/mod.rs` 加一支。
- `crates/game`：`Container` 加 `remote`；开着的容器每刻末尾重抄一份，服务端才比得出熔炉在烧。
- `crates/protocol`：加 `advanced_open_screen`；协议版本加一。
- 玩家看不出变化。存档格式不变。
