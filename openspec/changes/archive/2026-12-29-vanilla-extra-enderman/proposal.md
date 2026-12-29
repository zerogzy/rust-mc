# 原版扩展模组：末影人

## 为什么

原版的主世界夜里到处有末影人，末地几乎只有它。群系名单里有，引擎不认识，刷不出来。

## 改什么

- `vanilla_extra` 加末影人，照 26.3：盯它的眼睛才惹它，被盯着时站住不动，躲箭、怕水、到处传送，会把草方块、花、南瓜这些搬来搬去。
- 模组接口：受伤前后各一个入口（`EntityClass::incoming_hurt`、`after_hurt`）、换目标时的入口（`on_set_target`）、怕水（`sensitive_to_water`）、有条件的不消失（`custom_persistence`）、客户端每刻的粒子（`client_tick`）；`GoalCtx` 多了看方块、搬方块、传送留痕的几个方法。
- 高过两格的生物寻路时要三格高的地方才算走得通。
- 传送的一路粒子（`levelEvent` 2018）发给客户端画出来。

## 不做

见 `debt.md`。

## 影响

- 能力：新增 `vanilla-extra-enderman`；`vanilla-extra` 里不认识的生物从 35 种减到 34 种。
- 代码：`mods/vanilla_extra`、`crates/sim`、`crates/game`、`crates/client`、`crates/modapi`。
- 联机：包不变，多用一个已有的 `LevelEvent` 编号。存档：多一种生物，旧存档照读。
