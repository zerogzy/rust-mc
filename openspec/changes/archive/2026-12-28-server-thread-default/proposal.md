# 提案：server-thread-default

## Why

`server-thread` 让单人的服务端能在自己的线程上走，但要写 `--server-thread` 才打开。不改成默认，玩家平常玩时世界一刻算得久，画面照样跟着卡。

## What Changes

- 平常玩、`--world`、`--start` 和跑分（`--bench`）默认走新路。`--no-server-thread` 换回同一条线程。
- 直接改手里的 `Game` 和方块的老测试视图（`--ui-test`、`--test-walk`、`--test-edit`、`--fly`、`--phys-ships`）没写开关时照旧在同一条线程上；`beside:` 一组自己打开。
- 进世界不再读两遍数据包：客户端占位的世界不读。
- 单人经这条路时补上缺的：新建的世界马上落盘；开发面板改的时刻、倍速、天气告诉服务端；占位世界的刻数、时刻、天气照副本（以前方块动画停着，水下的明暗和环境音按早上算）。联机也一起好了。
- 联机一直缺、单人改走这条路就会丢的原版功能补上：睡觉的镜头、黑屏和起床，快捷栏上方的提示，鞘翅烟花的推力，指南针指向世界出生点，自己的工具用坏的声音。
- 电脑的扬声器和 MP3 在单人经同进程的通道补上，连别人的服务器时还没有。
- 模组也有联机时缺的，这次不专门补（规划会话 2026-12-27 22:19 定）：装着这样的模组时单人照旧走老路，谁都不丢功能。清单在 `beside::GAPS`，明细在 `docs/待办.md` 第 13 条。
- 五份规格里写着单人"同一帧、当场"的场景改写。用户 2026-12-27 17:38 同意：挖、放、走靠预测照旧当场，点箱子、命令的结果约晚一帧，和原版单人一样。

## Capabilities

### Modified Capabilities

- `integrated-server`：加默认、占位的世界、开发面板、只有权威一侧知道的反馈、指南针。
- `player-state`：加睡觉、烟花的推力。
- `chunk-replica`、`block-entity-sync`、`net-inventory`、`net-commands`、`embedded-server`：分清服务端在不在自己的线程上。

## Impact

`crates/client/src/{main,beside,session,camera,cc_audio,scenario_beside}.rs`、`crates/client/src/replica/`、`crates/server/src/{integrated,level_server,chat,hands}.rs`、`crates/server/src/sync/{own,level}.rs`、`crates/protocol/src/game/player.rs`。存档格式不变。`rmc:player_body` 多两个字段，协议版本要加一，按合车的次序定。

要排在 `net-dialogs-camera` 后面：对话框、旁观附身、定位栏的路径点由它改成读副本。也要排在 `old-mods-off` 那一叠后面：老模组从那时起才有编号，清单才认得出它们。

Carry On 在清单里，它默认装着时，不带 `--mods` 启动还是走老路。用户 2026-12-28 定：Carry On 默认不装（搬出底层的一层，本变更叠在它上面），默认就真的换过去了；装上它也走新路要等 `net-player-attachments`，由那边从清单删掉。

`net-commands`「要问服务端的」也写着"同一帧里候选有"，用户 2026-12-27 23:0x 同意照那几条同样改写：服务端在自己的线程上时，候选约晚一帧。
