# advancements 自查

## 场景对照表

sa = sim 的 `scenario_advancements`，ga = game 的 `scenario_advancement_triggers`，ja = sim 的 `jar_advancements`，ct = `crates/client/src/gui/toasts.rs`。

| 需求 | 场景 → 测试 |
|---|---|
| 读进度文件 | 载入 sa `loads_from_data_pack`；写错的 `malformed_files_are_skipped_with_reasons`；父进度不存在 `missing_parent_is_alone`；后面的包盖掉前面的 `later_pack_wins`；官方 jar ja `every_advancement_loads` |
| 进度的条件 | 几组要求 sa `requirement_groups`；收回以后再来 `revoked_in_reward_fires_again`；达成过的不再触发 `achieved_does_not_fire_again` |
| 起作用的触发器 | 用物品点方块、放方块、吃东西 ga；物品栏 sa `inventory_changed_one_item`、几样 `inventory_changed_several_items`；打死生物 `player_killed_entity`；走进方块 `enter_block`；引擎没有的事 `absent_system_loads_but_never_fires`；原版自己的进度 ja `vanilla_story_goes_on` |
| 场景以外的触发器 | sa：`location`、`recipe_unlocked`、`player_hurt_entity`、`entity_killed_player`、`effects_changed`、`fall_from_height`、`item_durability_changed`、`tame_animal`、`bred_animals`、`player_generates_container_loot`、上床和骑上 `slept_and_rode`；ga：`default_block_use`、装桶、倒桶、合成、摸生物、被生物打伤、`using_item` |
| 完成时 | 奖励 sa `rewards`、放不下的掉脚下 `rewards_that_do_not_fit_are_dropped`；只给一次 `rewards_only_once`；聊天栏 `announced_in_chat`；右上角的提示 sa `toast_content`、ct `slides_in_stays_and_slides_out`、`five_at_a_time`，画面看截图 |
| 进度的存档 | 存和读 sa `saved_and_restored`；重载 `reload_recomputes`；文件没了又回来 `progress_survives_a_missing_file` |
| advancement 命令 | 给和收 sa `grant_and_revoke`；一条条件 `single_criterion`；一条线 `lines_of_the_tree`；没有可做的 `nothing_to_do`；权限 `needs_permission_level_two` |
| 按进度选玩家 | 选择器 sa `selector`、条件 `selector_with_criteria`；谓词 `player_predicate`；顺手接上的 `predicate=` `selector_predicate` |
| 引擎没有的内容（commands-core） | `scenario_commands_data` 的 `missing_content_is_listed`、`missing_content_when_executed`，`scenario_commands_functions` 的 `gaps_are_listed_per_function`：例子从 `advancement` 换成 `worldborder` 等还没做的 |

没有单独测试的：奖励函数套到 64 层停下；上床、骑上、打开战利品箱是直接改状态、直接调函数测的，没有走右键。

## 测试找到的，已改

- 先合成木棍、同一刻里再 `recipe take`，配方又被学回来了：合成记下的事要等下一刻才处理。改成玩家执行命令之前先处理完（旧测试 `limited_crafting_needs_the_recipe` 找到的）。
- 提案里 `advancement grant … through` 的返回值写成了 1，原版返回给成了几个（`AdvancementCommands.perform`），改成 2。

## 数值抽查（对着 26.3）

- 官方 jar 的 1866 份进度全部读得出来；从五个根往下能给到的，和 `story`、`nether`、`end`、`adventure`、`husbandry` 下面的文件数相等，都接上了树。
- 提示：滑动 600 毫秒、进度取平方，停 5000 毫秒，宽 160 高 32，最多 5 条，标题 125 宽折行；对过 `ToastManager`、`AdvancementToast`。

## 花的时间（`jar_advancements::timings`，带官方 jar，一千七百多个物品栏监听）

| | 先做的 | 改了以后 |
|---|---|---|
| 重载整个数据包，5 次 | 134～201 毫秒 | 106～135 毫秒 |
| 物品栏没变的一刻 | 0.002 毫秒 | 0.001 毫秒 |
| 变一格 | 中位 0.110，最慢 1.642 | 中位 0.007，最慢 0.225 |
| 一次变 36 格 | 4.074 | 0.892 |

机器上同时有别的编译，只看量级。

## 截图

`commands:show`（release，`--preset 上次`）：右上角从上到下三条提示，"进度已达成！拿到演示剑"（剑的图标）、奖励函数给的挑战（箱子图标，标题长，折成两行）、原版自己的"进度已达成！钻石！"。聊天栏有"进度的奖励函数跑了"，挑战写"完成了挑战"，另两条写"取得了进度"，玩家名前带队伍前缀。前几个变更的羊毛、标题、粒子、侧边栏照旧。

没做的和与原版不同的在 `debt.md`。
