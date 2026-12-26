# 设计

## D1 发给谁、发哪些人

每个连接有自己的 `Seen`，里面加一项 `player`。收的人是 `game.id`：有几个人时先用 `Game::as_player` 把他换上来再发（`dedicated-world` 的 `ServerPlayer::turn`）。一刻走完，对 `Game::people()` 里除了他自己的每个人比一遍、发变了的。

| 看的人 | 被看的人 | 发不发 |
| --- | --- | --- |
| 不是旁观 | 不是旁观 | 发 |
| 不是旁观 | 旁观 | 不发，已经发过的去掉 |
| 旁观 | 任何人 | 发 |

原版 `ServerPlayer.broadcastToPlayer` 还不把"镜头正附在别的东西上的人"发给旁观者，这一条没做。

## D2 发什么

编号用 `wire(Class::Player, id)`。人走了以后编号会给下一个进来的人用，所以记着 UUID，UUID 变了就当换了人：先发 `remove_entities`，再发 `add_entity`。

| 东西 | 包 |
| --- | --- |
| 出现、去掉 | `add_entity`（UUID 是档案的，名字和皮肤在玩家列表里）、`remove_entities` |
| 位置、朝向 | 和生物一样，用 `entity.rs` 的 `Track`；`y_rot` 是看的方向，身体朝哪由客户端算 |
| 姿势、标志位、模式、两只手在做什么 | 状态 0，按位拼 |
| 受伤的倒计时、死了几刻、飞了几刻 | 状态 1～3，两边自己数，对不上才发 |
| 手里、护甲、饰品栏里看得见的 | 状态 16 起一格一项，空的没有内容 |
| 挥手 | `swing_animation`；服务端数每人挥了几次（`Interact::swings`），不抢客户端要取的事件 |

骑乘只发"坐着"这一位，位置照发；骑着谁不发。

## D3 客户端怎么走

副本里存的就是 `sim::player::Player`，画法、模组的渲染接口都不用改。`Player::follow`（`sim/src/player/shown.rs`）照 `RemotePlayer.tick`：放上收到的位置和状态，披风、趴下进度、身体转向、步幅、翅膀自己算。趴下进度和身体转向的几行从 `tick` 抽成函数，两边共用。

飞的时候翅膀的角度用两刻的位置差算，服务端用的是速度，有细小差别，原版的 `RemotePlayer` 也不精确。

披风飘多高（`bob`）原版在移动之前用剩下的速度算，副本用上一刻的位移乘普通地面的摩擦代替：平地上走路两边相同，冰面和落地的那一刻是近似。

一刻的包收齐了再放，和生物一样。

副本里另放一份 `Inventory`，只填看得见的几格，`Inventory::gear()` 原样能用。

## D4 画

`client/src/people.rs`：人用 `player_model::build`，旁观的只画头；皮肤照档案从 `Wardrobe` 取，披风当成开着。名字照 `LivingEntityRenderer.shouldShowName`、`EntityRenderer.extractNameTags`：头顶加 0.5 格，每像素 0.025 格，黑底 25%，潜行的半透明，按 F1 不显示；用 `text_display` 的画法。

## D5 验证

- `client` 的场景测试：一个 `Game` 里几个人，每刻把真的和甲的副本比。
- `server` 的场景测试：站着不动不发。
- 测试视图 `people`：五个人，拿着、穿着不同的东西。
- 变异检查一处（第八次分工定的）：UUID 变了不当换人。
