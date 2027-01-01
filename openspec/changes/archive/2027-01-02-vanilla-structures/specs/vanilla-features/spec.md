## MODIFIED Requirements

### Requirement: 原版世界里有地表的地物

预设 `minecraft:normal` 生成的每一列 SHALL 是：放地物之前的地形，加上自己和周围八个区块的改动清单（「边界上的树不长在邻居的树冠底下」去掉的除外）。区块的清单是在没装饰过的地形上照原版 26.3 `applyBiomeDecoration` 装饰它一遍改动的方块，只在地下的地物里只做深暗之域的 `sculk_patch_deep_dark`。方块按名字和全部属性对到引擎的方块（两边的默认值不一定一样：原版的珊瑚默认含水），`suspicious_sand` SHALL 对成 `sand`。

`vanilla-terrain`「原版主世界的方块」「高度接得上」说的是放地物之前的地形；生成器设置写 `"features": false` 时 SHALL 得到它。

#### Scenario: 和手算的一致

- **WHEN** 用种子 12345，在森林、丛林、雪原、暖海、沙漠各取一个区块，由游戏生成；另外直接用 `levelgen` 算周围的地形、九张清单和它们各自排在前面的邻居的清单，按「边界上的树不长在邻居的树冠底下」去掉该去掉的，再按「清单怎么叠」叠起来
- **THEN** 两边从 y = −64 到 319 逐方块相同；森林和丛林的有树干和树叶，暖海的有珊瑚或海草

#### Scenario: 雪和冰

- **WHEN** 生成一个整个是雪原的区块，和一个冻河或冻洋的区块
- **THEN** 雪原的区块里，头顶没有东西的草方块上面都有雪层，而且这些草方块的 `snowy` 是 true；冻河或冻洋的区块在 y = 62 有冰

#### Scenario: 不改地下

- **WHEN** 比上面五个区块有地物和 `"features": false` 两种结果
- **THEN** 每一格地面往下 32 格起，直到世界最底下，完全相同

#### Scenario: 可疑的沙子

- **WHEN** 对照 `minecraft:suspicious_sand`
- **THEN** 得到引擎的 `sand`，没有警告
