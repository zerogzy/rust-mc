# 审查和验证记录

## 没有实现时的测试（任务 1.2）

提交 `930801c53`（只有签名和测试），CI 运行 52808146878：release 编译通过，测试 34 个失败，全是新写的，原有的都通过。

| 测试程序 | 失败 | 原因 |
|---|---|---|
| `client`（`scenario_net_maps`） | 8 | 没有探险地图的物品；`unlimited` 没存；标记没有贴图 |
| `server --test scenario`（`net_maps`） | 7 | 物品带的标记没发；图外的标记没画在边上；没有 `player_off_limits` |
| `vanilla_extra --test scenario` | 19 | 没有探险地图的物品 |

`vanilla_extra` 的 19 个都停在「没有物品」，找结构、轮廓这些后面的断言在这一次里没有走到。

## 源码对照（任务 2.5）

只读子代理对照 design.md 列的 26.3 类。原版宝箱和交易给的地图，找到哪座结构、做出来时画成什么样，都没有不同。

| 意见 | 处理 |
|---|---|
| 没有编号的地图拿在手里也展开成纸，原版只画物品图标 | 改：`camera.rs` 看编号；补场景「没有编号的地图」 |
| 没有编号的地图不能用空地图复制，原版可以；放大则要有编号 | 改：`rules.rs`；补场景 |
| 扫描时算到的、最后没选中的更远那座没有记成找过，原版 `tryAddReference` 边扫边记 | 改：`locate_unclaimed_structure` 收认领的闭包；补场景 |
| 标记的先后、重复的键、编号从 1 起、比例大于 4、没有的目标、图不记维度、256 上限、锁图抄标记、Curios 的格子 | 不改，记在 `debt.md`：玩家正常玩碰不到，或者早就有 |

CI：没有这三处修改时运行 52816545831（`be3f7d8f4`）、有这三处和补的测试时运行 52825049943（`799c1035e`），release 和测试两个 job 都通过。

## 场景对照表

测试在四个地方：`net_maps`（`crates/server/tests/scenario/net_maps.rs`）、`scenario_net_maps`（`crates/client/src/`）、`exploration_maps` 和 `exploration_maps_jar`（`mods/vanilla_extra/tests/scenario/`）。

| 规格 | 场景 | 测试 |
|---|---|---|
| `map-sync` | 目标在图里 | `net_maps::目标在图里`、`目标的种类` |
| | 目标在图外 | `net_maps::目标在图外` |
| | 人走得很远 | `net_maps::不限距离的图走得很远`、`走出图外` |
| | 展示框里 | `net_maps::展示框里的目标`；`scenario_net_maps::每种标记的贴图和进不进展示框` |
| | 存盘再开 | `scenario_net_maps::不限距离和物品上的标记随存档` |
| `vanilla-extra-maps` | 没有编号的 | `exploration_maps::sixteen_kinds`；`scenario_net_maps::装了模组有十六种探险地图`、`没有编号的地图在手里不展开`、`探险地图的提示框` |
| | 拿在手里 | `scenario_net_maps::第一人称手里展开探险地图`、`拿着探险地图画地形`；`exploration_maps::sent_with_a_map_number` |
| | 展示框 | `exploration_maps::framed_map_fills_the_block`；`scenario_net_maps::展示框里的探险地图占满一格` |
| | 没装模组 | `scenario_net_maps::没装模组就没有探险地图` |
| | 制图台 | `cartography.rs` 里用探险地图的几条；`scenario_net_maps::原料格里探险地图的图交给界面` |
| | 工作台 | `exploration_maps::crafting_with_empty_maps_copies`、`crafting_with_paper_does_not_zoom` |
| | 没有编号的也能在工作台复制 | `exploration_maps::unnumbered_maps_copy_but_do_not_zoom` |
| | 指着最近的村庄 | `exploration_maps_jar::points_at_the_nearest_village` |
| | 找不到就没有 | `exploration_maps_jar::unchanged_when_nothing_is_found`、`shipwreck_chest_without_treasure` |
| | 参数 | `exploration_maps_jar::zoom_and_decoration` |
| | 连着两次 | `exploration_maps_jar::twice_gives_two_villages` |
| | 就在村庄里 | `exploration_maps_jar::not_the_village_you_are_in` |
| | 没选中的也记上 | `exploration_maps_jar::the_farther_set_is_claimed_too` |
| | 为假 | `exploration_maps_jar::without_skipping_the_same_village` |
| | 存盘再开 | `exploration_maps_jar::claimed_villages_survive_saving` |
| | 和原版的算法一样 | `exploration_maps_jar::outline_of_a_fixed_map`、`outline_of_a_generated_world` |
| | 走过去以后 | `exploration_maps_jar::walking_there_draws_the_terrain` |

