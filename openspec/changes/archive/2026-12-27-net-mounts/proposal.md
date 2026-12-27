## Why

联机时骑马的人和马各走各的：谁骑着谁没有发，画面上人和马的位置各自插值，会错开；自己骑马时按键要等服务器一个来回才动，走路早就不用等了。

## What Changes

- 服务端发谁骑着谁（`set_passengers`）。客户端照它把骑手摆在坐骑背上，自己骑上、下来也从这里知道。
- 自己骑着能驾驶的（驯鹿，鞍好的猪拿着胡萝卜钓竿）时，坐骑由自己的客户端算，马上动，每刻报给服务端；服务端查速度和碰撞，不对就用 `move_vehicle` 拉回。
- 服务端不再替这样的骑手按键推坐骑。单人和按输入走的人不变。
- 坐骑的位置走不可靠通道，用自己的包 `rmc:ride`，带序号和最后照做的拉回编号，和 `rmc:walk` 一样；原版的 `move_vehicle` 没有这两样。协议版本加一。

## Capabilities

### New Capabilities

- `net-mounts`：联机时谁骑着谁，坐骑由骑手的客户端算、服务端检查。

### Modified Capabilities

无。

## Impact

- 服务端 `server/src/sync/`、`game/src/walk.rs`、`game/src/body.rs`；客户端 `client/src/replica/`、`camera.rs`；`sim/src/mob/mod.rs` 能单独走一只。
- 这次不做：Java 模组的椅子（归 17，联机丙）、命令让人骑在展示实体上（`sim::commands::riding` 里不是生物的那些）。
