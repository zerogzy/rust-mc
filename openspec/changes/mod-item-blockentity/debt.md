# 欠下的事

本变更没做或只做了一部分的事，每条写清现在是什么样、以后要做什么。前 16 条是 design.md 的 Non-Goals，按原来的编号；后面是实施和收尾时记下的。

## design.md Non-Goals

1. **`Item.use`、`Item.useOn` 和耐久相关的物品行为**。现在：`ItemBehaviour` 只有 `finish_using_item`；原版物品的右键用法仍是 `sim::uses` 里按名字写的那一套，模组物品不能自己定义右键和耐久消耗。以后：照 26.3 `Item.use`、`useOn`、`hurtAndBreak` 给 `ItemBehaviour` 加方法，`sim::uses` 先问行为再走按名字的表。
2. **`Item.finishUsingItem` 的完整语义**。现在：固定为先做默认结算（加饥饿值和饱和、减一个、换成的物品），再调行为；行为不能跳过默认结算，也不能换掉返回的物品。以后：照原版让行为决定调不调默认结算、返回什么物品。
3. **方块实体的每刻回调**（`EntityBlock.getTicker`、`BlockEntityTicker`）。现在：模组方块实体没有每刻回调。以后：`BlockEntityType` 加回调字段，在世界每刻里遍历有回调的方块实体。
4. **格子以外的自定义数据和 `saveAdditional`、`loadAdditional`**。现在：模组方块实体只存格子；要存别的用方块实体上的附件（`mod-attachments`）。以后：需要时加读写回调，存档里的记录不用改格式。
5. **通用的 `MenuType`、`Screen` 注册和自定义界面布局**。现在：模组容器一律用现有的箱子界面，按格子数定排数；家具模组的 `FurnitureStorageContainer`、`FurnitureStorageScreeen`、`ContainerInit` 没有移植（`StorageTileEntity` 本来也不用）。以后：做菜单类型注册和自定义界面。
6. **比较器读模组容器**（`hasAnalogOutputSignal`、`getAnalogOutputSignal`）。现在：比较器对模组容器没反应。以后：方块行为加这两个方法，比较器先问行为。
7. **漏斗、投掷器等和模组容器对接**（NeoForge 物品能力、家具模组的 `FurnitureCapabilities`）。现在：漏斗接到柜台上不进不出。以后：做物品能力，漏斗按能力找容器。
8. **容器的自定义名字**。现在：改过名的方块物品放下后，界面标题仍是类型的标题。以后：方块实体记名字，放置时从物品带过去。
9. **战利品表给容器填东西**（`RandomizableContainerBlockEntity` 的 `LootTable`）。现在：模组容器放下都是空的。以后：世界生成用到时再做。
10. **家具模组其余 680 个方块**（水槽、橱柜、衣柜、抽屉、书架、书桌、桌子、椅子、沙发）和坐下用的 `ChairEntity`、`CouchEntity`。现在：只移植了 96 个柜台。以后：分批移植，椅子、沙发要先有能坐的实体。
11. **家具模组物品的燃烧时间**（`ItemBlock.getBurnTime` 返回 300）和 `CraftingItem` 的提示文字。现在：柜台不能当燃料，没有提示文字。以后：物品属性加燃烧时间、提示文字。
12. **Spooky Foods 过程类里药水效果以外的分支**。现在：只给药水效果，逐条见下面「3.1 读 Spooky Foods 字节码时记下的」。以后：照那一节逐条补。
13. **Spooky Foods 的合成配方**。现在：jar 里 15 个配方全部读得到（`mods/ls_spooky_foods/tests/jar_coverage.rs` 守着），没有读不了的。以后：无。
14. **jar 里没移植的方块、物品的资源在启动时引起的警告**。现在：见下面「5.5 启动警告」。以后：移植剩下的方块后自然消失；在那之前不压掉警告。
15. **性能验收**。现在：只在收尾和 main 的记录对照一次（`bench.md`），没逐组跑分、没测波动。以后：下一次跑分轮次里补。
16. **统一审查里没采纳的意见**。现在：冲刺期间不派审查子代理，只有主代理自查一次（`review.md`），没采纳的写在下面「自查记下的」。以后：冲刺后补一次统一审查。

## 3.1 读 Spooky Foods 字节码时记下的（数据和对照见 `mods/ls_spooky_foods/src/table.rs`）

规格里的数值（营养、饱和系数、叠数、吃的时长、换成的物品、物品页顺序、规格点名的效果）和 jar 的字节码逐项对过，都一致，没有改规格。

过程类里没有移植的分支（Non-Goals 第 12 条），逐条：

- `magma_cookie`（MagmaCookiePlayerFinishesUsingItemProcedure）：先 `igniteForSeconds(15)` 点燃玩家，抗火（540 刻、amplifier 1）用 `LsSpookyFoodsMod.queueServerWork(80, …)` 延后 80 刻才加。现在：不点燃，抗火吃完立刻加。以后：要有"延后若干刻执行的命令"，再照原样点燃 + 延后加抗火。
- `frozen_rotten_flesh`（FrozenRottenFleshPlayerFinishesUsingItemProcedure）：`setTicksFrozen(240)`。现在：不冻结。以后：命令里加"冻结刻数"。
- `mud_bread`（MudbreadeatingfinshedProcedure）：虚弱 700 刻 amplifier 0。现在：引擎 `sim::vitals::Effect` 没有虚弱，不加。以后：引擎加上虚弱再补。
- 生成生物：`ender_egg` 40% 末影人、20% 末影螨；`fireball_lollipop`、`phantom_ghast_drink`、`skeleton_bone_broth` 各 20%；`mud_bread`、`spoiled_chicken_bowl` 各 10%；`sculk_steak` 4% 监守者。现在：都不生成，也不为它们取随机数。以后：命令里加"在玩家位置生成生物"。
- `creeper_cake`：`Level.explode`。现在：不爆炸。以后：命令里加爆炸。
- `sculk_steak`：`SONIC_BOOM` 粒子。现在：没有。以后：命令里加粒子。
- jar 里的物品标签 `data/minecraft/tags/item/meat.json`（三个肉类食物进 `minecraft:meat`）：现在引擎不读模组 jar 的物品标签。以后：物品标签读 jar。
- 喝的动画和声音：`phantom_ghast_drink` 在原模组里用默认的吃（`Consumables.defaultFood`），这里也一样；没有差别，只记一笔。

## 端到端时看到的

- `item-be-play:eat` 的截图里，吃完后抗火的效果图标在右上角，被小地图挡住一部分。现在：图标在，但看不全。以后：效果图标和小地图的位置照原版排开（原版没有小地图，属于本项目的界面布局）。
