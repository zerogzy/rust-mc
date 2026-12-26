# 自查记录

照 `docs/冲刺.md`「临时例外」第 2 条，主代理自查一次，没派审查子代理。

## 场景对照

| 需求 | 测试 |
|---|---|
| help、list、me、msg、version、fetchprofile | `sim/tests/scenario_chat_commands.rs`；「聊天栏里有 FTB 和模组的」「不允许作弊时」在 `client/src/scenario_chat_commands.rs` |
| debug、perf、jfr | `sim/tests/scenario_debug_commands.rs` |
| compute、数值提供器 | `sim/tests/scenario_compute.rs`；「原版自带的」在 `sim/tests/jar_vanilla_providers.rs`（读官方 jar，进本机清单） |
| 数据包的启用和停用、datapack | `sim/tests/scenario_datapacks.rs`；「停用的包里的结构」在 `client/src/scenario_chat_commands.rs`（读官方 jar 的两条进本机清单） |
| 聊天栏执行指令（`mod-commands`） | `client/src/scenario_mod_commands.rs` |
| 命令由权威一侧执行（`game-authority`） | `game/tests/scenario_game_tick.rs`，另有一条查宿主的新方法都接上了 |
| 聊天栏折行 | `client/src/gui/chat.rs` 的单元测试 |

视图 `commands:chat` 走真实输入打 8 条命令，9 处核对都对。

## 场景测试和自查找出来、已改的

1. 跟踪函数时，里层函数的反馈被静默了；原版跟踪器 `alwaysAccepts()`，照样写进文件。
2. `commands.function.result` 直接给了玩家，不走执行者；跟踪时应该写进文件。
3. `debug stop`、`perf stop` 在开始的那一刻的表现和原版不一样（原版等下一刻才真的开始）。
4. 浮点 `floor` 先变成 int，很大的数会夹住；原版 `Mth.floor(float)` 的提供器不经过 int。
5. `datapack create` 查名字和算说明的先后反了；只有字的说明没有写成字符串。
6. 名单和新世界一样时也写进存档，旧存档读进来再存会变；改成不写。
7. 存档名单里的包找不到时，警告永远不出现（先把它去掉了才查）。
8. 看截图发现长的一行画到聊天栏外面，补了折行。
9. 合 `game-tick` 时，主规格 `game-authority` 写着"死着时除了 `/help` 都不执行"，和用户定的冲突，规格和那条测试改成照常执行。
10. `exec.rs` 跑完一次清空跟踪器是多余的（每条命令自己一个 `Ctx`），去掉了。

## 数值抽查（对 26.3 源码）

消息 256 字（`MessageArgument`，按 UTF-16 数）、`ActiveMetricsRecorder.PROFILING_MAX_DURATION_SECONDS` 的 10 秒、内嵌服务器 8 人、`FileUtil` 的两个名字模式、`DebugCommand.Tracer` 的各种前缀：一致。`version` 的各项和官方 jar 的 `version.json` 一致。

## 变异检查

在 16 处判断上加临时的环境变量开关（查完已还原），一次开一个，跑 sim 的四个场景测试；都不开时全过。

- 抓到的 14 处：消息里没权限不解析选择器、消息长度、里层函数的反馈、不能再跟踪、停用的包重读时不启用、`mod_data` 必须启用、名单存档、整数收窄和减法溢出、`/help` 的权限和没做的不列、`perf` 自动停、要特性的包、Windows 保留的名字。
- 没抓到的 2 处：解析时不许用选择器（执行时还有一次同样的检查，原版也有两处）——补了断言：选择器后半截写错时也先报没权限；清空跟踪器——多余的代码，去掉（上面第 10 条）。

第一次跑用了 PowerShell 的 `ForEach-Object -Parallel` 加 `$env:`，环境变量是整个进程共用的，结果互相串了，作废重跑。
