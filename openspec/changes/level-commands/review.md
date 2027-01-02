# 审查记录

## 场景对照

测试文件为 crates/包名/tests/scenario/level_commands.rs。

| 场景 | 包名 | 测试函数 |
| --- | --- | --- |
| 换算后放方块 | game | scaled_position_places_block_in_cave |
| 维度条件和返回 | game | conditions_follow_the_execution_dimension |
| 缺少维度 | game | missing_dimension_reports_error_without_running_tail |
| 函数和结果各用原处 | game | function_and_result_callback_keep_their_own_dimensions |
| 维度条件和返回 | game | broadcast_and_panic_restore_the_original_player |
| 空间条件 | game | spatial_selector_options_stay_in_the_execution_world |
| 跨世界取最近一个 | game | nearest_cow_is_chosen_across_worlds_and_killed_there |
| 分叉和执行者 | game | as_preserves_execution_location_and_at_uses_each_cows_location |
| 跨世界看自己 | game | self_selector_keeps_the_player_when_spatial_player_selector_cannot_see_them |
| 标记实体的空间隔离 | game | marker_selectors_and_at_use_the_markers_world |
| 同坐标复制 | game | clone_copies_same_coordinates_across_worlds |
| 省略一端并移动 | game | clone_defaults_each_omitted_dimension_to_the_command_source |
| 写前检查 | game | clone_validates_both_worlds_before_writing |
| 选钟 | game | time_set_uses_the_execution_dimensions_default_clock |
| 没有默认钟 | game | time_reports_a_missing_default_clock_but_allows_explicit_clock_and_gametime |
| 维度补全 | server | suggestions_list_open_dimensions |
| 强制加载和边界分开保存 | server | force_loads_and_border_persist_per_dimension |

## 第 1 组

- d8526482e 的 CI 53230090265，四个 game 场景和一个 server 场景编译通过并都因缺实现失败。洞穴不落方块、函数改了主世界、无效维度继续执行、补全为空。1d27c05f8 的 CI 53234749046 两项通过。
- 条件接 run 时已经分叉。对照原版 BuildContexts、CommandSourceStack.handleError，把原先要求分叉向聊天栏报错的情形拆成行尾报错、分叉不发消息并记录失败两种。两种都核对方块没变。
- 只读对照 7ef25f899..1d27c05f8，采纳四项。① 重定向失败只记 Outcome 的失败，不写 store。② 按 SayCommand 和 Horizon 的 say.rs 让公告发给其他维度玩家，控制台仍记一次。③ 从 Horizon 的 horizon-command/src/args.rs 移植资源名分段匹配。④ 按 Horizon 的 with_source 在异常传播前恢复命令引擎。各补回归。
- 自查：未改既有能力的测试。候选列表在补全维度名时才取。命令执行不复制区块，不改存档；无新增 unsafe 或渲染资源。

8885006af 合入主线后，bea1c7d7c 的 CI 53239766709 两项通过，含四项对照修复。主线已有 level-set 的合并提交 aae5db96c。

## 第 2 组

4b7e3c388 的 CI 53240539796 只有五个新场景失败：漏掉洞穴的牛、分支只有一条、最近目标错选主世界、@s 找不到发命令的人、带距离查到了另一边的标记。

403d3a1e4 的 CI 53245445792 两项通过。逐项核对五个场景的维度、命中数、原玩家位置、标签及存档恢复，未删除断言。对照 26.3 EntitySelector、ExecuteCommand、EntityLookup 和 Horizon selector.rs、execute.rs 后处理六项：
- 77f6eaefb 的 CI 53249428157 复现同种子两实体 UUID 四段完全相同。共用反查表，生成时避开已用值，随显式赋值、回收和读档维护。玩家按全服名单顺序合并后截断；同世界不同种类拼接顺序按规划决定 A 记入 debt.md 和留言板。
- 执行者已移除时给 at 保留 as 的维度和位置；访问失败返回维度错误，实体数据缺失不再当作空内容写成功。补掉落物眼高，移植 Horizon 的独立洗牌随机源。属性、伤害、关系、效果和槽位按目标切换。
- 自查：拒绝访问不写半份标签。随机数不影响方块模拟。只在多名玩家合并时建顺序表。保留标记旧存档无维度时回主世界的测试。6ec605596 随 8efc9ff18 在 CI 53251136468 两项通过。

## 第 3 组

77f6eaefb 的 CI 53249428157 复现跨维度误判重叠、漏读另一边石头、未打开世界仍执行移动。核对原场景后纠正新测试的前提：切换后断言全服游戏刻仍为 100，两端剩余 15 刻断言不变。8efc9ff18 的 CI 53251136468 两项通过。
- 对照 CloneCommands、LevelTicks 和 Horizon clone.rs：蜂箱额外读写 Mobs.hives；移动按扫描顺序穿插实体方块和实心方块，附着方块在前；先借目标再借源，清空以后不再请求切换到目标。放置用标志 2，恢复内容后倒序通知。方块计划刻只筛选范围内非流体，按原序重排，保留绝对到期时刻。run_ticks 每次取一个执行，同步执行期间不能重入命令，没有另一个待执行列表。
- 引擎无调试世界。逆序源角点的中间列检查已向规划提问。复测需覆盖蜂箱、容器、计划刻及原有同世界复制。

- 1cfd65c51、71415f96d：按规划决定 A 保留逆序输入整片检查，原因见设计 D3。补蜂箱复制、移动、覆盖和逆序中间列回归。CI 53254523356 两项通过。

## 第 4 组

- 9f2c317c7 的 CI 53253382593 三个新场景失败：洞穴默认钟仍为 59、缺省钟缺失未报错、重开后洞穴票显示主世界名。c48060587 的 CI 53254523356 两项通过。与主线 c2bafb5e9 的合并仅场景模块登记冲突，两个模块都保留。
- 对照 Horizon crates/horizon-gameplay/src/commands/time.rs、forceload.rs 和 command_host，移植取默认钟和反馈维度名。按 26.3 TimeCommand.getDefaultClock 报类型名。WorldBorderCommand 和本项目都从执行世界取边界，无需改动。审查提到的时钟注册表、加时小数、时间线、重复次数和票的生效时间按规划决定 A 记在 debt.md 和待办。
- 自查：未删改已有测试；三项分别核对重开、另一维度未受影响、钟和游戏刻独立。只在执行命令时查维度，无新增每帧工作、存档字段或网络编码。
