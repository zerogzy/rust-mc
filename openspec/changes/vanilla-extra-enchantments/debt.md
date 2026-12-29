# 没照搬的

源码对照查出来、这次不改的。

- `enchant_randomly`、`enchant_with_levels` 的 `include_additional_cost_component`：不读。原版 `enchant_randomly` 会多抽一次 `nextInt(5 + 等级 × 10)`，写 `ADDITIONAL_TRADE_COST`；只有村民的交易会用到（`AbstractVillager` 给的参数），由村民的变更接上。
- `enchant` 报错里的物品名、生物名：原版先变成服务器语言的纯文字，不带样式；这里带着样式、由客户端翻译。引擎的命令报错都这样。
- `holderSet` 的列表里写 `#标签`：原版不许，整个文件读不出来；这里展开。物品、方块的 `holderSet` 也这样。
- 标签缺了必需的条目：附魔的标签照原版整个不要，别的注册表的标签照旧收下，因为引擎没有全部的原版物品和方块。
- 命令、`set_enchantments` 里写原版有、但没登记的附魔：收下，提示框不写。原版报错。存档里不认得的附魔留着，原版读不出来。
- 创造模式搜索：能按英文编号搜（`enchanted_book`），原版不带冒号时只搜提示框的字；`#标签`、`命名空间:路径` 的搜法没有。
- `tooltip_display` 的 `hide_tooltip`：附魔不写了，名字和别的行还在；原版整个提示框都没有。`lore`、`unbreakable` 不看 `hidden_components`。
- `set_enchantments` 一次写几种、等级是随机的：原版按 `Map.copyOf` 的次序抽，每次开游戏可能不同，没有固定的结果可以对；这里按 id。
- 早就有的，看图时发现：武器、工具的提示框没有「在主手时：攻击伤害、攻击速度」（`ItemStack.addAttributeTooltips`），护甲的有。
- 早就有的，看图时发现：开着创造模式物品栏时改成生存模式，界面不换成生存的（`CreativeModeInventoryScreen.containerTick`）。
