# 欠账

## 要用户定的

1. **旧键要不要整个忽略。** 26.3 不认 1.21 的 `conditions`、`functions`，现在只忽略试点 jar 用到的四种（`survives_explosion`、`block_state_property`、`set_count`、`explosion_decay`）；旧键里的 `match_tool` 照旧算，别的种类照旧整张表不掉、写警告，因为 `mod-resources`「方块战利品表」的场景断言了这两样，放宽场景要用户同意。照 26.3 应全部忽略：窗户 jar 那 34 张 `match_tool` 的表会变成空手也掉。
2. **方块表要不要支持 `minecraft:random_chance`。** 引擎已经会算（实体表、全局修改器里能用），方块表里不开，也是因为上面那个场景写着"用了 `random_chance` 的方块表不掉东西"。
3. **只有高炉、烟熏炉配方的材料要不要并进熔炉。** 游戏里熔炉只留一种，jar 的 `minecraft:blasting`、`minecraft:smoking` 现在跳过、写警告。原版的惯例是同一种材料另有 `smelting` 配方，试点 jar 里没有烧炼配方。

## 冲刺后要改的现有规格

- `mod-resources`「合成配方」正文"其他类型的配方 SHALL 跳过"：切石、熔炉、营火和模组登记的类型现在会加载。场景都还成立。
- `entity-types`「掉落」正文"本变更不读模组实体的战利品表"：现在读。场景都还成立。

## 没做的（design.md Non-Goals）

1. 产出带数据组件的配方。
2. 高炉、烟熏炉、锻造台、酿造台、`crafting_transmute`、`crafting_special_*` 的配方：跳过，写警告。
3. 烧炼配方的 `experience`：读了不用，引擎没有经验。
4. 自定义配方类型不进配方书和配方查看界面，不同步到客户端。
5. 战利品函数里和附魔、组件、地图、药水、旗帜、书有关的，`filtered`；条件里 `entity_properties`、`location_check`、`weather_check`、`time_check`、`damage_source_properties`、`neoforge:can_item_perform_ability` 等；条目里 `dynamic`、`slots`：用到的表写警告、不掉东西。
6. 数值提供器只做 `constant`、`uniform`、`binomial`、`from_float`、`from_int`、`add`、`mul`、`min`、`max`、`sub`。
7. 条件、函数、数值、表写成注册表引用的写法（`predicate/`、`item_modifier/`、战利品表标签）。
8. `neoforge:conditions`：带它的配方、战利品表、修改器跳过，写警告。
9. 箱子、钓鱼、礼物这类战利品表没有掷的地方，只能被嵌套和 `neoforge:add_table` 引用。

## 实现里已知的差别

- 嵌套和 `add_table` 引用的表只在模组 jar 里找；引用原版的表（例如 `minecraft:blocks/dirt`）写警告、不掉。
- 背包熔炼卡、煎锅、烤架这些借用熔炉或营火配方的机器只认原有的配方，不认 jar 的。
- 走引擎特殊掉落的方块（潜影盒、动态树的树枝、蒸笼、几种食物模组的容器）不经过战利品表，也不过全局修改器。
- 墙上的火把、告示牌这类在原版和立着的共用一张表，这里全局修改器看到的表 id 是方块自己的名字（`minecraft:blocks/wall_torch`）。
- 配方查看界面的切石、营火两类按创造模式搜索页里的物品逐个列（本来就这样），材料不在任何物品页里的模组配方查不到，机器里照样能用。
- 坏数据写成几亿次、几亿个时最多算 10000；原版会一直算下去。
- `priority` 一样大的修改器 26.3 不定先后，这里按 id 排。
- 没有审查子代理、没有源码对照、没有逐组跑分（`docs/冲刺.md` 的临时例外）。
