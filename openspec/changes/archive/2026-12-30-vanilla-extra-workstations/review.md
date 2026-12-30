# 审查记录

## 场景对照

W = `mods/vanilla_extra/tests/scenario/workstations.rs`，J = 同目录 `workstations_jar.rs`（要官方 jar，本机跑），S = `crates/sim/tests/scenario/vanilla_extra_workstations.rs`，C = `crates/client/src/scenario_vanilla_extra.rs`。

| 需求 | 场景 | 测试 |
|---|---|---|
| 九种工作方块 | 名字和状态 | W `names_and_states` |
| | 数值 | W `numbers` |
| | 不装就没有 | S `absent_without_the_mod` |
| 放置和形状 | 朝向 | W `placed_facing_the_player` |
| | 砂轮的三种贴法 | W `grindstone_three_ways` |
| | 形状 | W `shapes` |
| 挖掉和合成 | 掉自己 | J `each_drops_itself` |
| | 要镐的 | J `stone_ones_need_a_pickaxe` |
| | 用对工具挖得快 | W `right_tool_is_faster` |
| | 合成得出来 | J `craftable` |
| 烟熏炉和高炉 | 快一倍 | W `twice_as_fast` |
| | 比较器 | W `comparator_reads_the_slots` |
| | 不收的不烧 | W `refuses_the_wrong_things` |
| | 和原版的配方一致 | J `cooks_exactly_the_vanilla_recipes` |
| | 右键开界面 | W `right_click_opens_the_furnace_screen`、C `jar_smoker_and_blast_furnace_titles` |
| | 冒烟 | W `lit_ones_smoke`、`no_furnace_crackle_while_burning` |
| | 存了再读 | C `half_done_blast_furnace_survives_saving` |
| 讲台的状态 | 空讲台 | W `empty_lectern_swallows_the_click` |
| | 主手空着 | W `empty_hand_leaves_the_lectern_to_the_off_hand` |
| | 信号 | W `lectern_signal` |
| | 比较器读空讲台 | W `comparator_reads_nothing_from_an_empty_lectern` |
| 没有界面的工作方块 | 右键 | W `right_click_without_a_screen` |
| 敲钟 | 哪几面响 | W `which_sides_ring` |
| | 红石敲 | W `redstone_rings_once` |
| | 客户端预测 | W `prediction_does_not_tell_the_mods` |
| | 听的把钟拆了 | W `a_listener_may_remove_the_bell` |
| 钟的墙 | 少一边、多一边 | W `bell_follows_its_walls` |
| 看得见 | 贴图读得到 | C `jar_workstations_have_textures` |
| | 截图 | 脚本 `workstations.json`，结果写在下面 |

「主手空着」「少一边、多一边」两个测试是主代理写的，写测试的子代理照规格和 26.3 源码独立核过，都对，建议补了火把那一步。

## 统一审查第 1 轮（`b23639d0d..c78154968`，2026-12-30）

功能审查：

1. 必改，采纳：烟熏炉、高炉没标 `has_analog_output_signal`，比较器读到 0。改了，加场景「比较器」。
2. 该改，采纳：测试辅助 `opened()` 传的是副手，「不开界面」的断言永远不会失败。交给写测试的子代理改成主手。
3. 可不改，采纳（只加测试）：砂轮的测试每次点的面和看的方向都一致，加一个不一致的。
4. 可不改，采纳：比较器读空讲台原版是 0，原来会读到弱信号 15。加场景「比较器读空讲台」。
5. 可不改，不改实现：挖掉通电的讲台不更新下面一圈，只有 `/setblock` 弄得出来，记进 debt.md。
6. 可不改（怀疑）：和稳定性能审查第 1 条是同一件。
7. 范围外：`rules/jar.rs` 一处注释过时，顺手改了。

稳定性能审查：

1. 必改，采纳：客户端预测时也发 `BellRing`，单机里一次右键处理两次。只在服务端发，加场景「客户端预测」。
2. 可不改，采纳：听钟响的模组把钟拆了，红石那条路又把钟写回去。加场景「听的把钟拆了」。
3. 可不改，不改实现：卸掉模组丢炉子里的东西，和别的模组方块一样，记进 debt.md。
4. 可不改（怀疑），不改：装着 vanilla_extra 的旧世界，结构里原来跳过的这些方块会出现。这正是要的效果，存档变化不算问题。
5. 范围外：`ComposterExtract` 可能也在客户端预测时发，客户端要用它的结果，留到 `village-blocks` 查。

## 统一审查第 2 轮（`c78154968..156e36d19`，2026-12-30）

一个子代理审功能和稳定性能两方面，没有必改的，第 1 轮采纳的都改对了。

