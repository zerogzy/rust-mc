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
| 暂停时生成的村庄 | `crates/server/tests/scenario/integrated_server/village_paused.rs` `暂停时生成的箱子存盘再开` |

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
| 挨着水的方块 | 同上 `waterlogged_from_existing_neighbour`、`waterlogged_through_another_fence`、`own_water_does_not_waterlog` |
| 灌上水的营火和蜡烛 | 同上 `waterlogging_puts_out_fire` |
| 地物片 | 同上 `feature_piece_placed_once` |
| 箱子带战利品 | 同上 `chests_carry_loot` |

第 1 轮审查以后加的三个场景以外，上面的测试在 CI 52684155580（`c7f9afd08`）全部通过，两个 job 都成功。

## 源码对照（任务 2.5）

只读子代理对照 26.3 源码，六条不同，处理完才送统一审查：

| 意见 | 处理 |
|---|---|
| `block_pile` 没做，干草堆等不出来 | 做了 `BlockPile` |
| 同一种结构的几个起点的先后和原版不同 | `start_order.rs` 照 fastutil 的 `LongOpenHashSet` 算，和真的 jar 比过 3000 组随机数据 |
| `/place template` 的战利品种子没取自命令的种子 | 改了 |
| `/place` 盖在旧的方块实体上时留着旧数据 | 先清掉 |
| 营火灌上水还亮着 | 灌水时 `lit=false` |
| `/place` 不灌水 | 记进 `debt.md` |

## 统一审查第 1 轮（`origin/main...c7f9afd08`）

功能审查和稳定性能审查各一个子代理，只读。

| 意见 | 采纳 | 处理 |
|---|---|---|
| 必须改：单人的服务端两刻之间、暂停时收的列，箱子的数据要等下一刻才载入；这时存盘退出或那一列被卸掉，箱子永远是空的。结构带的生物一样 | 是 | `Level::again`、`Level::settle`：每次收完列马上载入。加测试 |
| 应该改：含水的测试只有"原来就是水源"，往旁边灌、排除自己写的水、营火蜡烛灭掉都没有测试 | 是 | 加测试 |
| 必须做：没有性能数字 | 是 | `bench.md`（任务 3.1、3.2） |
| 数据包自己的地物片不放，`debt.md` 没写 | 是 | 写进 `debt.md` |
| 两处注释过时 | 是 | 改了 |
| `structure_built` 少算内存 | 是 | `Built::bytes` 加上方块实体和单子 |
| `bake` 把写了的格子全放进集合 | 是 | 只放有方块实体数据的格子 |
| 存盘中途断电丢战利品；`generated.json` 写失败时战利品重出 | 只记 | 写的先后是原来就有的，要出磁盘错误或断电才碰得到，写进 `debt.md` |
| 结构的缓存不随人数变大 | 只记 | 大小是原来定的，写进 `debt.md` |
| `write_template` 占着缓存位时可能去生成邻居的地形 | 否 | 不会死锁、结果不变；只有区块边上能灌水的方块碰得到，先看 `bench.md` 的数字 |
| 模组 DLL 要重编，自带生成器的模组要改一处签名 | 是 | 写进合并说明 |

稳定性能审查写"数据和收列在同一刻里载入，在存盘之前"，没看到两刻之间那条路；以功能审查的为准，照代码核对过。

## 统一审查第 2 轮（`c7f9afd08..5a87cb843`）

一个只读子代理，功能和稳定性能一起审。没有必须改的，也没有要改实现的，照规则不再送下一轮。单人和专用服务端存盘、卸列、退出的每条路都跟过，
收列以后数据都已经载入。

| 意见（都是可选） | 采纳 | 处理 |
|---|---|---|
| 新测试的注释写的是旧的场景名 | 是 | 改注释 |
| 没有记下新测试在没修时会失败 | 是 | 见下面「变异检查」，审查开始以后跑完的 |
| 邻居在别的区块里那一支没有直接的测试 | 是 | 加测试 |
| `waterlogged_from_existing_neighbour` 可能超过 2 秒，没有注释说明 | 是 | 减少工作或者加注释 |

## 变异检查

场景测试没有在"没有实现"的提交上跑过（任务 1.3 原来的验证），用变异检查代替：在 `5a87cb843` 上改坏，推丢弃分支由 CI 跑，
失败的正好是该失败的，两个 job 里别的测试都通过。

