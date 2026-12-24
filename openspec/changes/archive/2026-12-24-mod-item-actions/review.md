# mod-item-actions 自查

照 `docs/冲刺.md` 的例外，不派审查子代理，主代理自查一次。

## 场景对照表

规格 10 个需求、45 个场景，每个一条测试。测试文件：
- use = `crates/client/src/scenario_item_actions_use.rs`
- eat = `crates/client/src/scenario_item_actions_eat.rs`
- pilots = `crates/client/src/scenario_item_actions_pilots.rs`
- sim = `crates/sim/tests/scenario_mod_item_actions.rs`

| 需求 | 场景 | 测试 |
|---|---|---|
| 物品右键方块 | 改世界并挥手 | use `wand_changes_world_and_swings` |
| | 方块的反应在前 | use `block_reacts_before_item` |
| | Fail 不再往下走 | use `fail_stops_the_click` |
| | Pass 接着对空使用 | use `pass_falls_through_to_use_item` |
| | 方块物品返回 Pass 照常放 | use `block_item_pass_places_block` |
| | 方块物品自己处理了就不放 | use `block_item_success_does_not_place` |
| | 创造模式数量还原 | use `creative_restores_count_after_use_on` |
| 物品对空使用 | 换掉手上的物品 | use `swapper_becomes_stick` |
| | Consume 不挥手 | use `consume_does_not_swing` |
| | Pass 轮到副手 | use `pass_goes_to_offhand` |
| | 只带吃完行为的食物照旧能吃 | use `food_without_use_item_is_still_edible` |
| | 重写了对空使用的食物不开始吃 | use `food_with_own_use_item_is_not_eaten` |
| 物品右键生物 | 对生物使用 | use `tamer_used_on_cow` |
| | 生物的反应在前 | use `saddled_pig_reacts_first` |
| | 事件取消了不调 | use `cancelled_event_skips_behaviour` |
| | 创造模式不消耗 | use `creative_tamer_not_consumed` |
| 耐久和损坏 | 用到坏掉 | use `wand_breaks_on_third_use` |
| | 创造模式不掉耐久 | use `creative_wand_keeps_durability` |
| | 没有耐久的物品 | sim `hurt_and_break_ignores_items_without_durability` |
| | 不会弄坏的掉法 | sim `hurt_without_breaking_stops_one_short` |
| 吃完的完整语义 | 换掉返回的物品 | eat `gilded_replaces_whole_stack_with_ingot` |
| | 跳过默认结算 | eat `mirage_skips_default_settlement` |
| | 在默认结算之前做事 | eat `taster_sees_food_before_and_after` |
| | 返回空的时候换成容器 | eat `gulp_returning_empty_becomes_bowl` |
| 模组物品当燃料 | 写了燃烧刻数 | sim `cooking_fuel_enters_rules` |
| | 熔炉里烧 300 刻 | sim `furnace_burns_coal_chip` |
| | 没写的不能烧 | sim `items_without_cooking_fuel_do_not_burn` |
| 物品的提示文字 | 排在名字和耐久之间 | eat `hover_text_between_name_and_durability` |
| | 没有提示文字的物品 | eat `pebble_tooltip_is_name_only` |
| 模组方块的旋转和镜像 | 用行为的结果 | sim `turner_uses_its_behaviour` |
| | 没定义的不变 | sim `facing_without_rotate_stays` |
| | 原版方块不变 | sim `vanilla_stairs_still_rotate` |
| | 轻松建造镜像时用行为 | eat `effortless_mirror_asks_block_behaviour` |
| 处理器里查放置状态 | 查到的和真放的一样 | sim `placement_query_matches_real_placement` |
| | 模组方块问它的行为 | sim `placement_query_asks_mod_behaviour` |
| | 站不住和不是方块的 | sim `torch_in_air_and_stick` |
| | 撞着玩家放不了 | sim `placement_query_blocked_by_player` |
| | 查询不改世界 | sim `placement_query_leaves_world_alone` |
| 窗户和家具试点照 jar | 锤子和钥匙的提示 | pilots `锤子和钥匙的提示` |
| | 材料的提示 | pilots `材料的提示` |
| | 普通窗户没有提示 | pilots `普通窗户没有提示` |
| | 窗户转和翻 | pilots `窗户转和翻` |
| | 没写镜像的窗户类 | pilots `没写镜像的窗户类` |
| | 柜台转和翻 | pilots `柜台转和翻` |
| | 不当燃料 | pilots `不当燃料` |

