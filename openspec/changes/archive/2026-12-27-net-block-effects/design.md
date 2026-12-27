# 设计

原版的出处：`ServerPlayerGameMode.tick`、`handleBlockBreakAction`、`incrementDestroyProgress`，`ServerLevel.destroyBlockProgress`、`playSeededSound`，`ClientLevel.destroyBlockProgress`、`removeBlockBreakingProgress`、`addBreakingBlockEffects`，`MultiPlayerGameMode.startDestroyBlock`，`BlockItem.place`，`Player.playSound`。

## D1 谁放、发给谁

| 事 | 动手的人 | 别人 | 远近 |
|---|---|---|---|
| 放方块、脚步、游泳、工具坏掉 | 自己当场放 | 服务端发 `ClientboundSound` | `SoundEvent.getRange` |
| 开始挖的那一下 | 自己当场放 | 没有 | |
| 挖掘中每刻 | 照服务端的 2019、2020 | 同左 | 64 格 |
| 裂纹 | 自己算、当场画 | `ClientboundBlockDestruction` | 不到 32 格 |

`Heard::tick` 返回的每一件带一个标记：发不发给他自己。

## D2 从哪来

服务端每个人走完一刻都有一份 `Ticked`，里面的 `events` 就有放下（`Placed`）、挖掘中（`Hit`）、工具坏掉（`Sound`）。发表现的时候一起看这份表，只读不取走，单人的画面后面还要用。单人开放局域网时，来客各自的一刻在房主那份的 `others` 里，也逐个看。`Hit` 里 `destroy_ticks` 是 `u32::MAX` 的是开始挖的那一下，不发。每 4 刻有声的那一次照现在客户端的算法（`(destroy_ticks + 1) % 4 == 0`）。

脚步要记走了多远，每个玩家一份。判断和声音的内容从 `Fx::after_move` 搬到 `sim`，客户端拿自己的一份放，服务端拿每个人的一份发。随机数由调用方给。

2019、2020 的 `data` 是面的次序：下、上、北、南、西、东（`Direction.values()`）。

## D3 裂纹

服务端每个玩家记上次发的是哪一格、第几阶段。一刻走完看他的 `hands_on.crack()`：换了格，先给旧的那格发 255（原版的 -1），再发新的；阶段变了发新的；没在挖了发 255。阶段的算法原版是进度 × 10 取整，0 也发。客户端说挖完了、服务端还没到的那种（`late`），进度接着发。玩家离开时原版不清，靠客户端 400 刻后去掉，照样。

客户端副本里记"谁在挖哪一格、第几阶段、哪一刻更新的"，10 以上的是清掉。每 20 刻看一遍，超过 400 刻没更新的去掉。换世界清空。

## D4 画几处

原版同一格有几个人挖时只画阶段最大的一个。自己的排第一，别人的按离镜头近的取，一共最多 8 处：着色器里是定长数组，附近同时有 8 个人各挖一格以上的情形放弃最远的。32 格以外的原版也不画（`LevelExtractor`），服务端本来就不发，但人走远以后要由客户端筛。

着色器里先看个数，是 0 就不进循环，平常不加开销。