| 改坏的地方 | 失败的测试 | CI |
|---|---|---|
| 地物片和模板不交错（`featured` 总是假） | `jar_village_blocks_match_vanilla`、`jar_village_loot_seeds_match_vanilla`、`jar_village_loot_seeds_with_features_match_vanilla` | 52691940985 |
| `Level::again` 不载入数据 | `暂停时生成的箱子存盘再开` | 同上（两处在不同的 crate，失败的测试不重叠） |
| 灌上水不灭火 | `waterlogging_puts_out_fire`（"放进原有的水里"） | 52692020874 |
| 模板自己写的水也算 | `own_water_does_not_waterlog`（"上面的水是模板自己写的，不算"） | 同上（各自的断言） |
| 不往旁边灌水 | `waterlogged_from_existing_neighbour`、`waterlogged_through_another_fence`、`own_water_does_not_waterlog`、`waterlogging_puts_out_fire` | 52692070032 |

没做变异的：点名启用、僵尸村庄、箱子第一次打开这几个，断言直接比启用的清单、方块和战利品，没有另外改坏了试。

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

## 截图：看到的

release 客户端 `--offscreen --preset 上次 --mods vanilla_extra`，种子 12345，2026-12-30。预设的修改时间前后没变，脚本 0 处出错。

| 走法 | 张数 | exe |
|---|---|---|
| 单人（服务端在自己的线程上），7 个村庄（平原两个，沙漠、热带草原、雪原、针叶林、僵尸热带草原各一个），俯视、街上、近看，白天和晚上 | 86：平原 13 加 12、沙漠 13、热带草原 13、雪原 13、针叶林 11、僵尸 11 | `5b246ba127ad`（第 1 轮审查的修正之前） |
| 专用服务端（另一个进程，QUIC，客户端从标题画面连过去），6 个村庄的钟、床、箱子，白天和晚上 | 39 | `5a87cb843`（修正之后） |

村庄不动，没有连拍。对照上面的单子，没有和它矛盾的：

- 1：平原、沙漠、热带草原、针叶林、僵尸村庄的钟在两种走法里至少一种拍到。热带草原那口钟前面挡着树叶，只从缝里看得见；
  雪原的钟专用服务端那张被灯笼挡住，单人的拍到了。
- 2、3：路跟着坡走，过水的地方是木板；没看到悬空或埋住的房子。平原的中心贴着山坡，靠坡那一侧挖开了。
- 4：床都是两格、颜色和表里一致（平原黄、沙漠绿和青、热带草原橙、雪原蓝、针叶林紫）；箱子在沙漠、热带草原、针叶林、僵尸村庄拍到，朝向房间里。
- 5：田里水、耕地、作物相间，堆肥桶在边上，没有掉出来的物品。热带草原和僵尸村庄有几块小田的水往外流了，见下面。
- 6、7：灯柱、干草堆、冰堆、牲口圈（里面有牛）都立在地上；没看到拼图方块、结构方块和缺的方块。
- 8：没看到水里有方形的空洞。含水由测试逐格对照，截图不是主要的证据。
- 9：晚上火把、灯笼亮着，照到墙和地面。
- 僵尸村庄：没有门和火把，屋顶、窗户里夹着蜘蛛网，晚上屋里是黑的；有一栋里站着僵尸村民。

没拍清楚的：专用服务端第 16 张（热带草原 `savanna_medium_house_2` 的床在画面外）、第 21 张（雪原的箱子在画面外）、第 34 张（床被僵尸村民挡住）、
第 35 和 36 张（僵尸村庄 `savanna_medium_house_2`，镜头卡在方块里，看不出东西）。这几处的方块由 `jar_village_blocks_match_vanilla` 逐格对照，没有重拍。
没拍：沙漠、平原、雪原、针叶林的僵尸村庄。

### 小田里的水往外流

热带草原村庄 (-1072..-1058, 110, -1539..-1526) 和僵尸村庄 (5125..5138, 78, -4097..-4083) 的田边有水流出来，两处都是路上的片
`crossroad_07`。原版也会：模板里的耕地湿度是 0，随机刻把它变湿时更新旁边的水，水没有被围住就开始流。原版走的是形状更新
（`LiquidBlock.updateShape` 排流体刻），引擎走的是邻居通知（`neighbor_changed` 排流体刻），看得见的结果一样。这是照源码对的，没有在原版里开同一个世界看。
