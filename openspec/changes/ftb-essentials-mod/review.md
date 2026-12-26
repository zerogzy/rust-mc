# 自查记录

照 `docs/冲刺.md`「临时例外」第 2 条，主代理自查一次，没派审查子代理。

## 场景对照

| 需求 | 测试 |
|---|---|
| `ftb-essentials` 除「套件」以外的 | `mods/ftbessentials/tests/scenario_ftb_essentials.rs`；「没装」要另一个进程，在 `scenario_ftb_not_installed.rs` |
| `ftb-essentials` 的「套件」 | `mods/ftbessentials/tests/scenario_ftb_kits.rs` |
| `mod-server-commands` 的事件、反馈、读服务端、改玩家 | `game/tests/scenario_mod_server_commands.rs` |
| `mod-server-commands` 的「模组自带的文字」 | `client/src/scenario_mod_language.rs` |
| `mod-commands` 的聊天栏 | `client/src/scenario_mod_commands.rs` |
| `game-authority` 的指令由权威一侧执行 | `game/tests/scenario_game_tick.rs` |
| `commands-chat` 的 help | `sim/tests/scenario_chat_commands.rs`、`client/src/scenario_chat_commands.rs` |
| `commands-core` 的两条 | `client/src/scenario_vanilla_commands.rs`、`client/src/scenario_allow_commands.rs` |

视图 `commands:ftb`（带 `--mods ftbessentials`）走真实输入，9 处核对都对，截图看过：补全、一行的颜色、物品栏都正常。

## 场景测试和自查找出来、已改的

1. `last_run`（上次传送的时间）标了"死后保留"却不存档，启动检查不许这样登记，装上模组就进不了游戏。改成在 `PlayerClone` 里从旧玩家身上抄。
2. `spiral` 的单元测试把最后一格写错了；按 26.3 `BlockPos.spiralAround` 重算后改成查走满 33×33、不重复、停在哪个角。
3. 规格里戴帽子的例子用了引擎没有的铁头盔，换成泥土（`/hat` 本来就什么都能戴）。

## 通读对 jar

对着 `HomeCommand`、`WarpCommand`、`TeleportingCommands`、`CheatCommands`、`KitCommand`、`WarmupCooldownTeleporter`、`FTBEEventHandler` 逐条看了一遍：

- 传送的次序一样：先看冷却，再算落点，再记时间和历史；`back` 去掉最后一步，别的加一步，最多 10 步。
- 权限等级、冷却（30、10、10、10、600 秒）、家的个数 1、`rtp` 的 100 次和 500～25000、`jump` 一次抬两格、套件看方块的 5.5 格、速度 -100～2000：一致。
- `rtp` 里地面高到顶时往下找的那一段（下界用）没有：引擎只有一个维度，地面到不了顶。
- 关掉 `/fly` 时 jar 对生存和冒险都马上停飞；引擎没有冒险模式。

## 变异检查

在 21 处判断上加临时的环境变量开关（查完已还原），一次开一个，跑 `ftbessentials` 两个和 `game` 两个场景测试；都不开时全过。

- 第一遍抓到 16 处：传送冷却、`back` 去掉最后一步、死的地方记进历史、落点堵住换地方、覆盖同名的家、海洋不落、`jump` 抬两格、2 级权限、重生后补上飞行无敌速度、套件只能领一次、清领取时间、登录发完记时间、UUID 不是自己、套件重名、往世界里放完交出的命令、一行的颜色。
- 没抓到的 5 处都补了测试：死后冷却还在、落点只有头那一格堵着、传送进墙里不往上挪、`surface` 算水、`surface` 不算树叶。补完再开这 5 处，各自抓到。
