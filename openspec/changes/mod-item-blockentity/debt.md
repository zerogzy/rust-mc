# 欠下的事（底稿）

收尾（6.8）时整理成正式的清单：design.md Non-Goals 的 16 条逐条抄过来，再加下面这些。

## 3.1 读 Spooky Foods 字节码时记下的（数据和对照见 `mods/ls_spooky_foods/src/table.rs`）

规格里的数值（营养、饱和系数、叠数、吃的时长、换成的物品、物品页顺序、规格点名的效果）和 jar 的字节码逐项对过，都一致，没有改规格。

过程类里没有移植的分支（Non-Goals 第 12 条），逐条：

- `magma_cookie`（MagmaCookiePlayerFinishesUsingItemProcedure）：先 `igniteForSeconds(15)` 点燃玩家，抗火（540 刻、amplifier 1）用 `LsSpookyFoodsMod.queueServerWork(80, …)` 延后 80 刻才加。现在：不点燃，抗火吃完立刻加。以后：要有"延后若干刻执行的命令"，再照原样点燃 + 延后加抗火。
- `frozen_rotten_flesh`（FrozenRottenFleshPlayerFinishesUsingItemProcedure）：`setTicksFrozen(240)`。现在：不冻结。以后：命令里加"冻结刻数"。
- `mud_bread`（MudbreadeatingfinshedProcedure）：虚弱 700 刻 amplifier 0。现在：引擎 `sim::vitals::Effect` 没有虚弱，不加。以后：引擎加上虚弱再补。
- 生成生物：`ender_egg` 40% 末影人、20% 末影螨；`fireball_lollipop`、`phantom_ghast_drink`、`skeleton_bone_broth` 各 20%；`mud_bread`、`spoiled_chicken_bowl` 各 10%；`sculk_steak` 4% 监守者。现在：都不生成，也不为它们取随机数。以后：命令里加"在玩家位置生成生物"。
- `creeper_cake`：`Level.explode`。现在：不爆炸。
- `sculk_steak`：`SONIC_BOOM` 粒子。现在：没有。
- jar 里的物品标签 `data/minecraft/tags/item/meat.json`（三个肉类食物进 `minecraft:meat`）：现在引擎不读模组 jar 的物品标签。
- 喝的动画和声音：`phantom_ghast_drink` 在原模组里用默认的吃（`Consumables.defaultFood`），这里也一样；没有差别，只记一笔。
