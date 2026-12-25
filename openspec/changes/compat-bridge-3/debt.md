# compat-bridge-3 欠下的事

冲刺结束后并进 `docs/待办.md`。

## 方块实体

- 不是 `Container` 的方块实体登记的物品能力（`Capabilities.Item.BLOCK`）不接，写一条警告，漏斗碰不到它。
- 只在方块的回调、右键、比较器读数里拿得到方块实体；`updateShape`、`getStateForPlacement`、事件监听、吃完和界面里 `getBlockEntity` 返回 null，写一次警告。
- 掉落的方块物品带不带自定义名字（`copies_name`）照"不带"。家具的掉落表就是不带；掉落表里写了 `copy_components` 的模组会少名字。
- `ContainerHelper.saveAllItems` 存不了物品的 tag 和名字。引擎的格子自己存档，不受影响；格子不对应引擎格子的才会丢。
- `Block.popResource`、往世界里放物品实体只传编号和数量，磨损和 tag 会丢。
- 战利品表填格子（`RandomizableContainer`）、容器上锁没做。
- `getEnchantPowerBonus` 引擎不调。

## 菜单和界面

- 只有右键的回调里能打开菜单，别处调 `openMenu` 写一次警告。
- `mayPlace`、`getMaxStackSize` 问的是一个全新的这种物品，看不到磨损、名字和 tag（引擎的界面按物品编号问）。
- 界面以外读不了玩家物品栏的格子，只有 Shift 点击时读得到。
- 没接的画法：缩放和旋转、裁剪、渐变、拉伸着 `blit`、自己画物品、自己给提示；模组自己加的按钮不显示、点不到。调到了写一条警告，别的照画。

## 实体

- 座位不进存档：原版连着乘客一起存，读档以后还坐着；这里读档以后站在椅子上。
- `getEntitiesOfClass` 只找得到模组自己放的实体，找不到玩家和引擎的生物，写一次警告。
- 模组自己的生物（`LivingEntity` 的子类）放不进世界，写一条警告。

## 移植版的偏差

- `example_chest` 的两行标题：jar 用 4210752 画，透明度是 0，26.3 不画；移植版 `mods/mcwfurnitures` 画了。走桥照 jar 不画，移植版没有改。
