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

### 第 5 组（D5、D6；改动 `c83ac78..f350740`）

1. 有效 id 后面带 `/`、`{` 的写法原模组还能认出物品（带 `{}` 套空组件），我们报错。不改：design D6「有意不照搬」已写带 `{` 按写错处理；带 `/` 的两边都认不出物品，原模组跳过这一项，我们整条不生效，属于同一节"认不得的物品 id"那一条。
2. 权重前缀原模组用 `Character.isDigit`（认全角、阿拉伯数字），我们只认 ASCII 数字。不改：只有手写非 ASCII 数字才碰到，影响极小。
3. 数字写法和精度（`2.9999999999999999`、`2f`、`inf`）：不改，影响极小；超出 32 位已在「有意不照搬」。
4. 动作顺序原模组是效果、着火、扣血、提示、给、掉、换方块（`RuleBase.addActions`），我们是提示在前、扣血在给之后。原来就有的问题，能机械地改：采纳，单独提交，加单元测试 `commands_order`。
5. `timeout` 原模组按 `getAsInt` 回绕再 `>0 ? t : 1`，`"20.5"` 抛异常；我们截在 1 到 u32 上限、`"20.5"` 读成 20。原来就有的，不在本变更范围：不改，10.1 记进 `docs/待办.md`。

对上了的：权重字符串、对象写法各键、挑选（只有一项不抽随机数、`<=`、全没挑中）、空的和数量 ≤0、give 的命令和 dy、drop 拆分、刻数（先加 1 再判断、`wrapping_add`、第一条对上就停、死着睡着照常、重生不清零）。

### 第 6 组（D7；改动 `664739b..40f4bb8`）

1. 原版事件之后照样调记下的方块的 `playerWillDestroy`（TNT、火、潜影盒、蜂箱的副作用），`dig_replaced` 不调。不改：design 本来就定了"`dig_as` 的按种类处理在 `dig_replaced` 里都不做"，补进 D7「有意不照搬」。
2. 采集不了时也发掉落事件，NeoForge 只在 `changed && canDestroy` 时发。不改：现行规格 mod-events「掉落事件」要求这样，和 `destroy_by` 一致。
3. 掉落列表在移除之前算，原版移除后才算（箱子内容在移除时已经撒出）。不改：design D7 第 3 步定的；只在潜影盒这类少数情况下去向不同，补进「有意不照搬」。
4. 疲劳原版只在移除成功且能采集时加，client 只看能不能采集。不改：要让 `dig` 多报一个结果，影响极小；补进「有意不照搬」。
5. 创造模式挖树也掉是本项目的规则，`dig_replaced` 创造模式一律不掉。不改，补进「有意不照搬」。

对上了的：取消、没变、变了三条路；这一格已经是空的（含液体）；创造模式移除不掉；返回值和扣耐久；方块实体移除。

### 第 7 组（D8；改动 `a43dc75..c3c6711`）

1. 取消放门、床、双格植物时，还原主格引起的形状更新把另一半拆掉并掉出一件，多出物品；NeoForge 还原期间 `restoringBlockSnapshots` 压住掉落。采纳：还原期间 `quiet` 压住放置的那种方块，加单元测试 `place_cancel_two_block_no_drops`（改前门那一项失败，掉出 1 件）。design D8 先改（`c7721cc`）。
2. 主格还是同一种方块、只是状态被命令引起的形状更新改了（箱子连上命令放在旁边的箱子），代码按"不是 `state`"走了被换掉那条路，跳过写入后果，没有方块实体；NeoForge 放行后对快照格照样 `onPlace`。采纳：改按 `same_block` 判断、按现在的状态 `put_placed`，加单元测试 `place_main_state_changed_still_placed`（改前失败，没有方块实体）。
3. 主格被换成别的方块时，原版出声和 `setPlacedBy` 按现在的方块算，我们按放的方块出声。不改，补进 D8「有意不照搬」。
4. 放行时另一半只看是不是悄悄写的状态就写回再 `set`。不改：结果和原版逐格比较相同，补进「有意不照搬」。
5. `PlaceBlock` 的文档注释还写着"还没写进世界"。采纳，改成发事件时已经悄悄写上。

对上了的：快照的格子和顺序、取消时倒着还原用 UPDATE_ALL、命令马上执行、主格没动时撤掉悄悄写的再正式放、调用方取消不扣物品不出声、没有处理器时不变。

### 第 9 组换层对照（9.4）

窗户 jar 每个方块状态用到的模型、每个面，改前改后各导出 163370 行，逐行一一对应（键是模型、x、y、uvlock、朝向、贴图、四个角）。换了层的 138706 个面：

| 模型 | 面数 | 从 → 到 | 原因 |
|---|---|---|---|
| `mcwwindows:block/window/*` | 42728 | 镂空 → 实心 | jar 写了 `render_type: cutout`，贴图本身不透明（木头、原木、石头、砖、模组的百叶窗和窗帘贴图，共 133 张） |
| `mcwwindows:block/window_barred/*` | 33516 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/curtain/*` | 26880 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/resizeable/*` | 17248 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/blinds/*` | 13920 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/shutter/*` | 2432 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/gothic/*` | 1974 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/window/one_way_glass`、`one_way_glass_pane`（x=0，y=0/90/180/270 各 1 面） | 8 | 半透明 → 实心 | jar 写了 `render_type: translucent`，贴图 `mcwwindows:block/one_way_glass` 这几个面 uv 盖住的是不透明的部分 |

没有面换进镂空层或半透明层。没换层的：实心 5688、镂空 18136、半透明 840 个面（贴图确实有透明像素的照旧）。
