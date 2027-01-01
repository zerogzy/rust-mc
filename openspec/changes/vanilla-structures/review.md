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
