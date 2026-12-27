# 提案：net-display

## Why

有几样画面现在直接读本地的 `Game`，连着服务器时看不到：命令的展示实体、后处理效果、闪电照亮天空。单人的服务端搬到自己的线程上（`server-thread`）以后，单人走的也是这条路，不先补上，改成默认就会让单人丢掉这些功能。

## What Changes

- 展示实体和 `interaction` 走 `world-objects-sync` 的那套实体包，多一类；`marker` 照原版不发。
- 后处理效果走 `post_effects`，变了才发。
- 闪电：客户端收到闪电时自己照亮天空，照原版 `LightningBolt.tick`。
- 单人的服务端在自己的线程上时，沉浸工程的电线经同进程的通道（`Extras`）递给画面。
- 协议版本加一（照车上的次序排，J 车之后是 28）。
- 单人默认的路：展示实体照旧直接读引擎；后处理效果和闪电改成读副本，看到的一样。

## Capabilities

### New Capabilities

- `net-display`：命令做出来的画面怎样同步给联机的玩家。

### Modified Capabilities

- `integrated-server`：加「单人的电线」。

## Impact

`crates/server/src/sync/{display,entity,mod}.rs`、`crates/client/src/{dialogs,main}.rs`、`crates/client/src/replica/{display,object,level,mod}.rs`、`crates/sim/src/commands/{entities,nbt_bytes}.rs`、`crates/protocol/src/lib.rs`。

不做：对话框、旁观附身、定位栏的路径点归 `net-dialogs-camera`（规划会话 2026-12-27 分的）；连别人的服务器时的电线，等迁那个模组。
