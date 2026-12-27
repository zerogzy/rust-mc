# 自查：farmers-dislikes-mod

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| farmers-dislikes / 装上才有 | 默认不装、名字和数值 | `off_by_default`、`names_and_numbers` |
| farmers-dislikes / 养熟和挨饿 | 野的躲人，喂过就不躲 | `wild_ones_run` |
| | 饿了、拉了、自己去吃 | `kept_ones_eat` |
| farmers-dislikes / 挤奶 | 野牛顶人 | `wild_cow_charges` |
| | 一轮三份 | `three_servings`、`take_the_pail` |
| | 联机时看得到、点得了桶 | `client` `联机时点得了桶` |
| farmers-dislikes / 下蛋和鸡笼 | 找窝下蛋 | `hen_finds_a_nest` |
| | 鸡笼自动下蛋、拆笼子放出鸡 | `caged_hen_lays` |
| | 摆蛋、在干草块上孵 | `eggs_hatch_on_hay` |
| | 扔蛋不出小鸡 | `thrown_eggs_do_not_hatch` |
| farmers-dislikes / 夜里来偷的 | 狼来了、狐狸踩蛋 | `wolves_come_at_night`、`fox_and_eggs` |
| | 牧羊犬 | `herding`、`staff_calls_own_dogs_only` |
| farmers-dislikes / 老鼠、麻雀和稻草人 | 麻雀怕稻草人、白天才冒出来 | `sparrow_and_scarecrow`、`sparrows_spawn_by_day` |
| | 老鼠翻箱子，猫抓老鼠 | `rat_robs_and_cat_hunts` |
| | 不翻箱子、不吃庄稼、狐狸不踩蛋 | `rat_leaves_the_chest`、`crops_left_alone`、`fox_and_eggs` |
| farmers-dislikes / 种地 | 四条 | `bone_meal_stops_short`、`weeds_grow`、`mature_compost` 和 `richer_harvest`、`sickle_reaps` |
| mod-events / 用骨粉、耕地随机刻、堆肥桶 | 四条 | `sim` `farming_events` |
| mod-events / 吃完喝完的事件 | 换掉剩下的 | `milk_in_three_servings` |
| mod-entity-ai / 两条需求 | 五条 | `sim` `scenario_animal_ext` 里同名的 |
| mod-attachments / 附件发给客户端 | 客户端读得到 | `sim` `scenario_animal_ext` `附件发给客户端`、`client` `联机时点得了桶` |
| mod-menus / 界面里画动物和自己的字 | 鸡笼界面 | `client` `鸡笼界面` |

没写程序名的都在 `farmers_dislikes`。原来在 `sim`、`client`、`game` 里断言这些行为的测试跟着搬进了模组，断言没有放宽；
引擎里原版的行为另有 `vanilla_livestock`、`scenario_entity_types_builtin` 守着。

## 变异检查

- 挤奶的冷却判断去掉（`src/animals/pail.rs` 的 `c.milk > 0` 改成恒假）：`three_servings` 失败，第二次本该"还在冷却"却挤出了奶。
  照 2026-12-27 的规矩只做最要紧的 1 处，其余见 `debt.md`。

## 视图

调试客户端（`--offscreen`）打开鸡笼：饲料、鸡蛋、粪便三格和中间的鸡都画对了。
