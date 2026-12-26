## Why

`remote-world` 已经让客户端自己走路、把位置报上去，但服务端照单全收：报哪放哪，能穿墙、能瞬移；移动的包走可靠通道，丢一个后面的都等着；服务端也不知道他按着什么键。照原版补上检查，不对就拉回。

## What Changes

- 服务端查报来的位置：速度和碰撞，不对就用 `player_position` 拉回；摔伤、踩耕地、碰火、仙人掌在服务端算。单人不变，还在本机算。
- 客户端报位置、朝向和按键改用一个自己的包 `rmc:walk`（不可靠通道，带序号和最后照做的传送编号），变了以后连报三刻；疾跑、张开鞘翅变了时用原版的包报。协议版本加一。
- 服务端照样认原版的 `move_player_*`。
- 击退和开始飞由 `player-state` 做，不在这里。

和原版不同：原版的 `move_player_*`、`player_input` 变了才发，靠 TCP 不丢不乱，我们的客户端不发它们；一刻收到几个位置都照走，原版收到第二个就断开，网络一抖包会挤在一起。

## Capabilities

### New Capabilities

- `player-movement`：玩家的移动由客户端算，服务端检查。

### Modified Capabilities

- `remote-world`：「自己走路」里报来的位置要先过检查。场景不变。

## Impact

- 新文件 `sim/src/player/remote.rs`、`game/src/walk.rs`、`server/src/sync/walk.rs`，代替 `remote-world` 的 `Player::follow`、`game::step::Walk`、`server/src/sync/position.rs`。
- `client/src/replica/position.rs` 加 `walk`、`commands`，`camera.rs` 的 `report` 改发它们。
- 这次不做：骑着东西时由客户端算、跑酷里"藏进方块"这类会穿进方块的动作。记在 `debt.md`。
