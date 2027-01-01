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
| 各种群系的区块、相邻区块依次装饰 | levelgen / tests/integration/jar_levelgen_features.rs | every_biome、neighbors_in_order |
| 和手算的一致、雪和冰、不改地下、可疑的沙子 | world / vanilla_features.rs | same_as_by_hand、snow_and_ice、underground_untouched、suspicious_sand_is_sand |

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

## 画面验收结果

5b65b0051，默认单机和独立服务端各 47 张（35 张主路线，12 张补拍）。两条路线全部逐张看过。海面视角只能看见木桩，水下侧面补拍能看清船体、舱口和水中的箱子；冰岸露出桅杆。挖开沙层后单箱向东，打开看到相同的铁锭、金锭、钻石、海洋之心等。营地正面有树挡住，补拍俯视的白色羊毛坡顶、木桶和熄灭的营火。城市全景较暗，可辨框架和幽匿，近景可见悬挂灯笼。两次各八帧，间隔 200 毫秒，蓝火的纹理逐帧变化，火焰没有脱离地面、闪现或平移。首轮专服没开接受转移，脚本进不了服；启用接受转移后用只装 vanilla_extra 的临时目录验收。

## 统一审查第一轮（f6ffe99b5 到 5b65b0051）

- 功能：宝藏和随后模板的先后及实体覆盖采纳（29feaba41）。命令漏抽模板种子采纳（46d384974，测试 a074d9629），更正 2.6 对调用方的判断。列表和其他地物纳入整组重放（0046afacf）。命中缓存时直接用已有起点（ddd9a96ec）。
- 补齐表里漏的六个地物场景；固定两组幽匿各 32 例（a074d9629）。旧存档不加兼容路径，1 月 1 日 23:10 提问后规划确认 A：已有世界深暗之域里玩家没改过的地方也会长出幽匿，玩家改动仍优先。
- 稳定性：拒绝非法实体位置和旋转（937e4e972）、生成群大小和总权重越界（26d1ae1ec）。重复标记只为末次复制原数据，写死的结构不空转遍历包围盒（46d384974）。缓存键加城市起点，重叠地物走普通装饰（0046afacf）。踩踏不重复查询中心（41e6a6f4e）。
- 范围外：保存生成记录和方块修改之间断电、排斥区长链递归为原有路径。截断的导出表在测试中立即失败是预期行为，未放宽。导出器写入错误另查。

## 统一审查第二轮（5b65b0051 到 a074d9629）

- 实体血量非数仍可进存档，采纳，检查嵌套实体数据（5ab87280c）。
- 城市清单可能遮住宝藏之后的模板；跨界列表的地物执行次数按片覆盖的区块计；命令每个区块先取模板种子再取记号种子。三项均采纳（6583d84a7）。f4c146b85 加两列三箱的命令用例，另以新缓存倒序生成 57 个受次序影响的段所在的列，和八线程结果一样只接受正序摘要。两座城的片同时覆盖一列时不共用缓存，回到逐列装饰。
- 灵魂土由并行的 soul-soil 登记，火焰弹的登记、使用和音效由 a82b7edf9 补齐。手持点火复用选型；发射器发射小火球属于投射物。
- 按规划决定 A，f4c146b85 核对已有装饰标记的深暗之域和森林按现行规则重建。预设地形关洞穴，不能假定城外的某一格必然有供斑块附着的空气或水源。成功放置与蔓延的逐格结果另由原版导出的 64 个场景验证。
- 导出工具检查写入错误（00511f9ef），再导出一次与仓库逐字节相同。

## 画面补查

只读复核指出树遮挡营地、城里太暗、火焰近景难看清基底。a074d9629 单机和独立服务端各补拍 28 帧。临时世界移开营地前的树干和叶子，看到白色坡顶入口、木桶和未点燃的营火。箱子东侧再挖一层，锁扣朝相机，下面是砂岩。冰岸近景看到桅杆根部嵌进岸里；镜头穿入实心地形的两张剔除，不拿它们判断船舱。城市加海晶灯照明，框架和脉络清楚。斜看火焰各八帧，间隔 200 毫秒，蓝色火纹在变，基底、上沿的幽匿和砖缝都不动。另用命令在脉络边放磨制玄武岩与岩浆块检查材质。累计各看 75 帧，其中各两段八帧连拍。精确朝向、种子和结构位置用逐格测试核对。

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
