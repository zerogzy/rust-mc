# 提案：net-compact

## Why

联机剩下的第 32 条：移动的包大，机器的状态每刻整份发。在 main `a5de33de` 上量（`traffic_bench`，真 QUIC，一个人每秒收多少）：旁边二十头牛在走 14.9 KB，四台发电机带四个能量立方 23.2 KB。移动的包一只牛三步 89 字节，里面大半是没变的坐标；机器每刻只有一两个数在变，发的却是整份 JSON。

原来写的"移动包 27 字节"说的是 `move_entity_*`，`entity-drift` 以后已经不发它了，现在发的是绝对位置，一步 25 字节。

## What Changes

- 网络上，已经发过的方块实体再变时只发和上次的差。
- 网络上，实体的移动改发自己的包 `rmc:entity_move`：和上次的差，走原来那条可靠的通道，加回去一位不差。`entity_position_sync` 留着，满 400 刻时和单人用。
- `move_entity_*` 等原版包的编码和登记不变。
- 新程序 `traffic_bench`，量一个人每秒收多少字节。
- 协议版本加到 24。单人不编码，不变。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `block-entity-sync`：变了的只发差。
- `interest-management`：位置只说差多少。

## Impact

`crates/protocol/src/game/motion.rs`、`crates/server/src/sync/{patch,block_entity,entity}.rs`、`crates/client/src/replica/{mod,block_entity}.rs`。

不做：位置按原版的 1/4096 格、朝向按 1/256 圈取整。能再小一半，但"副本的位置和服务端相同"是现行规格的场景，放宽它要用户定；包里已经留了这种写法，要取整时服务端发之前取一下就行。上行的 `rmc:walk` 也不动，服务端要的是客户端算出来的原数。
