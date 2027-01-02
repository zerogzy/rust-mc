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

## 统一审查 1（f8894b9f9）

两份独立只读审查，gpt-6.3-astra medium。完整范围从 7ef25f899 起，排除已合入的主线用 c2bafb5e9 对照。原有测试未削弱。

- F1 采纳，2b455fd4d。rotate 分别到锚点和目标世界，核对绝对角、同世界锚点和异世界锚点。
- F2、S1 采纳，同一提交。清理骑乘关系时查暂存的命令实体归属。两组展示实体、标记乘客跨刻不断开。
- F3 采纳，同一提交。到乘客世界上下车，跨世界骑乘报 wrong_dimension。核对位置、关系、下车。
- F4、F5 采纳，90f306046。loot kill 在目标世界读表，发放切到收件人；谓词到实体世界读实体，在执行世界查位置。测试分别选洞穴猪、在洞穴判断主世界玩家和位置维度。
- F6 采纳，c0d8f0a66。函数执行者移除时更新快照，回归先移动再移除再放方块。
- S2、S3 采纳，9b0f68fa6。换人前访问世界失败返回命令错误，换人后遇到异常先恢复再继续展开。模拟拒绝进入和两名玩家间克隆中断，检查玩家身份、标签与世界。
- S4 采纳，c930798b6、9b0f68fa6、f5c5b4d37。选择器按种子分流，两次各选 16 次逐个比对。整数 summon 坐标自动居中，距离为零的断言取格心。
- S5 采纳，e26d83ef9。保留维度键和空槽，避免有标记的世界在每刻切换时反复分配字符串。
- S6 采纳，仓库外 demo/levels-shots/cmd-run.ps1。授予权限后异步持续读专服两条输出流，重跑拍完 18 张、脚本零错误。为看清脚步在视角切换后等聊天淡出再走。
- 范围外两项见 debt.md。其余已知同世界排序、时钟和强制票问题沿用规划决定。

## 统一审查 2（3fe929945）

两份独立只读审查，gpt-6.3-astra medium。逐项核对 16 个场景，未发现已有断言削弱。上轮 9b0f68fa6 的 CI 53260689693 发布通过，游戏测试失败三处。都是新增场景布置时漏了整数召唤坐标的半格，选择器已在 f5c5b4d37 按格心查距离零，骑乘两处 dc1e2ff2a 改用准确的格心坐标，位置仍逐项精确比较。

- F1 采纳，d33dacebb。按 Horizon command_host/text_commands.rs、data/entity_read.rs 读取选中实体，核对 tellraw 中异界标记的坐标。
- F2 采纳，9623ee7b9。Horizon 的命令源不存本项目的移除快照，按 26.3 CommandSourceStack.withEntity 同实体共享，回归先移动、嵌套 as 自己后移除、再读位置。
- F3、F4 采纳，d33dacebb。队聊照 Horizon commands/misc.rs 取全服名单，按 UUID 投递。Horizon 的命令宿主没有对应的血条观众查询，照 26.3 BossBarCommands.getPlayers 对全服名单检查分配。分别核对收到的文字、观众数和名字。
- S1、S3、S4 采纳，8be854939。命令实体存盘、恢复和清理共用存在性索引，过滤被删除实体的悬空引用，保留缺少数据包期间的骑乘。重复 UUID 按有序的编号查找，删除前后都保留幸存者。Horizon 的 tag.rs、ride.rs、execute.rs 只有活动对象查询，不适用本项目分离存档。回归含旧档悬空标签、缺维度重开及删除两个重复 UUID 实体的两种顺序。
- S2 采纳，dbbf7d444。Horizon administration/functions/datapack_cmds.rs 的 check_predicate 返回结果或错误，无本项目临时换世界的失败路径；在布尔闭包外传访问错误，拒绝访问时 unless 不得写方块。
- 覆盖建议采纳，60bb0f461。追加固定掉落表，用 clear 数量零检查两次发放后的背包。用局部坐标分别检查 in 保留原朝向、at 继承目标朝向。
- 测试修正：dbbf7d444 的 CI 53266040161 只剩 `selector_shuffle_replays_the_same_sequence` 失败。原因不是格心：标记的包围盒是零尺寸，`distance=0` 的范围框从选择起点开始，严格相交判不到它（26.3 `AABB.intersects` 同样如此），十六次都是 false。改为直接读两个标记的标签，并断言每次恰好一个，两种结果都出现和两次序列相同的断言保留。本机 `level_commands::` 39 项通过。

## 统一审查 3（c68eb9c9e）

两份独立只读审查，Claude Opus 5.6 xhigh。功能审查当时读不了 26.3 源码和端到端脚本（权限），之后的 claude -p 运行已加 --add-dir。

- 功能 F1 采纳。别的世界里没起名的生物、掉落物、命令实体按它所在世界取名字，核对 tellraw 选择器文字。
- 功能 F2、性能 S2 采纳，按规划裁定 A：传送、分散、旁观目标在别的维度时在任何写之前报错，骑乘关系不动，记 debt.md。`tp … facing entity` 只读目标，到目标世界读。
- 功能 F3 采纳。`execute in` 下的 stopsound、swing 事件发到目标玩家的世界；同一世界的几个目标 stopsound 只发一次。
- 性能 S1 采纳。kill 在每个被杀生物的世界里取当前 mob_drops。
- 功能 O1 采纳（一行，不加分支）。waypoint list 报执行维度。
- 性能 O1、O2 不在本次改，记 debt.md。

第 4 轮复查（2e7338ac2 和合并 cba08c168，Opus 5.6 xhigh）：第 3 轮采纳项都已解决，未发现测试被削弱。R4-1（别的维度执行 spectate 标记，低）不在第 4 轮改实现，记 debt.md 和 docs/待办.md；R4-2 补 `tp @e[type=marker] @s` 场景；R4-3 改正调用处数、记进待办；R4-4 补空格。这几处不改实现，不再复查。

## 客户端验收

发布版 c48060587（CI 53254523356），对照清单先写在仓库外 demo/levels-shots/cmd-run.ps1。默认单人独立服务器线程和专服分别在临时平坦世界运行，白天各 18 张和结束图，脚本均零错误。复拍等聊天淡出后再走，逐帧对照如下。

- 01 主世界边界 59999968。02 洞穴票 [0,0]。03 洞穴 (0,63,0) 和 (0,64,0) 放石头和金块，主世界尚无金块。04 复制一格，草地上出现一块金。05、06 洞穴边界设为 80 并查到 80。07 查到洞穴票。08 主世界仍为 59999968。
- 09 主世界条件通过，玩家位置 (0.5,64,-8.5)，专服地面为 -60。第一人称正常距离能见金块。
- 10 至 17 第三人称后视，两端各 8 帧、间隔 195 毫秒，跨度约 1.37 秒。10 双臂近平，11 右脚低、左臂低，12 左脚低，13 右脚低，14 双腿靠拢，15 左脚低，16 右脚低，17 左脚低。头身对齐、朝金块前进，金块渐大后被身体遮挡，未见明显跳动、穿插或滑行。后视时前脚偶被挡住，不能从采样间隙判断瞬时抖动。
- 18 和结束图回到第一人称，准星对准近处金块顶面，手空，纹理及边缘正常。本次未改光照或角色动画。
