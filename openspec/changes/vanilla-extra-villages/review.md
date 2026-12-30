# 审查和检查记录

## 场景对照表

规格 `vanilla-extra-villages`：

| 场景 | 测试 |
|---|---|
| 装和不装 | `mods/vanilla_extra/tests/scenario/villages_jar.rs` `with_and_without` |
| 五种都找得到 | 同上 `five_kinds_found` |
| 和原版的区块一样 | `mods/vanilla_extra/tests/scenario/jar_villages.rs` 六个：起点 `jar_villages_near_origin_match_vanilla`、片 `jar_village_pieces_match_vanilla`、方块 `jar_village_blocks_match_vanilla`、种子 `jar_village_loot_seeds_match_vanilla` 和 `jar_village_loot_seeds_with_features_match_vanilla`、数据落在方块实体上 `jar_village_block_data_sits_on_block_entities` |
| 僵尸村庄 | `villages_jar.rs` `zombie_village` |
| 老世界装上 | `crates/world/tests/scenario/vanilla_structures_data.rs` `old_world_then_villages` |
| 第一次打开 | `crates/server/tests/scenario/village_chests.rs` `第一次打开`；专用服务端 `dedicated_world/village_loot.rs` `村庄的箱子和单人一样` |
| 存盘再开 | `village_chests.rs` `存盘再开` |

规格 `vanilla-structures` 改过的两条需求：

| 场景 | 测试 |
|---|---|
| 数据包的结构集启用，官方的不启用 | `crates/world/tests/scenario/vanilla_structures.rs` `pack_sets_enabled_official_not` |
| 坏文件不挡住世界 | 同上 `broken_file_does_not_block_world` |
| 没有包时不读 | 同上 `no_packs_no_structure_data` |
| 模组点名官方的结构集 | `vanilla_structures_data.rs` `named_official_sets_enabled`；从登记处点名 `crates/sim/tests/scenario/world_generator.rs` `mod_names_official_structure_sets` |
| 方块和模板一致 | `vanilla_structures.rs` `blocks_match_template` |
| 引擎没有的方块 | 同上 `unknown_blocks_are_skipped` |
| 跨区块的片不断开 | 同上 `piece_across_chunks_is_whole` |
| 泡在水里的方块 | `vanilla_structures_data.rs` `waterlogged_in_water` |
| 地物片 | 同上 `feature_piece_placed_once` |
| 箱子带战利品 | 同上 `chests_carry_loot` |

上面的测试在 CI 52684155580（`c7f9afd08`）全部通过，两个 job 都成功。

## 截图：原版该显示什么（拍之前写）

从官方 26.3 jar 的 `data/minecraft/structure/village/` 数出来的，不凭印象。僵尸化只换房子、中心和路的模板，地形一样。

每种村庄都查：

1. 中心有且只有一个中心片，里面有一口钟（僵尸化的针叶林中心两个模板里有一个没有钟）。
2. 路从中心往外接，贴着地面走，跟着坡起伏；房子的门对着路。
3. 房子底下没有悬空，也没有埋进土里：坡上的地基往下填、上方挖开。
4. 每栋房子有光源（火把或灯笼），床是成对的两格，箱子、工作方块朝向和模板一致。
5. 农田是耕地、水、作物相间，作物长在耕地上，没有掉成物品。
6. 路边有灯柱、树、干草堆这类单独的小片，都立在地上。
7. 没有露出来的拼图方块、结构方块；没有整块缺掉的方块。
8. 台阶、楼梯、栅栏泡在水里的是含水的，水里没有方形的空洞。
9. 晚上：火把、灯笼亮着，照到地面和墙上。

各种村庄自己的：

| 村庄 | 路 | 灯 | 床 | 其他看得见的 |
|---|---|---|---|---|
| 平原 | 土径 | 灯柱上四面墙上的火把 | 白、黄 | 干草堆、麦田；中心四种里两种有水 |
| 沙漠 | 不是土径（模板里一格都没有），是沙石类 | 火把 | 黄绿、绿、青 | 中心三种都有水，箱子多 |
| 热带草原 | 土径，路上的片里带小块麦田、西瓜茎 | 火把 | 橙、红 | 金合欢木和彩色陶瓦的房子 |
| 雪原 | 土径 | 灯笼（房子里外都多） | 蓝、白、红 | 熔炉多；中心三种里没有水 |
| 针叶林 | 土径 | 火把 | 紫、蓝 | 营火、南瓜；路边有大石块这类小片 |
| 僵尸村庄 | 同所在的种类 | 房子里一个火把都没有（雪原连灯笼也没有） | 同所在的种类 | 一扇门都没有；墙、屋顶、窗户里夹着蜘蛛网；平原、热带草原、雪原、针叶林剩下的玻璃板是棕色的；平原、针叶林的圆石八成是苔石；针叶林的营火是灭的；麦田里混着别的作物（平原是胡萝卜、马铃薯、甜菜根，沙漠是甜菜根、西瓜茎，热带草原是西瓜茎，雪原是马铃薯、胡萝卜，针叶林是南瓜茎、马铃薯） |

僵尸村庄那一行来自 `data/minecraft/worldgen/processor_list/zombie_*.json`。两种例外：平原的会经 `streets/turn_01` 接上普通的
`plains/houses` 池，那几栋的门和火把留着；雪原的三个中心片没有处理器，火把、灯笼留着。
村民、铁傀儡、猫、牲口：引擎已经有的生物该出现，没有的按 `debt.md` 不出现。
