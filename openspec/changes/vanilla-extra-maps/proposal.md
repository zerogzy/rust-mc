# 探险地图

## 为什么

用户 2026-12-30 定：村庄的全部功能都做，探险地图归这条线。原版里制图师卖的、宝箱里开出来的地图指着一座结构，图上先画好水陆的轮廓。现在战利品函数 `exploration_map` 什么都不做（`crates/sim/src/commands/loot/func.rs`），那 16 种地图物品也没有。

## 改什么

- `vanilla_extra` 加 26.3 的 16 种探险地图物品：五种村庄、三种埋藏（古城、矿井、试炼密室）、埋藏的宝藏、废弃营地、沙漠神殿、丛林神庙、海底神殿、沼泽小屋、暖海遗迹、林地府邸。它们和已填地图一样能拿着看、挂进展示框，不能在制图台放大。
- 战利品函数 `exploration_map` 照 26.3 `ExplorationMapFunction`：找最近的结构，建新图，画水陆轮廓，加目标标记。找不到时物品原样返回，由表里的 `filtered` 丢掉。
- 地图上的结构标记：照 `MapDecorationTypes` 补上红叉和各种结构的标记，人走出图外也一直指着目标。
- 找过的结构记下来，`skip_existing_chunks` 为真时不再给同一座；存进存档。

## 不做

- 图里指的结构本身。现在 `vanilla_extra` 只启用了村庄，别的结构没有生成，指着它们的地图照原版的规则得不到（和原版关掉这种结构时一样）。启用哪些、谁来做，已在留言板问规划会话。
- 制图师的交易：村民那条线做，用同一个函数。

## 影响

- 规格：新建 `vanilla-extra-maps`；改 `map-sync`（结构的标记）、`vanilla-structures`（找结构时跳过记过的）。
- 代码：`crates/sim`（`map.rs`、战利品函数）、`crates/world`（找结构）、`crates/server`（存档、物品的包）、`crates/client`（标记的贴图、认出这些地图）、`mods/vanilla_extra`。
- 旧存档照样能开。
