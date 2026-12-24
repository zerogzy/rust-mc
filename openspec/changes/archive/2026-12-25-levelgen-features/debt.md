# levelgen-features 欠下的事

`levelgen::feature` 只有算法，没有接进游戏。接的时候先看这一份。

## 没做的地物类型

读得进来、占着编号，放的时候什么也不做；`FeatureData::undone` 能列出碰到了哪些。

- 只放在地下的，归原版扩展模组：ore、scattered_ore、geode、large_dripstone、speleothem、speleothem_cluster、monster_room、fossil、sculk_patch、spring_feature、lake、underwater_magma、multiface_growth、root_system、waterlogged_vegetation_patch。岩浆湖、硫磺泉的地表那几个配置也归这一类。
- 主世界的群系用不到的：block_pile（只有村庄用）、bonus_chest、fill_layer、void_start_platform，和下界、末地的 chorus_plant、delta_feature、end_gateway、end_island、end_platform、end_podium、end_spike、huge_fungus、netherrack_replace_blobs、projected_random_patchy_square、random_neighbor_spread、replace_single_block、single_block_pillar、stepped_column_cluster。
- 类型做了、但配置只在地下的（如洞穴藤蔓、繁茂洞穴的苔藓）照名单跳过，名单在 `decoration.rs` 的 `UNDERGROUND`。

## 和原版的差别

1. 放完以后的事不做：`scheduleTick`、`markPosForPostProcessing`（水往下流、树叶重算距离、悬空的沙子掉下来）。
2. 方块实体的内容不给：蜂巢里的蜂、可疑的沙子的战利品表。模板里带数据的方块只放方块本身。
3. 方块自己的规则（能不能放、随邻居变形）只搬了地物会放的和地表会有的方块，见 `block_rules.rs` 开头的清单。别的方块总能放、不变形。火放下时不重算 `age`。
4. 散列完全相同的两个位置撞进同一个变成树的桶时，Java 看对象地址定先后，每次运行都可能不同；这里固定。
5. 读到的亮度固定是天空光 15、方块光 0（design.md D5）。
6. 地物模板的处理器只支持一个 `minecraft:rule`，不支持 `position_predicate`，别的报错。官方地表的模板只用到这些。
7. 群系检查用在就地写的放置配置里，原版抛异常，这里当成不通过。
8. 3×3 个区块以外读到空气，原版会崩溃。

## 核对没覆盖的

- `moss_patch_ceiling`、`nylium_bonemeal`、`patch_soul_fire`、`spore_blossom` 在人造地形上一次也没放成，两种 `cave_vine` 没有改动方块。都是地下或下界的，不在范围里，顺带导出来的。
- 数据包没有真的试过，只用几个手写的文件测了别的命名空间、缺引用、不认识的类型。
- 整套装饰对的是"底层取法"的地形（地下实心）。

## 接进游戏时要做的

- 相邻区块怎么装饰（design.md D6），和原版的差别要用户点头。
- 方块名换成引擎的方块，和 `vanilla-terrain` 用同一张对照表。合回后查过（2026-12-25）：地表的地物和地表规则一共会放 138 种方块，引擎有 137 种，名字、属性和取值都和原版一样，可以按名字直接对；只缺 `suspicious_sand`（沙漠井底的 2 格），建议用 `sand` 代替，等用户定。原来这里写的"树、花、珊瑚的方块引擎里多半没有"是错的。引擎里这些方块的行为和原版一不一样没查。
- `Region` 用自己的方块编号和高度图，游戏里可以另写一个 `WorldGenLevel`。
- 装饰要用到周围一圈区块的地形和群系，流式加载的次序要跟着改。

## 没跑的

端到端、`bench_hooks` 和客户端跑分（`docs/冲刺.md`「2026-12-25 当天的做法」第 2 条）。客户端没有依赖这个 crate 的新代码。
