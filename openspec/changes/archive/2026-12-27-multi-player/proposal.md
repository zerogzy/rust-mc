## Why

`multi-player-sim` 让 `sim` 收得下几个玩家，但 `Game` 里仍然只有一个 `player`、一个 `inv`。专用服务器和对局域网开放要在同一个世界里放几个玩家：各自走路、挖放、开箱子，互相看得见、打得着，睡觉按人数跳夜，每个人周围的区块都加载。

## What Changes

- `Game` 里能放几个玩家：进来、离开、按编号找。每人一份的状态归成一个结构 `Someone`；轮到谁，谁就换到 `Game::player`、`Game::inv` 这些现有字段上，所以现有代码不用逐处改名。
- 一刻的次序：每个玩家的动作 → 世界走一遍（所有玩家一起看）→ 每个玩家的身体 → 掉落物走一遍，各人各捡。只有一个玩家时和现在逐步相同。
- 世界里发生的事算在对的那个人头上：生物打中、活塞推、爆炸、铁砧、雷、药水。
- 睡觉按人数：照原版 `SleepStatus`，够数了才跳到早上，早上大家一起醒；有几个玩家时提示"几个人睡了、要几个"。
- 玩家之间互相打得着：`Pointed::Player`，照原版 `Player.attack`，规则 `pvp` 关着时打不着。
- 区块按几个中心加载：每个玩家周围各一圈，由近到远轮着补，离谁都远了才卸。

## 不做的

- 玩家数据分开存（`playerdata/<uuid>`）、宠物记主人：下一个变更 `player-data`。
- 别的玩家发给客户端、画出来，动作从连接上收：联机甲、丙的线。这里只给 `Game` 的接口。
- 按各人的视野发实体、声音：`interest-management`。

## Capabilities

### Modified Capabilities

- `multi-player`：加 `Game` 里几个玩家的需求。

## Impact

- `crates/game`：新文件 `someone.rs`、`round.rs`；`state.rs`、`step.rs`、`tick.rs`、`show.rs`、`body.rs`、`drops.rs`、`action.rs`、`interact.rs`。
- `crates/world`：`chunks.rs` 收几个中心。
- `crates/sim`：`gamerules.rs` 的 `brief`。
