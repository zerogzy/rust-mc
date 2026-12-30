# 附魔的注册表、附魔书和提示框

## Why

底层不做附魔（《内容取舍》），用户 2026-12-30 定了装上 `vanilla_extra` 就要有：村民的 20 种交易、附魔台、附魔的战利品都等着它。先把"有哪些附魔、附在物品上怎么存怎么看"做好，效果、附魔台、经验球、光效各自另开变更接着做。

## What Changes

- 模组接口加一个开关，让官方 jar 里 `data/minecraft/enchantment/` 的附魔算登记了；`vanilla_extra` 打开它。没装模组时照旧一种都没登记。
- `enchant` 命令认得登记了的原版附魔，能附、附不上时的报错照原版。
- 服务端把登记了的附魔连标签一起告诉客户端，重新读数据包以后再告诉一次；客户端不用自己的 jar 猜。
- 物品 `minecraft:enchanted_book`（附魔书），创造模式的材料页每种附魔一本最高级的，搜索页每级一本。
- 提示框写出物品上的附魔：先后、颜色、等级照原版，`tooltip_display` 藏起来的不写。
- 战利品函数 `enchant_randomly`、`enchant_with_levels`、`set_enchantments` 的结果和原版 26.3 逐个对照。

## Capabilities

### New Capabilities

- `enchantments`: 附魔从哪来、怎么登记、怎么同步给客户端，附在物品上怎么存、提示框怎么写，附魔书。

### Modified Capabilities

- `commands-items`: 「enchant 命令」里"注册表是空的"只在没装 `vanilla_extra` 时成立；装了就能附原版的附魔。

## Impact

- 代码：`crates/sim`（`hooks`、`commands/loot`、`components`，新模块 `enchantment`）、`crates/server` 和 `crates/client` 的同步、`crates/client/src/gui/screen.rs`、`mods/vanilla_extra`。
- 联机：配置阶段多同步 `enchantment` 注册表，多一个重新读数据包以后用的包。两端版本要一致。
- 存档：物品组件的写法不变，旧存档照读。
- 不做：附魔起作用、生物带附魔的装备（变更 `enchantment-effects`）；附魔台、铁砧合并、砂轮（`enchanting-table`）；光效（`enchantment-glint`）。
