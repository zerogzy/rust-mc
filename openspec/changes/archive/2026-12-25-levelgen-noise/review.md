# 自查记录：levelgen-noise

没派审查子代理（`docs/冲刺.md`「临时例外」第 2 条），主代理任务做完后自查一次。

## 场景对照表

测试在 `crates/levelgen/tests/` 下，文件简写：n = `scenario_levelgen_noise.rs`，b = `scenario_levelgen_biomes.rs`，s = `scenario_levelgen_surface.rs`。

| 能力 | 场景 | 测试 |
|---|---|---|
| levelgen-noise | 顺序取数 | n `random_sequence` |
| | 按位置和按名字派生 | n `random_fork` |
| | 每个登记的噪声 | n `every_registered_noise`、`simplex_and_blended_noise` |
| | 全部噪声设置都读得进来 | n `all_noise_settings_load` |
| | 不认识的密度函数类型 | n `unknown_density_function_type` |
| | 没有这个 jar | n `missing_or_broken_jar`、`missing_data_names_the_file` |
| | 引用成环 | n `reference_cycle` |
| | 路由各项按单点 | n `router_by_value` |
| | 路由各项按体积 | n `router_by_volume` |
| | 和采样的先后、线程无关 | n `independent_of_order_and_threads` |
| | 每个方块和原版一致 | n `full_fill_matches_vanilla` |
| | 和原版去掉那几项后一致 | n `solid_fill_matches_vanilla`、`without_caves_fails_when_nothing_to_remove` |
| | 地下没有洞 | n `solid_has_no_caves_underground` |
| | 地表不低于完整取法 | n `solid_surface_not_below_full` |
| | 和整列生成的一致 | n `band_matches_whole_column`、`band_matches_where_surface_grows`；`src/chunk.rs` `jar_band_goes_down_to_solid_ground` |
| levelgen-biomes | 气候参数表 | b `climate_parameter_table` |
| | 单点查群系 | b `single_point_biome` |
| | 整个区块的群系 | b `whole_chunk_biomes` |
| | 方块位置的群系 | b `block_position_biome` |
| | 某处是否下雪 | b `cold_enough_to_snow` |
| levelgen-surface | 完整取法铺地表后 | s `full_surface` |
| | 底层取法铺地表后 | s `solid_surface` |
| | 特殊群系的地表 | s `special_biome_surface` |
| | 不认识的规则 | s `unknown_rule_type`、`unknown_condition_type` |
| | 世界底部 | s `world_bottom` |

实施中测试只加严，没有放宽：特殊群系那条加了"沼泽要有铺出来的水"，冰山只认 `frozen_ocean`；"和整列生成的一致"多比 500 个区块。

规格改了一处说明：「地下没有洞」原来写"初步地表高度以下"，没说清界线，写明是 `chunk_surface_level` 向下取整再减 8。预估高度没算三维噪声，直接拿它当界线，地表本身的起伏会算成洞；原版地表规则自己也用这条线。

## 变异检查

第一次编译完测试就全过了，所以每次只改坏一处、跑全部测试，看有没有失败，一共改了 17 处。

| 改坏的地方 | 失败的测试 |
|---|---|
| 群系并列时不看上一次的结果 | `whole_chunk_biomes` |
| 群系边界的抖动幅度 | `block_position_biome` 和地表 4 条 |
| 冰冻海洋的温度修饰 | `cold_enough_to_snow` 和地表 3 条 |
| 陡坡、冰山融化、冰山随机、次级深度、陶瓦条纹、水深、水面条件、石柱公式 | `solid_surface`，多数还有 `full_surface`、`special_biome_surface` |
| 只算一段：石柱冰山不往上留够 | 一开始没有测试失败，补了 `band_matches_where_surface_grows` |
| 只算一段：顶上不放宽 | `band_matches_whole_column` |
| 只算一段：底下不放宽 | 一开始没有测试失败，补了 `jar_band_goes_down_to_solid_ground` |

没抓到、也不用补的三处：切片三个轴的先后（结果一样，只影响快慢）；冰冻修饰的阈值 0.8 改成 0.7、石柱顶的 24 改成 23（对照数据里没有落在这一点差别上的位置，两个数已对着原版源码核过）。

## 通读

- 坏数据：不认识的类型、缺文件、缺字段、成环都返回错误，带文件名；样条没有点、`clamp` 上下界反了、`interval_select` 个数不对也是错误。
- 卡死：`find_top_surface` 的步长要求是正数；引用成环在读的时候就拦下。
- 丢数据：不写任何文件，没有接进游戏。
- 照原版的数值：随机数、噪声、路由、群系、方块都是逐位或逐个和官方代码导出的比，不另做抽查。
