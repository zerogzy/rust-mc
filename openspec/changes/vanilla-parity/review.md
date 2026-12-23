# 审查记录：vanilla-parity

场景对照表在统一审查之前（任务 10.3）写进这里的开头。

## 各组的源码对照

每个移植的组提交后，派一个只读子代理只拿这一组的改动和 design.md 这一条「对照」里列的源文件逐个方法、逐个分支对照（tasks.md 开头的「源码对照」）。下面每组记意见、采纳与否、理由、对应的提交。

### 第 3 组（D2、D3；改动 `62022fc..774f4fc`）

1. 旁观者重生后物品栏被清空，原版 `restoreFrom` 在旧玩家是旁观者时 `transferInventoryXpAndScore` 整份带过。采纳：design D3 改正（`2527ad2`），`respawn` 看旧玩家的模式。
2. 重生后选中格应回到 0：不保留物品栏时新玩家是新的 `Inventory`，`PlayerList.respawn` 不发 `ClientboundSetHeldSlotPacket`（只在 `placeNewPlayer` 188 行、`sendAllPlayerInfo` 677 行发）。采纳：design 原来写"选中的格子不动"和源码对不上，同上改正；单元测试 `respawn_clears_inventory` 原来断言选中格是 4，是照错的 design 写的，按改正后的 design 改成 0。
3. 鼠标上拿着的东西原版不在 `dropAll` 里，要等重生移除旧玩家时 `AbstractContainerMenu.removed` 往前扔。不改实现：和合成格一样是原来 `check_death` 就有的做法，记进 design「有意不照搬」（`2527ad2`）。
4. 掉落顺序：原版主栏、副手、盔甲（脚到头）。采纳，只换迭代顺序，不加分支。
5. 在 `fx` 里死的要到这一刻末尾才掉。不改：design 定的三个调用点；这一刻里不会重生，东西不会丢。记进 design「有意不照搬」（`2527ad2`）。

对上了的：起点高度、速度、拾取延迟；只掉一次；旁观者死时不掉；玩家每刻事件死着、睡着照常触发。没照搬的"旁观者碰到未加载区块时跳过 `doTick`"、Pre 和 Post 两次触发是原有设计，不在本组范围。

### 第 4 组（D4；改动 `a6be0a3..db23b4e`）

1. 叠进副手时原版 `setPopTime(5)`，我们只有主栏 36 格有弹跳计时。不改：只是画面，现有的 `Inventory::add` 也这样；记进 design D4「有意不照搬」（`c15deeb`）。
2. 掉落物初速度原版用掉落物自己的 `nextDouble`，我们取 `lv` 的 24 位 `float`，挪动世界随机序列。不改：`Throw` 的初速度在 sim 这边算，手里只有 `lv` 的随机数；记进 design D4「有意不照搬」（`c15deeb`）。
3. 每格上限原版是 `min(99, 物品上限)`（`Container.getMaxStackSize`），我们没封顶。采纳：`has_space` 和 `add_resource` 用 `slot_max`。现在注册表里没有上限超过 99 的物品，没有加测试。
4. `free_slot` 在抱着东西时跳过选中格：Carry On 的 mixin，原有的，不算问题。

对上了的：查找顺序、`has_space` 的条件、`add_resource` 放进 0 个时不弹跳、do-while 的结束条件和返回值、创造模式、空物品、`spawn_at` 的位置、y 初速度、拾取延迟。

另：实施第 5 组前发现 design D5 要的"玩家附件标 `copy_on_death`、不带存档写法"注册时就会报错（框架照 NeoForge），改成挂世界附件（`c15deeb`）。
