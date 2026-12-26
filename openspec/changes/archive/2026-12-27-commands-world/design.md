# 设计

## Context

参考源码：26.3 `server/commands/{CloneCommands,ForceLoadCommand,SpreadPlayersCommand,WorldBorderCommand}`、`world/level/border/WorldBorder`、`client/renderer/WorldBorderRenderer`、`client/gui/Hud.extractVignette`。只有一个维度、一个玩家。

## Decisions

### D1 边界的状态

`sim::border::Border` 放在 `Level` 里，照 `WorldBorder` 抄：中心、大小、渐变（从、到、共几刻、还剩几刻）、每格伤害、缓冲、警告距离和时间（刻，默认 300）。四条边都夹在 ±29999984。渐变在 `Level::begin_tick` 里走，`tick freeze` 冻结时跟着停。默认的边界大到碰不着，`walls` 几次比较就返回。

`Border::bounds()` 给一份小的 `Bounds`（四条边）。拿不到 `Level` 的地方每刻抄一份：`Player.border`、`Mobs.border`，和游戏规则在同一处抄（`brief`、`brief_mobs`）。

### D2 挡住移动

原版只在"实体自己在边界里（放宽到身宽）、离边界不到两个身宽"时加一面墙，墙是取整后的边框外面的一切。所以不塞进 `collide::collect`（它不知道是谁在动），而是 `Bounds::walls(脚下的位置, 身体的盒子, out)`，在移动的几处 `collect` 后面各调一次：玩家（含上台阶那次）、生物、蜜蜂、掉落物、下落的方块、盔甲架。已经在边界外的不挡，走得回来也走得更远，同原版。

投射物照 `clipIncludingBorder`：从里面飞到外面时在边界上命中，算打中（蛋碎、瓶子破）。

### D3 边界外

- 玩家的盒子有一部分在外面，且到边界的距离加缓冲小于 0：每刻受 `max(1, floor(超出 × 每格伤害))`，伤害类型 `outsideBorder`；先看卡在墙里，两样只算一样，同 `LivingEntity.baseTick`。生物不受伤。
- 玩家不能挖、不能点边界外的方块（`Level.mayInteract`、`MultiPlayerGameMode`）。只看点中的那一格：从边界里的方块往外放，原版能放上；桶和瓶子另查命中的那一格。打和点生物看它站的那一格（`ServerGamePacketListenerImpl`）。
- 自然生成跳过边界外的格子；活塞推不动边界外的方块，活塞头那一格在外面时也不伸（`isPushable` 先看边界）；但 `addBlockLine` 先放过空气，所以能把里面的方块推到外面的空气里，推过去的停在 `moving_piston`，因为它也是不走刻的方块实体。边界外的方块实体不走刻（`LevelChunk.isTicking`）。计划刻、随机刻照走，原版不看边界。
- 世界出生点在外面时用边界中心那一列的地面；出生点周围找落脚处的半径收到离边界的距离，不到 1 时是 1。

### D4 画面

- 四面墙：贴图 `misc/forcefield.png` 从本机 jar 读，走 `gfx` 现成的特效层（加法混合、两面都画、查深度），不加管线。大小、贴图坐标、3 秒一圈的滚动、透明度 `(1 - 距离/视距)^4`、不变/变大/变小三种颜色照 `WorldBorderRenderer`。离相机不到视距的面才画。
- 原版的混合方式是"加上自己乘透明度"，和特效层一样；深度偏移 3 没有，墙往里收 0.01 格，和原版的收法一样。
- 红边：原版画在暗角那一层里，引擎没有画原版的暗角。只在快到边界时画红色的那部分：同一张 `misc/vignette.png`，按 `1 - 距离/警告距离` 变深。警告距离取"警告格数"和"变化速度 × 警告时间、还剩多少没变"里照原版的那个。
- 画面用两刻之间插值的边（`getMinX(partial)`）。

### D5 强制加载

`Level::forceloads: BTreeSet<(i32, i32)>`，并进 `forced_columns()`，加载和不卸载走区块加载器现成的路。原版的 `FORCED` 票是"实体走刻"那一级，所以这些列里随机刻、降水、生物照常；自然生成仍然只在玩家附近（`collectSpawningChunks`）。模组的区块加载器不走随机刻，照旧，不并进来。

集合是空的时候随机刻和生物的循环不多做事。列表按原版 `ChunkPos.pack` 的次序排（先 z 后 x，按有符号的 64 位数）。

### D6 `/clone`

照原版分三堆：整块的、有方块实体的、其余的，先放整块的，最后放其余的。原版先把目标全换成屏障再放，为的是目标处的箱子不撒东西、每一格都算改了；引擎没有屏障，先拿走目标的方块实体、不通知邻居地换成石头（要放的就是石头时换成基岩），再放，结果一样：改了几格就是选中了几格。`move` 先清源头。

方块实体整个复制（`BlockEntity: Clone`），不走 `block_nbt`：它只认一部分字段。背包物品要另给一份内容（`copy_pack`），接着的电线不复制。蜂箱、食槽的内容在 `Mobs` 里，不跟着走，记在 `debt.md`。

计划刻：`Level` 加"把这个范围里等着的照样抄到另一处"（`LevelTicks.copyAreaFrom`）。

一次最多改 `max_block_modifications` 格，`Edits` 一批有 20 万步的限额，每放 8192 格补满一次。

### D7 `/spreadplayers`

照抄迭代和报错。原版读没加载的区块会当场生成，这里给世界加 `peek(cx, cz)`：没加载的列当场生成一份只读的（套上改过的方块），一条命令里每列只生成一次。传送用 `tp` 现成的那一段。

## Risks / Trade-offs

- [每个会动的东西都要多判断一次边界] → 默认边界时一个 `bool` 就跳过；跑 `bench_hooks` 看 spawn、census、dig。
- [`peek` 在主线程生成区块会卡一下] → 原版也卡；只有这条命令用。
