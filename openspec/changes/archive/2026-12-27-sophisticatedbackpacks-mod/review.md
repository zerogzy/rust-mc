# 自查：sophisticatedbackpacks-mod

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| sophisticatedbackpacks / 是可选的模组 | 没装、装上 | `off_by_default`、`all_items_and_recipes` |
| 内容跟着背包走 | 存下再读、放下再收回 | `saved_and_loaded`、`put_down_and_pick_up`、`open_the_placed_one` |
| | 升级配方带着内容 | `next_tier_keeps_everything` |
| 升级卡干活 | 捡进背包、挖之前换工具 | `pickup_goes_into_the_pack`、`tool_swapped_before_digging` |
| 联机时也能用 | 联机点格子、样子发给别人 | `clicks_over_the_network`、`looks_reach_everyone` |
| | 编号越界 | `out_of_range_acts_do_nothing` |
| 背包界面的点击由服务端算 | 放进背包、不让拿的升级 | `put_into_the_pack`、`upgrade_that_must_stay`、`dragging_does_not_overwrite` |
| | 自己算的和服务端一样、走远了 | `src/client/trace.rs` `界面先算的和服务端一样`；`open_the_placed_one` |
| interaction-events / 捡之前拿走一部分、附近的掉落物 | 四条 | `game` `mod_pickup` |
| mod-item-models / 按一叠选模型和颜色 | 两条 | `client` `scenario_mod_item_models` |
| mod-item-models / 掉落物可以不消失 | 到时间还在 | `everlasting_pack_stays` |
| mod-recipes / 产物接着用原料的内容 | 两条 | `next_tier_keeps_everything`、`dye_on_both_sides` |
| mod-screens / 自己画格子的界面 | 两条 | `client` `scenario_mod_screens` |
| net-id-tables / 装着东西的物品带上里面的 | 三条 | 原来的 `潜影盒的提示框`、`盒子里的盒子`、`内容太多` |

没写程序名的都在 `sophisticatedbackpacks`。`crates/game` 里背包界面的三条跟着搬进模组，断言没有放宽。

## 收到的意见

- 联机会话（命令乙）写同一件东西时看出两处能让客户端弄崩服务器：补货卡的过滤格编号、补到哪一格没查范围。都补了检查，
  标签和铁砧的字也限了长；`out_of_range_acts_do_nothing` 把每种动作带着越界的编号对四十八张卡各发一遍。

## 变异检查

- 拿下堆叠升级时不再查“格子里叠得太多”：`upgrade_that_must_stay` 失败。改回后通过。

## 视图

调试版客户端离屏截了六张：普通背包、铁背包带合成和拾取卡、金背包带熔炼和水箱卡、钻石背包带高级过滤和电池卡、设置页、放在地上的一排。格子、图标、字都在位置上。
背在身上的样子没有现成视图，记在 debt.md。
看出一处：升级卡标签页的标题显示的是语言键（物品名搬进模组以后带了命名空间，拼键时没去掉），已修。

## CI 查出来的

- 末影箱空着也写进存档：删背包字段时连它的 `skip_serializing_if` 一起删了，已补回；`旧存档读进来再存不变` 守着。
- 编号表、旧名字表、真实地球的方块哈希跟着少掉的 40 个方块状态重算。
- `screen_draws_its_own_background` 在没有原版 jar 的机器上底纹贴图读不到，前提不成立：测试里自己给一张贴图。
