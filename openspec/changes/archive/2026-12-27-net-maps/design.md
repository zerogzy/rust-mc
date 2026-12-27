# 设计

原版的出处：`MapItemSavedData.tickCarriedBy`、`HoldingPlayer.nextUpdatePacket`、`calculateDecorationLocationAndType`，`ServerPlayer.synchronizeSpecialItemUpdates`，`ServerEntity.sendChanges`（展示框），`ClientPacketListener.handleMapItemData`，`MapRenderer`。

## D1 发给谁、什么时候

- 身上的：背包每一格、副手、饰品栏里的 `filled_map`，每刻看一次。
- 展示框里的：每 10 刻看一次，发给世界里的每一个人，不看远近（原版就是 `level.players()`）。
- 不再带着、框也拿掉了的，不再发；客户端留着最后的样子，再拿起来接着用。

## D2 画面发哪一块

原版在改颜色的时候给每个带着的人记脏的矩形。这里不动 `sim::map::Map::update`，改成服务端给每个人、每张图记上次发到的 `version` 和那份颜色（16 KB）：版本一样就不比，不一样才比出改过的矩形。头一次的矩形是整张。人离开时一起丢掉。

一个人带几十张图也只有手里、饰品栏里的那几张在变，别的只比一个数。

## D3 标记

服务端每张图算一份，次序是先来后到：

- 人：身上带着这张图的每个玩家，图里是 `player`，图外 320 以内是 `player_off_map`，更远没有。戴着 `map_invisibility_equipment`（雕刻南瓜）的人，只有他自己看得到自己的标记：原版每个人走完自己那一刻就发，轮到别人时才去掉他。
- 框：挂着这张图的展示框，图里才有，种类 `frame`，朝向是框的方向。

位置照 `clampMapCoordinate`（`(byte)(差 × 2 + 0.5)`，到边是 -128、127），朝向照 `calculateRotation`（加减 8 度再取 16 分之一，截断不是取整）。种类用 `map_decoration_type` 注册表的编号。

每个人记上次发的标记，变了而且离上次够 5 刻才发；没变不发。原版的 `tick++ % 5` 只在脏的时候才数，照它写。

## D4 客户端

副本里编号 → 比例、颜色、标记。收到补丁写进去，版本加一，贴图照旧按版本重传。换世界清空，图集里占着的格子照旧 `forget`。

手里的画全部标记；展示框里的只画 `renderOnFrame` 的（现在只有 `frame`）。没收到过的画空白底，和原来没有这张图时一样。

饰品栏那张小的原来只画自己的箭头，按图的中心算。包里没有中心，标记里也不写是谁，所以改成把 `player` 标记全画出来，用同一个箭头，和手里那张一致。

## D5 不做

上锁（`locked` 一直是 false）、旗帜标记、结构标记：我们的地图没有这几样。
