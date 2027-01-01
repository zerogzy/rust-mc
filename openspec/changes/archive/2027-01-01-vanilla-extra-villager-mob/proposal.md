# 村民和交易

## 为什么

用户 2026-12-30 定：原版扩展模组做村民和村庄的全部功能；附魔、药水、旗帜这几样交易要用的系统同时开做，不推后。底层（兴趣点、`Brain`、开门、对着生物的菜单）在 `vanilla-extra-villagers`，这一个变更做村民本身。

## 改什么

- `vanilla_extra` 加 `minecraft:villager`：13 种职业加无业和傻子，七种衣服，大小两种身子。
- 村民照 26.3 `VillagerGoalPackages` 过日子：找工作方块、干活、补货、睡觉、到钟边碰头、闲逛、逃命、小孩玩耍、种地、分食物、生小孩、传闲话。
- 交易从数据包的 `trade_set`、`villager_trade` 读，照原版掷；价钱看需求和名声；交易界面照 `MerchantScreen`。
- 引擎补村民要的几样：掷交易的入口、实体组件的谓词、生物睡床、生物捡东西进自己的格子。
- `vanilla_extra` 加四样交易要用的物品：附魔之瓶、迷之炖菜、兔子皮、画。

## 不做

- 铁傀儡（含村民叫铁傀儡）、治僵尸村民、僵尸把村民变成僵尸村民：后面两个变更。
- 袭击、村庄英雄、流浪商人、女巫（村民被雷劈变女巫）：归后面的袭击线，记在 `debt.md`。
- 交易给的经验球：等 `experience-orbs` 合回再接。
- 结果物品别的线还没做出来的交易：物品一登记就自己出现，不拿别的顶替。

## 影响

- 能力：新增 `vanilla-extra-villager`、`villager-trading`；`entity-rendering` 加一条需求：模组生物外加的几层照提交的先后画。
- 代码：`crates/sim`（交易、谓词、睡床、捡东西）、`crates/game`、`crates/client`（菜单能滚动）、`mods/vanilla_extra`。
- 存档：村民照原版的字段存；旧存档照读。
- 依赖：床的 `occupied`、堆肥桶不经玩家的放取来自 `village-blocks`，要在它之后合。
- 没装 `vanilla_extra` 时行为和性能不变。
