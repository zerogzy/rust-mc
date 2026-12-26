# 自查

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| elytra-flight / 鞘翅照原版飞 | 和原版公式一样、潜行不刹车 | `sim/src/player.rs` `glides_like_vanilla`（每组都按和不按潜行各飞一遍） |
| elytra-flight / 飞到没加载的地方等着 | 低空停住再接着飞 | 同上 `low_flight_waits_at_unloaded_land` |
| creative-breaking | 砍大树 | `sim/tests/machines.rs` `trees_grow_and_topple` |
| game-mode-switcher / F3 加 F4 切模式 | 先选中哪个 | `client/src/gui/modes.rs` `starts_from_the_previous_mode` |
| | 换过以后先选中上一个 | 同上 `opens_with_permission_only` |
| | 再按 F4 选下一个 | 同上 `f4_goes_around` |
| | 鼠标指着选 | 同上 `mouse_selects_only_after_it_moved` |
| game-mode-switcher / 切模式要有命令权限 | 不允许作弊的世界 | 同上 `opens_with_permission_only`（界面打不开；聊天栏那行提示没有测试，看代码） |
| game-mode-switcher / 原版没有的快捷键去掉 | 旧设置文件 | `client/src/options.rs` `removed_acts_are_skipped` |
| vanilla-crafting / 合成配方照原版 | 原版没有的配方、缺料不顶替 | `sim/src/rules.rs` 的合成测试 |
| vanilla-crafting / 烟火之星的原料照原版 | 苦力怕形、以前顶替用的料 | 同上 |

鞘翅的参照数是照原版公式另写一份独立算出来的，不是从本项目的输出抄的。

## 改了的断言

都是以前断言了非原版行为、照用户 12-26 10:40 的决定改的：

- `machines.rs` `trees_grow_and_topple`：创造模式砍"至少掉 3 份"改成一份不掉。
- `rules.rs`：鞘翅能合成改成合不出；烟火之星的木炭改成合不出，形状改用苦力怕的头。
- `gui/jei/recipes.rs` `every_recipe_is_listed`：烟火之星的示例"至少 7 种"改成正好 6 种（少的是用荧光墨囊、木炭的，多了苦力怕的头），并断言列表里没有用木炭、荧光墨囊的。
- `player.rs` `edge_tests`：飞到没加载的边上提前减速，改成不减速、进去以后停住。

## 自查时改的

- 去掉两个按键操作以后，旧 `options.json` 里存着它们的名字，整份设置会读不出来。读设置时改成跳过认不得的键。