## 测试有没有被削弱

- 原有测试只动了一处：`mods/mcwfurnitures/tests/scenario_mcwfurnitures.rs` 造 `UseItemOn` 时补了新字段 `point`、`inside`，断言没动。
- 新测试改过一处断言：`tamer` 的两条原来期望 `tamer.interact Cow`，那是测试物品的说明写错了（`Kind` 是编号，`Debug` 打出来是 `Kind(0)`）。测试物品改成记生物的名字，期望跟着写成 `cow`，认的还是牛。

## 抽查 jar 和原版

用 JDK 17 的 `javap` 读 `mcw-windows-2.4.3-mc26.3neoforge.jar`、`mcw-furniture-3.4.2-mc26.3neoforge.jar`，原版读 26.3 源码：

- `rotate` 写在 `WindowBase`、`GothicWindow`、`WindowBarred`、`Curtain`、`Parapet`、`Shutter`、`OneWayGlass` 和柜台 `Counter`，都是 `setValue(FACING, rotation.rotate(getValue(FACING)))`；`ArrowSill`、`Blinds`、`Window`、`OneWayPane`、`StorageCounter`、`CupboardCounter` 继承。一致。
- `mirror` 只有 `WindowBarred`（`Window` 继承）写了；`CurtainRod` 继承原版 `HorizontalDirectionalBlock`，两个都有。`ConnectedWindow` 直接继承 `Block`、`MosaicBlock` 继承 `StainedGlassBlock`，都没有。一致。
- 马赛克玻璃板照原版 `CrossCollisionBlock`：四边的连接跟着转、翻。一致。
- `Hammer`、`Key`、`ToolTip` 的键是 `mcwwindows.hammer.desc`、`mcwwindows.key.desc`、`mcwwindows.crafting.desc`，颜色 `ChatFormatting.GRAY`。一致。
- 坏掉的声音：`LivingEntity.breakItem` 音量 0.8、音调 0.8 + 随机 × 0.4，位置是玩家脚底。一致。

## 会崩、卡死、坏存档、展示看得出的问题

- 通读 `interact.rs`、`item_use.rs`、`placement.rs`、`turn.rs` 的改动：没有会越界或相减溢出的地方；行为里拿不到会重入的入口。结论：没问题。
- 存档：没有新的存盘字段，`Item::fuel` 是启动时注册的，不进存档。结论：没问题。
- 右键生物时行为拿到的是列表里那只生物的可变引用，行为碰不到列表本身，编号不会失效。结论：没问题。
- 行为的 `use_on` 开始吃东西时，原来的收尾不写回手上的改动，已补上（`interact.rs` 的 `modded`）。

不在这三类里的写在 `debt.md`。

## 全量和端到端

- 全量两半都在 `2d8fe73` 上通过：CI（`test`、`release`），本机 `tools/ci/test.ps1 -Local`。
- 展示清单 16 个视图（`266cd60` 的 release）退出码都是 0，截图逐张看过，没有看出问题。之后代码只改了试玩视图 `action_play.rs`，没有重跑这 16 个，只重截了搬羊那张。
- `item-actions-play:hammer`：右边那扇窗敲三下，样式从 base 换到 bottom，上边框没了，左边没变。
- `item-actions-play:tooltip`：第一次截图没有提示框（创造模式物品栏布局不同，鼠标停在空处），改成生存模式后重截，名字下面有一行灰色提示。
- 截图里没有个人信息。
