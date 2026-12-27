## Why

联机时移动、够得着多远都在客户端算，可它不知道自己的属性被改过：`/attribute` 改了移动速度，客户端照原来的速度走；改了触及距离，照原来的距离点。血量上限改了，血条也不对。

## What Changes

- 服务端在玩家的属性变了时发 `update_attributes`，客户端写进自己的身体。照原版只发 `Attributes.java` 里标了 `setSyncable(true)` 的那 32 种。
- 刚进来、重生以后把改过的都发一遍。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `player-state`：加一条本人的属性。

## Impact

- `sim/src/attribute.rs`、`server/src/sync/own.rs`、`client/src/replica/own.rs`。包早就登记了，协议版本不变。
- 不做：别的生物的属性（坐骑的速度、台阶高度）。
