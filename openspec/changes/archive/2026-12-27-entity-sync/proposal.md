# entity-sync：生物、掉落物、飞着的东西走内存通道

## Why

时间和天气已经读客户端的副本，画面里剩下最大的一块还直接读 `Game`：生物、掉落物、丢出去的蛋和土块。联机时别的玩家的客户端没有 `Game`，只有收到的包。这是 `第六波范围.md`「联机甲」第 2 步的第二批。做完以后，`prediction` 的延迟补偿才有"客户端看到的是哪一刻"可说。

## What Changes

- 每个实体在线上有一个编号：生物、掉落物、飞着的东西、玩家不会撞号。
- 服务端每刻比出谁出现、谁没了、谁动了、哪项状态变了，发 26.3 的实体包；客户端的副本照着改。
- 走路、扇翅膀这类动作由客户端照位移自己算，和服务端用同一个函数。
- 生物、掉落物、飞着的东西的绘制，蜜蜂的嗡嗡声，踩草，改从副本读。
- 玩家看不到变化。每刻都发，不照原版隔几刻发一次；按距离和间隔发归联机乙的 `interest-management`。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `embedded-server`：加实体编号、生物、掉落物和飞行物的同步。

## Impact

- `crates/sim`：`Mob` 加建副本用的入口，动作抽成一个函数；`Shot` 加编号。
- `crates/server/src/sync/entity.rs`、`crates/client/src/replica/entity.rs`：新文件。
- `crates/client`：`main.rs`、`things.rs`、`mobs.rs`、`camera.rs`、`fx.rs` 里画实体和放它们声音的地方。
- 没有新的外部依赖。存档不变。
