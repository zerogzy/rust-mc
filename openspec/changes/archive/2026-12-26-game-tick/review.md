# 自查

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 需求 | 场景 | 测试 |
|---|---|---|
| 一刻由一个入口推进 | 不经客户端走一刻 | `game/tests/scenario_game_tick.rs` `不经客户端走一刻` |
| | 和拆之前逐刻相同 | `client/src/scenario_game_tick_trace.rs` `整帧走同一串按键每刻结果相同`；拆之前留的三份记录（`target\tick-before`，共 11.9 MB）和拆之后逐字节相同 |
| | 表现从返回值里取 | `表现从返回值里取` |
| 移动键经玩家输入动作 | 按住前进、松开 | `移动键经输入动作` |
| 命令由权威一侧执行 | 原版命令 | `原版命令` |
| | 不认识的命令 | `不认识的命令` |
| | 写死的传送 | `写死的传送` |
| | 要开界面的指令 | `要开界面的指令` |
| 容器还能不能开着由权威一侧判断 | 方块拆了 | `方块拆了就关` |
| | 走远了 | `走远了就关` |
| | 还在旁边 | `还在旁边不关` |

另加：`死着不执行`；`client/src/scenario_game_tick.rs` 两个守护测试（`ticked` 里不许直接写 `self.game`）。

## 变异

- 去掉 `Game::tick` 里的 `check_menu`：`方块拆了就关`、`走远了就关` 失败。
- `PlayerInput` 不记 `keys`：`移动键经输入动作` 失败。
- `ticked` 里加一行 `self.game.player.vitals.food = 20;`：`一刻之后本地的那一段只读` 失败。

## 视图

2026-12-26 08:11 编的 release（代码 `4135ca1b`），展示清单 16 个加 `ui` 5 个、`bridge` 3 个、`bridge2` 1 个、`bridge3` 3 个，退出码全是 0，逐张看过，没有不对的。之后合了 `terrain-structures`，没有重跑。

## 合 main 时手工搬的

`terrain-structures` 在 `client/src/vanilla_commands.rs` 的命令宿主上加了 `terrain()`，那段代码这个变更已经搬进 `game/src/command.rs`，跟着搬过去。`Host::terrain` 有默认实现，漏搬不会编译失败、只会让 `/locate`、`/place` 说找不到，所以在 `game/tests/scenario_vanilla_spawn.rs` 加了 `jar_放结构的命令拿得到地形`。

`commands-rules` 把刻速写进了这个变更拆掉的循环：冻结和计时搬进 `Game::tick`（`Ticked::ran` 说世界这一刻动没动），只有世界的一刻是 `Game::world_only_tick`，新加测试 `冻结和只有世界的一刻`；它的 12 个刻速测试没改，都通过。`compass_and_spawn_follow_world_spawn` 里查 `/spawn` 交给 `App` 的断言，改成查人到了世界出生点（现在由 `Game` 执行）。守护测试连 `world_ticked` 一起查。合完以后逐刻记录和拆之前仍逐字节相同。

## 自查看到的

- 整帧对照守的是权威状态（玩家、背包、生物、掉落物、方块、时间），不守声音粒子。本地步骤挪到一刻之后，声音粒子看到的玩家位置晚了半刻以内，没有测试守，靠视图看。
- 对照的乱按里没有命令、没有开容器、没有骑和睡：这几条路只有各自的场景测试和 `client` 原有的测试守着。`Game::charge`（骑着蓄力）由 `Controller` 搬到 `Game` 以后，只有"骑着才数"这一点和原来一样是读代码确认的，没有新测试。
- `Host::input` 在玩家死了、睡着时也调（原来这时不走交互）：只发按键和准星，别的照上次的。死着时原来 `body_tick` 直接拿 `Controller::keys`，现在拿 `PlayerInput` 送到的，所以这一步不能省。`client` 的死亡、睡觉场景测试通过。
- 写死的指令原来有一部分在 `App` 上（要开界面、要读设置）。搬进 `game` 以后 `/jump` 的射程从设置里的渲染距离改成 `Game::client.view_distance`（同一个数，由 `apply_options` 抄过去）；`/kit show` 的物品名从 `Gui::item_name` 改成 `item_name_in(cmd.words)`（`Gui::item_name` 就是包着它）。
- `commands::Reply::Builtin` 不再出现，枚举留着是因为五个场景测试的 `match` 里有这一支。
