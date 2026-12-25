# 自查记录

照 `docs/冲刺.md`「临时例外」第 2 条，主代理自查一次，没派审查子代理。

## 场景对照

| 需求 | 测试 |
|---|---|
| 游戏规则表 | `sim/tests/scenario_world_rules_table.rs`；存档、旧存档、坏值在 `client/src/scenario_world_rules.rs` |
| gamerule、difficulty、defaultgamemode、seed、tick 命令，关于命令的规则 | `sim/tests/scenario_world_rules_commands.rs` |
| 关于伤害和玩家的规则 | 四种伤害、回血：`sim/tests/scenario_world_rules_player.rs`；掉落、出生半径、睡觉比例：`game/tests/scenario_world_rules_damage.rs`；立即重生、死亡消息要 `App`：视图 `commands:rules` |
| 关于世界更新、掉落和爆炸的规则 | `sim/tests/scenario_world_rules_world.rs`；`advance_time` 在 `game/tests/scenario_world_rules_damage.rs` |
| 关于生物的规则 | `sim/tests/scenario_world_rules_mobs.rs` |
| 难度 | 饥饿、回血、缩放：`…_player.rs`、`…_damage.rs`；怪物、不打玩家：`…_mobs.rs` |
| 世界出生点、玩家重生点的命令 | `client/src/scenario_world_rules.rs`、`…_damage.rs`；命令本身在 `…_commands.rs` |
| 刻速 | `client/src/scenario_tick_rate.rs`、`sim/src/tickrate.rs` 的单元测试 |

「死亡消息进聊天栏」里规则关着时不多一行，没有自动测试（`check_death` 在 `App` 里），只读过代码。

## 场景测试和自查找出来、已改的

1. 冲刺跨多帧时，玩家的刻也让世界走了一刻却没算进冲刺的刻数（`cf4d3e99` 引入）。
2. `spawnpoint` 定在床头那一格，再睡这张床时还算强制的（`37c6af6c` 引入）；原版位置没变也换成新的。
3. 和平难度时野狼、熊、蜜蜂还把玩家当目标；`entity_drops` 关着时打出展示框里的东西照掉。
4. 旧存档读进来再存多出 `game_rules` 一项；和默认一样时不写了。
5. `respawn_radius` 设到上亿时边长溢出。
6. 规格写错两处，照原版源码改了规格：盔甲架归 `block_drops`（`ArmorStand.brokenByPlayer` 用 `Block.popResource`）；冻结着冲刺 200 刻世界一共走 201 刻（`MinecraftServer.runServer`）。
7. `cmd/mod.rs` 原来的 `spawnable` 不接受 −30000000（`Level.isInSpawnableBounds` 接受）。

## 数值抽查（对 26.3 源码）

`Player.hurtServer` 的难度缩放、`Bee.doHurtTarget` 的 10 和 18 秒、`FoodData.tick` 的下限 10 和 1、`ServerPlayer.tickRegeneration` 的 20 和 10 刻、`PlayerSpawnFinder` 的 1024、`ServerLevel.tickPrecipitation` 的 1/48、`TickCommand` 的 1～10000：都一致。规则表 58 条有单元测试逐行对导出的清单。

## 变异检查

在 `GameRules::get` 里临时加一个环境变量开关，让点名的那条规则读出来总是默认值（等于去掉它的判断），一次一条，跑 `scenario_world_rules_{commands,damage,mobs,player,world}` 和 client 的 `scenario_world_rules`。什么都不点名时全过。30 条里每一条都至少有一个专门测它的场景失败（不算 `gamerule_set_every_rule` 这种通用的）。查完已去掉开关。

没这样查的：`immediate_respawn`、`show_death_messages`（只有视图）；难度没有做变异，靠四种难度互相对照的断言。