## 花的时间（任务 3.1）

`crates/bench_hooks/examples/exploration_map.rs`，release，占着 `e2e.lock` 和全部编译位子、钉 P 核跑一次。每行都从没算过的世界开始，种子和出发点写死在程序里。程序是合进 `bridge-hooks` 以前编的，找结构的代码没变。

| 找法 | 找 | 轮廓 |
|---|---|---|
| 结构没启用，50 圈 | 0.014 ms | — |
| 附近就有平原村庄，五个出发点（521 到 945 格外） | 21.9 到 59.9 ms | 35.9 到 60.7 ms |
| 一圈都没有，5 圈（121 格） | 985 ms | — |
| 一圈都没有，10 圈（441 格） | 3340 ms | — |
| 一圈都没有，20 圈（1681 格） | 12086 ms | — |

- 附近就有时，找加轮廓一共 73 到 98 ms，超过一刻（50 ms），每做出一张停一下。
- 「一圈都没有」是让找到的村庄都不算数量出来的最慢情形，每格 7 到 8 ms：看一格有没有起点时把整座村庄都拼了出来。50、100 圈没有量。
- 只有村庄启用，正常玩要走很多圈的是找少见的那种村庄，没有单独量。
- 处理：报了「要定」，规划会话定为照原版在一刻里做完，见 `debt.md`。

## 截图（任务 3.2）

用 `799c1035e` 的 CI 产物拍，`--offscreen --preset 上次`、种子 12345、只装 `vanilla_extra`，单人和专用服务端各一遍。先照 26.3 源码写下每张该是什么样，再逐张看。第一轮每遍 29 张；其中转身、展示框、40 种标记站错了地方，补拍一轮，每遍 14 张。四次运行脚本都没有出错，预设没动。

| 该是什么样 | 结果（单人、专用服务端一样） |
|---|---|
| 物品栏里 16 种地图各有各的图标，提示框是原版译名、没有编号 | 是 |
| 没有编号的拿在手里是物品图标；目标没有生成（藏宝图）时一直这样 | 是 |
| 平原村庄地图：棕黄的陆地、水的横纹、村庄标记；人在图里，走过的地方画上颜色 | 是 |
| 箭头每 22.5 度转一格 | 0 到 180 度九张各不相同，方向都对 |
| 走到 x = 2500 是边上的大点，x = 9000 是更小的点、还在边上，走回来变回箭头 | 是 |
| 夜里拿在手里变暗，标记也变暗 | 是 |
| 第二张指向另一座村庄 | 是 |
| 制图台：小图里有目标、没有箭头；加纸画叉、没有结果；加空地图出 2 张，编号一样 | 是 |
| 复制出来的和原来那张一样，在物品栏里叠成 2 张 | 是 |
| 展示框：占满一格，有村庄标记和框的绿标记，没有玩家的箭头；退远 3 格也在 | 是 |
| 40 种标记的贴图和次序照 `MapDecorationTypes`，换走再换回来一样 | 是 |

第一次补拍时一步只等 150 毫秒，箭头两张两张地一样。标记每 5 刻才发一次（和原版一样），等 700 毫秒就每步都转，不是错误。

## 统一审查（任务 4.1）

第 1 轮，只读子代理看 `0fb3ee8aa..HEAD`：没有必须改、应该改的。五条「可不改」：

| 意见 | 处理 |
|---|---|
| `sync/map.rs` 每刻给每个人的每张图把所有人的物品栏多扫一遍 | 不改，记在 `debt.md`：先比编号，绝大多数格子一次比较就过；原来也是这个量级 |
| 物品上写几千个标记时查重是平方的 | 不改，记在 `debt.md`：只有命令造得出 |
| `search_radius` 没有上限 | 不改，原版也没有，记在 `debt.md` |
| 没装模组、表里却给探险地图时，东西没有，图和认领留下了 | 不改，记在 `debt.md`：要数据包指名没有的物品 |
| 放大的图留着「不限距离」没有测试 | 不补：界面上放大不了探险地图，走不到 |

## 全量测试（任务 4.2）

- 合进 main `64793f20b`（物品数据改成经过方法读写、传送保持朝向）以后的 `c1d54a097`：本机那一半 209 条通过，0 失败，0 忽略；CI 见合并提交。
- 合物品数据时八处冲突都是同一行两边都改，照 main 的新方法重写，画面没有重截。
- 协议版本取 53.2。
