# 自查：warbornrenewed-mod

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| warbornrenewed / 装上才有 | 默认不装 | `off_by_default`；装上的 `everything_is_there` |
| 护甲 | 穿上减伤（顺带穿脱的声音） | `putting_on_a_helmet` |
| | 饰品格不减伤 | `curio_slots_do_not_protect` |
| | 防爆 | `blast_resistance` |
| 夜视仪 | 放下再翻起 | `goggles_down_and_up` |
| 望远镜 | 举起和放下 | `binocular_zooms_in`、`src/sight.rs` `zooms_in_and_snaps_back` |
| 电子战背包 | 开关 | `jammer_on_and_off` |
| mod-armor / 登记成护甲 | 右键换上、放错格子 | `client` `using_armor_swaps_it`、`armor_only_fits_its_slot` |
| mod-armor / 换护甲的事件 | 换上脱下各一次 | `client` `putting_on_and_off_fires_twice` |
| mod-armor / 模组画穿着的东西 | 人和盔甲架 | `client` `people_and_stands_call_the_layer` |
| mod-geo-models | 摆一根骨头、文件坏了 | `client` `only_the_shown_bone_is_drawn`、`a_broken_file_is_reported_and_skipped` |
| mod-client-frame / 算视野的事件 | 缩到一半 | `client` `a_mod_halves_the_fov` |
| mod-client-frame / 整屏效果 | 开和关 | `client` `one_effect_at_a_time`、`screen_effects_compile`，画面看视图 |
| mod-recipes / 换成另一种物品的配方 | 附带的数据跟着走、要两件材料 | `sim` `transmute_keeps_the_tag`；模组的 `dyeing_keeps_the_tag` |

没写程序名的都在 `warbornrenewed`。引擎里原来的 `all_models_load`、`warborn_ingredients` 分别成了 `everything_is_there`、`ingredients_exist`，
多查了配方的条数。`game_mods.rs` 里"头上不是夜视仪时按键什么都不变"搬进 `goggles_down_and_up`、`jammer_on_and_off`。
`crates/` 里拿 WarBorn 的衣服当样品的测试（盔甲架、联机看别人）换成屠宰工艺的围裙、手套。

## 顺带变的

- Shift 点能把任何护甲穿上，原来只有 WarBorn 的行（草帽、屠宰工艺的衣服不行）。照 26.3 `InventoryMenu.quickMoveStack`。

## 变异检查

- 夜视仪不翻下来也算戴着（不看开关那一位）：`goggles_down_and_up` 失败。改回后通过。

## 视图

调试版客户端离屏截了五张：穿一整套的人（前、后）、物品栏里的人、第一人称、夜视仪放下（白光管的三筒画面）。模型、贴图、整屏效果都对。
盔甲架上穿着的和举起望远镜的画面没截，记在 debt.md。
