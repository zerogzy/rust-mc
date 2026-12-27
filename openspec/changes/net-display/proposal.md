# 提案：net-display

## Why

有几样画面现在直接读本地的 `Game`，连着服务器时看不到：命令的展示实体、对话框、旁观附身、定位栏的路径点、后处理效果、闪电照亮天空。单人的服务端搬到自己的线程上（`server-thread`）以后，单人走的也是这条路，不先补上，改成默认就会让单人丢掉这些功能。

## What Changes

- 展示实体和 `interaction` 走 `world-objects-sync` 的那套实体包，多一类；`marker` 照原版不发。
- 对话框：打开、关掉走 `show_dialog`、`clear_dialog`；载入了的对话框和标签在进服和重载以后整份发一次。
- 旁观附身走 `set_camera`；跟着转的视角由客户端从副本里的那个实体算。
- 定位栏的路径点走 `waypoint`，只发变了的。
- 后处理效果走 `post_effects`，变了才发。
- 闪电：客户端收到闪电时自己照亮天空，照原版 `LightningBolt.tick`。
- 协议版本加一。单人默认的路照旧直接读，不变。

## Capabilities

### New Capabilities

- `net-display`：命令做出来的画面怎样同步给联机的玩家。

### Modified Capabilities

无。

## Impact

`crates/server/src/sync/{object,display}.rs`、`crates/client/src/{dialogs,camera,main}.rs`、`crates/client/src/replica/{object,display}.rs`、`crates/sim/src/commands/{dialog,entities,display,spectating}.rs`、`crates/protocol/src/game/commands.rs`。

不做：沉浸工程的电线，联机等迁那个模组，单人由 `server-thread-default` 经同进程的通道递；对话框里文字的翻译（`net-text` 的欠账）。
