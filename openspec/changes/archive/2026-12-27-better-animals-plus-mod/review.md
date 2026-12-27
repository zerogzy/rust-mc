# 自查：better-animals-plus-mod

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| better-animals-plus / 十二种动物 | 数值和搬出来之前一样 | `betteranimalsplus` `numbers` |
| | 默认不装 | `modlist` `mod_loading` |
| better-animals-plus / 自然生成 | 五个气候带的名单 | `spawn_lists` |
| better-animals-plus / 掉落 | 皮毛照花色 | `drops_follow_the_coat` |
| better-animals-plus / 物品和配方 | 皮毛做皮革、烤肉；蛋扔出去能孵 | `recipes`、`eggs_hatch` |
| better-animals-plus / 行为 | 谁不用招惹就打人 | `who_attacks` |
| | 郊狼夜里露出凶相 | `coyote_prowls_at_night` |
| | 熊护崽 | `bears_guard_their_cubs` |
| | 骨头驯野狼 | `bones_tame_feral_wolves` |
| | 驯鹿不用鞍就能骑 | `reindeer_ride_without_saddle` |
| better-animals-plus / 模型和贴图 | 站在地上、贴图都有、夜里发亮的眼睛 | `client` `scenario_better_animals_plus` |
| entity-rendering / 发亮的眼睛 | 有眼睛和没有眼睛的 | `client` `scenario_better_animals_plus` |
| entity-types / 引擎原有的生物 | 编号和数值、短名、生成名单、计数长度 | `sim` `scenario_entity_types_builtin` |
| entity-types / 模组动物走引擎自带的行为 | 主动打人的、挨了打才还手的 | `sim` `scenario_world_rules_mobs`、`scenario_multi_player`（测试模组 `testwild`） |

## 看过的

- 引擎里按种类名写死的判断都换成了 `Spec` 里的数据，十二种的名字、物品、配方、模型在 `crates/` 里搜不到。
- 引擎的测试里拿它们当例子的，换成原版动物或 `testwild`；断言的行为没有放宽。联机骑乘那组原来骑驯鹿，换成牛：`Mobs::steer` 不看种类，测的是上下和控制权。

## 变异检查

冲刺里每个变更只挑最要紧的一处：去掉熊护崽，`bears_guard_their_cubs` 失败。其余记在 `debt.md`。

## 视图

调试客户端在平地上看 `mobs`、`ride`：十二种排开，模型贴图都在；骑驯鹿坐得住。
