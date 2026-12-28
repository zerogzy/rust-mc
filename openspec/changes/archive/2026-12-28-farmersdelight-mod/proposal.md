# 农夫乐事和玉米乐事搬成模组

## Why

炉灶、厨锅、砧板、番茄水稻、沃土、绳子、派和宴席、帆布告示牌都不是原版的东西，写死在引擎里，和森罗厨房、烧烤共用数据文件。用户 2026-12-26 定了底层里不是原版的都搬成模组。玉米乐事的方块继承农夫乐事的类，两个一起搬。

## What Changes

- 新模组 `mods/farmersdelight` 和 `mods/corn_delight`（id 照原模组 jar，后者依赖前者）：方块、物品、配方、掉落表、效果、界面、画法和粒子都搬进去，默认不装，玩起来和搬之前一样；贴图、模型、文字从导出的模组资源读。
- 模组接口补几个口子：模组方块重写站不站得住、踩在上面、摔在上面；一件物品对应立着和贴墙两种方块；物品的攻击伤害和攻击速度；只能看的菜单格；模组的告示牌定自己的背景和字的颜色。都照 26.3 的名字。
- 引擎去掉农夫乐事的方块种类、两种效果、炉灶的伤害类型、厨锅界面、刀的挖掘和掉落特例。森罗厨房和烧烤还留在引擎里，不再借农夫乐事的物品；原来并到一起的煎蛋各归各的。
- 修正：森罗烧烤草帽割草掉的洋葱改成烧烤自己的（jar 里的 `ModItems.ONION`），原来掉的是农夫乐事的。
- **BREAKING**：旧存档里它们的方块和物品读不出来（开发阶段允许）。

## Capabilities

### New Capabilities

- `farmers-delight`：装上以后的厨具、作物、沃土、绳子、吃的和告示牌。
- `corn-delight`：装上以后的玉米。

### Modified Capabilities

- `mod-block-physics`：站不站得住、踩在上面。
- `mod-item-actions`：立着和贴墙两种方块的物品；攻击伤害和攻击速度。
- `mod-menus`：只能看的格子。
- `mod-client-frame`：模组告示牌的样子。
- `content-registry`：「没加前缀的旧名字」换一个还在引擎里的物品举例。
- `multi-player`：「拿刀的是另一个人」改看引擎里还有的厨刀，多掉的是生牛杂；多掉皮归 `farmers-delight`。

## Impact

- `crates/sim`（`food`、`level`、`place`、`grow`、`crumble`、`redstone`、`rules`、`uses`、`vitals`、`player`、`mob`、`behavior`、`item`、`menu`）、`crates/world`（`old`、`legacy`、`blocks`）、`crates/assets`、`crates/game`（`menu`、`interact`）、`crates/client`（`live`、`ambient`、`gui/vitals`、`home/panel`、告示牌）、`crates/modapi`、`crates/modlist`、`tools/食物导出`、`tools/乐事导出`。