1. 可不改，不采纳：听钟响的模组把钟换了朝向、还是钟时，`powered` 没写上，下次邻居变化会再响一次。现在没有这样的模组，为它加分支不值得。
2. 可不改，采纳（只改文档）：design.md 没写比较器的标志。D1、D2 各补一句。
3. 可不改，不改：修 `BellRing` 的提交和它的测试分在两个提交里，提交说明写明了，不改历史。

采纳的只改文档，审查通过。

## 源码对照（任务 2.5，2026-12-30）

只读子代理对照 26.3 源码，看了九种新方块和已有的堆肥桶、木桶、切石机、炼药锅、床、钟。新方块除下面两条都一样。

这个变更里改了的：

- 讲台主手空着时吞掉了点击，原版是 `PASS`、轮到副手。改了，design.md 原来写错的一句也改了。
- 讲台的光照没有按形状挡（`useShapeForLightOcclusion`）。`BlockBehaviour` 加了这个方法。
- 钟没有 `updateShape`：双墙的少一边会掉下来。改了，补了场景「少一边、多一边」。

早就有的，放到后面的 `village-blocks` 变更：

- 床的 `occupied` 从来不改；没有把村民赶下床。
- 漏斗、投掷器放不进堆肥桶；没堆满的堆肥桶下面的漏斗会吸走桶里的掉落物；漏斗抽骨粉多一声；骨粉掉的位置不对；`/setblock` 放的 7 级不会变 8 级；粒子的位置。
- 木桶、发射器、投掷器、活塞、侦测器、合成器点着方块放时朝向不对（原版用没有调过次序的视线方向）。
- 木桶、箱子几个人同时开时的声音，木桶的 `open`。

不在这条线做：炼药锅的玻璃瓶（药水那条线）、水下的岩浆桶和细雪桶、洗潜影盒的声音、着火的生物进炼药锅；床头在世界边界外。

没有查实的：熔炉的噼啪声客户端和服务端可能各放一次；换掉炉子里的原料时进度清不清零。

## 截图：先写下原版 26.3 该是什么样

照 26.3 的模型、方块状态文件和 `animateTick`，看图之前写的。脚本是 `workstations.json`，跑法 `client.exe --mods vanilla_extra --ui-test script:<这个文件> --offscreen --preset 上次`。

1. 制图台：四面不一样，顶上摊着地图；制箭台：浅色木板，顶上一个靶子，侧面有箭和弓；锻造台：深色铁顶，下面是木头，侧面挂着锤子、钳子。三种都是整格。
2. 织布机：朝北那面有线轴和布，顶上是两根横梁。
3. 酿造台：中间一根细的烈焰棒，下面三块石底座，没有瓶子；整格里大半是空的，看得见后面的墙；冒细小的烟。
4. 烟熏炉：没点着的正面炉口黑，点着的炉口有火光；顶上中间冒烟，没有火苗。
5. 高炉：没点着的正面暗，点着的炉口橙色；正面外面冒烟，没有火苗。
6. 讲台：底座、立柱、斜的台面，台面低的一边朝着 `facing`，四个朝向各转 90°；没有书。
7. 砂轮：落地的轮子在两条木腿上面，贴墙的腿伸向墙，吊着的腿在上面。
8. 夜里：点着的两个炉子照亮周围（13），酿造台自己只有 1，几乎不亮。
9. 快捷栏里九个图标：六种整格的、讲台、砂轮是立体的方块；酿造台是平的物品贴图（原版 `item/brewing_stand`）。
10. 连拍 8 张：烟在动、在往上飘，炉子的贴图不闪。

### 看图的结果（2026-12-30，CI 编的 `c78154968` 客户端，单机、服务端在自己的线程上，每张都看过）

跑了两遍。第一遍 15 张里，俯看的一张人掉下去了只拍到草地，连拍没对着点着的高炉；改了脚本的站位重拍 15 张。

| 条 | 图 | 结果 |
|---|---|---|
| 1 | 01、12、13 | 对。制箭台的靶子在侧面，顶上是弓、箭和羽毛：上面第 1 条写错了，jar 的 `fletching_table.json` 就是这样贴的 |
| 2 | 01、12 | 对 |
| 3 | 01、12、14 | 对 |
| 4、5 | 01、02～09、12 | 对，没有火苗 |
| 6 | 11 | 对，四个朝向各转 90° |
| 7 | 10 | 对。贴墙的正对着看，腿朝墙的一段被轮子挡住 |
| 8 | 14、15 | 对，酿造台附近不亮 |
| 9 | 01 | 对 |
| 10 | 02～09 | 对，三处的烟都在往上飘，炉子不闪 |

独立服务器没有另外跑图：这个变更没有动联机协议和实体。审查第 1 轮以后的改动（比较器、`BellRing`）不影响画面，没有重拍。
