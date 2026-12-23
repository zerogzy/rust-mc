# 欠下的事（底稿）

收尾（6.8）时整理成正式的清单：design.md Non-Goals 的 16 条逐条抄过来，再加下面这些。

## 5.x Macaw's Furniture 柜台（帮手会话记下的）

- **jar 的 `minecraft:mineable/axe` 整个不加载（展示时看得出来，建议 6.2 处理）**：家具 jar 的 `data/minecraft/tags/block/mineable/axe.json` 列了几百个没移植的家具（衣柜、书架、桌椅……），都是必需条目。照 26.3 `TagLoader.build`，缺必需条目的标签整个不加载，`crates/world/src/blocks/builder.rs` 也照这样做，结果原版的 `minecraft:mineable/axe` 跟着没了：装上家具模组以后，斧头挖原木、木板等所有木头方块都不再算对的工具（`sim::rules` 按这个标签算挖掘速度），柜台本身也是。原模组完整时不会出现，是只移植了柜台引起的。5.5 启动日志里同类的还有 27 个家具自己的标签（`mcwfurnitures:*`）。现在：没改。以后：要么框架对"模组没移植完的条目"另行处理（是和原版不一致的偏差，要用户定），要么移植完整个家具模组。
- 物品页图标：`TabInit` 的图标是 `oak_wardrobe`，没移植，改用 `oak_counter`（`mods/mcwfurnitures/src/table.rs` 的 `TAB_ICON`）。以后：移植衣柜后换回。
- 拆掉时的掉落：原版 `Containers.dropContents` → `dropItemStack` 会把一叠拆成每份 10..30 个（随机）、带随机速度扔出来；这里走现有的箱子掉落那一段，一叠整个掉。只有数量超过 10 的才看得出差别。
- `ItemBlock.getBurnTime` 返回 300：96 个柜台物品都能当燃料烧 300 刻。现在：引擎没有让模组物品设燃烧时间的接口，柜台物品不能当燃料。
- `Counter.rotate`（结构旋转时转 facing）、`getRenderShape`、`placeAt`（模组自己的工具方法，游戏不调）没有移植；26.3 结构里放柜台时朝向不跟着转。
- 5.5 启动日志（release，`--offscreen --preset 上次`，2026-12-24，提交 `2f7a573` 加上未提交的第 5 组改动，各跑一次，没有重复测波动）：
  - 装家具模组：警告 1355 条，其中 1354 条是家具 jar 里没移植的东西：配方 646 条（428 条是配料没有、218 条是产出没有），战利品表 680 条，标签 28 条（含上面的 `minecraft:mineable/axe`）。没有报错。
  - 启动到第一帧：装家具 6551 ms；`--mods incontrol,mcwwindows`（不装家具，`--ui-test shot`）3342 ms，多了约 3.2 s。只跑了一次，没测波动，多出来的时间花在哪里没查。以后：查清是读 jar 里没移植的资源慢还是打警告慢，再看要不要只读已注册的东西。
