# 审查记录

## 场景对照

下表各文件在对应包的 `tests/scenario/` 下。

| 场景 | 包、文件 | 测试 |
| --- | --- | --- |
| 和拼出来的一样 | world / structure_search.rs | ids_match_assembled_starts、set_pick_matches_assembled_start |
| 深度 0 的没有 | 同上 | zero_size_is_not_found |
| 找的时候不建起点 | 同上 | search_builds_no_starts |
| 去过的区块（原来有、原来没有该集） | sim / commands_structure.rs | locate_nearest |
| 和原版找到的一样 | vanilla_extra / jar_coded_structures.rs | jar_locate_matches_vanilla |
| 沉船方块和原版一样 | 同上 | jar_shipwreck_blocks_match_vanilla、jar_coded_starts_match_vanilla |
| 箱子和原版一样 | 同上 | jar_shipwreck_chests_match_vanilla |
| 和先后无关 | 同上 | jar_shipwreck_does_not_depend_on_order |
| 埋藏的宝藏和原版一样 | 同上 | jar_buried_treasure_matches_vanilla、jar_coded_starts_match_vanilla |
| 旁边是水、没有合适的底 | levelgen / buried_treasure.rs | buried_treasure_next_to_water、buried_treasure_without_suitable_block_places_nothing |
| 放一条沉船 | sim / commands_structure.rs | place_shipwreck_and_buried_treasure |
| 数据包的结构集启用，官方的不启用 | world / vanilla_structures.rs | pack_sets_enabled_official_not |
| 坏文件不挡住世界 | 同上 | broken_file_does_not_block_world |
| 没有包时不读 | 同上 | no_packs_no_structure_data |
| 模组点名官方的结构集 | world / vanilla_structures_data.rs | named_official_sets_enabled |
| 还不支持的类型 | 同上 | unsupported_structure_type_has_no_start |
| 五个结构集、营地和原版一样、远古城市和原版一样 | vanilla_extra / jar_structure_sets.rs | five_sets、camps_match_vanilla、city_matches_vanilla |
| 远古城市里不刷怪、藏宝图 | 同上 | no_spawns_in_city、shipwreck_map_points_at_treasure |
| 点出哪种火、下面换掉、烧到人 | vanilla_extra / structure_blocks.rs | ignite、remove_soul_fire_base、jar_setblock_soul_fire_checks_base、jar_first_fire_damage、soul_fire_burns_mobs、soul_fire_touches_body_above_soul_sand |
| 挂着和立着、支撑没了 | 同上 | hanging_or_standing、waterlogged_lantern_leaves_source、jar_lantern_drops_once |
| 轴向、烫脚、生物也烫 | 同上 | basalt_axis、jar_hot_floor、magma_under_mobs |
| 幽匿斑块 | levelgen / tests/integration/jar_levelgen_features.rs | plants_and_small（两个原版序列共 64 段） |
| 装和不装、五种都找得到、僵尸村庄 | vanilla_extra / villages_jar.rs | with_and_without、five_kinds_found、zombie_village |
| 和原版的区块一样（五集全开） | vanilla_extra / jar_villages.rs | jar_villages_near_origin_match_vanilla、jar_village_pieces_match_vanilla、jar_village_blocks_match_vanilla、jar_village_loot_seeds_match_vanilla、jar_village_loot_seeds_with_features_match_vanilla |
| 老世界装上 | world / vanilla_structures_data.rs | old_world_then_villages |

## 源码对照

- 2.6：采纳宝藏越顶仍取种子（de295bd31）；采纳沉船标记遗漏无标签容器、拼图和实体遗漏、空模板高度、缺生成名单（3f9d95cf9）。命令路径先返回零种子，调用方在放置时重新取种子，故不重复消耗。非法标记模式仍跳过，不照搬原版抛异常，避免坏数据包中断生成。
- 3.4：采纳静止生物烫伤、灵魂沙上身体碰火、灯笼含水、命令放置灵魂火存活检查和岩浆块生成地面免火检查（aa940e12f）。五包测试通过。
- 3.5：局部生成和整城正序在区块（12，-15）有 18 格冲突。33ba60d32 让详查数据和摘要来自同一次原版生成，重导两次一致。逐格只接受正序，256 列各四段全部对上，含受次序影响的 57 段和 14 个容器的种子。

## 画面验收前的原版清单

种子 12345，单机默认线程与独立服务端各走一次。每处白天、夜间拍全景和近景。核对结构方向、相邻方块、光照、水面、缺面和缺材质。

- 海船在海床，木板、楼梯、栅栏连续，舱内含水，箱子朝向与船体相合。搁浅船陷入岸边，桅杆露出，船身不能整片悬空。
- 宝藏挖开沙层后是单箱，朝东，下有砂岩。开箱核对服务端容器和物品。
- 针叶林营地有羊毛遮棚、朝北的木桶和朝西的熄灭营火，营火没有火苗。
- 远古城市中心有完整的强化深板岩框，检查磨制玄武岩、悬挂的灵魂灯笼和幽匿脉络。灵魂火呈蓝色，两排火焰位置稳定，连拍八帧检查纹理变化、闪烁、穿插和漂移。

## 原版装饰次序对照

种子 12345，见 `mods/vanilla_extra/tests/data/structures-vanilla/order.txt`。以先装饰起点区块、再由近及远为准，每栏是与这一次相比不同的方块数 / 战利品种子不同的容器数。

| 起点区块 | 倒序 | z、x 升序 | x、z 降序 |
| --- | --- | --- | --- |
| 海中 -8,2 | 2 / 0 | 0 / 0 | 0 / 0 |
| 海中 11,10 | 0 / 0 | 0 / 0 | 0 / 0 |
| 海中 -9,35 | 7 / 0 | 0 / 0 | 7 / 0 |
| 搁浅 5,156 | 830 / 3 | 0 / 0 | 830 / 3 |
| 搁浅 -143,91 | 517 / 1 | 517 / 2 | 517 / 1 |
| 搁浅 114,-133 | 0 / 3 | 0 / 0 | 0 / 3 |

最后一条搁浅船在倒序下方块完全相同，三个容器的种子却都变了。确定性检查要同时核对方块和容器。

## 幽匿对照

三次导出地物的结果逐字节相同。与变更前相比，`features.zip` 只多两个斑块文件，原有的 237 个文件逐字节不变。`order.txt` 去掉深暗之域斑块的跳过标记，`positions.txt` 多两个种子对应的位置和下一个随机数；三者均来自官方 26.3。所有状态的六面碰撞标记都与整格碰撞箱判定相符。把生成阶段和写入范围的设置移进共用的 Region 后重导结构，全部文件逐字节不变。
