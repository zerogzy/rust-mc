# 附魔起作用：打、挡、耐久、走路、弓和诅咒

## Why

`vanilla-extra-enchantments` 让附魔登记、存得住、看得见，但一种都不起作用。用户 2026-12-30 定了装上 `vanilla_extra` 就要和原版一样，这里把不靠掉落物的效果接上。

## What Changes

- 附魔 json 里的 `effects` 解释出来用，数据包改了数值就跟着变；不按附魔的名字写死。
- 玩家和生物打人：锋利、亡灵杀手、节肢杀手、击退、火焰附加、横扫之刃，荆棘反伤。
- 挨打：保护、火焰、爆炸、弹射物保护、摔落缓冲；冰霜行者不怕踩着烫的伤害。
- 盔甲挨打掉耐久（`vanilla-extra` 的规格早写了，一直没做）；耐久附魔对所有会磨损的东西起作用。
- 装备带来的属性：效率、水下速掘、水下呼吸、深海探索者、迅捷潜行；灵魂疾行、冰霜行者踩到方块时的效果。
- 弓：力量、冲击、火矢、无限。
- 诅咒：绑定诅咒脱不下来，消失诅咒死了就没有。

## Capabilities

### New Capabilities

- `enchantment-effects`: 附在物品上的附魔起什么作用、数值、什么时候算。

### Modified Capabilities

- `player-bow`: 加「附了魔的弓」。

## Impact

- 代码：`crates/sim`（`enchantment`、`vitals`、`mob`、`item`、`attribute`）、`crates/game`（`interact`、`gear`、`menu`、`bus`、`tick`）、`mods/vanilla_extra` 的弓，新方块 `minecraft:frosted_ice`（霜冰，没有物品）。
- 联机：效果在服务端算；属性走现有的同步，客户端的预测不用另写。协议有没有改动实施时定，改了就升版本。
- 存档：写法不变。
- 性能：打人、挨打、挖方块是热路径，要给没有附魔和有附魔的改前改后数字。
- 不做：时运、精准采集、抢夺、火焰附加烤熟掉落物、生物带附魔的装备（下一个变更 `enchantment-loot`）；经验修补（`experience-orbs`）；附魔台、铁砧、砂轮（`enchanting-table`）；光效（`enchantment-glint`）；三叉戟、弩、重锤、钓鱼竿、矛的附魔（没有这些物品）。
