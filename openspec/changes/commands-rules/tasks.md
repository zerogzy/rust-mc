# Tasks

照 `docs/冲刺.md`「续期」「2026-12-25 当天的做法」「临时例外」做：场景测试由子代理写（一个子代理一个测试文件），功能由主代理写；不派审查子代理，任务做完后主代理自查一次；收尾不跑端到端和客户端跑分，`bench_hooks` 和 main 对照一次。每组开始前 `git fetch origin`，main 有新合并就 `git merge origin/main`。cargo 命令都走排队脚本。

## 1. 规则表、难度、刻速的状态和存档

- [x] 1.1 `tools/命令导出/gamerules.py` 导出 `crates/sim/data/gamerules.txt`
- [x] 1.2 `crates/sim/src/gamerules.rs`：`GameRules`（宏写的表、按名字查、取值范围检查）、`Difficulty`、`ForPlayer`、`ForMobs`、`save`/`restore`；单元测试逐行对 `gamerules.txt`
- [x] 1.3 `crates/sim/src/tickrate.rs`：`TickRate`（照 `TickRateManager`、`ServerTickRateManager`），单元测试
- [x] 1.4 `Level` 加 `game_rules`、`difficulty`、`default_mode`、`tick`；`Player::world`、`Mobs::world` 和 `Level::brief`、`brief_mobs`
- [x] 1.5 存档：`WorldData.game_rules`，`session.rs` 存和读；新世界的默认模式取建世界时选的
- [x] 1.6 场景测试 `crates/sim/tests/scenario_world_rules_table.rs`（需求「游戏规则表」里和存档无关的、难度和默认模式的存取）；`cargo test -p sim --lib --test scenario_world_rules_table` 通过
- [x] 1.7 提交

## 2. 命令

- [x] 2.1 `crates/sim/src/commands/cmd/rules.rs`：`gamerule`、`difficulty`、`defaultgamemode`、`seed`、`tick`；从 `UNDONE` 删掉
- [x] 2.2 `exec.rs` 的两个上限、`world.rs` 的 `FILL_LIMIT` 读规则；`Ctx::success` 看 `send_command_feedback`
- [x] 2.3 场景测试 `crates/sim/tests/scenario_world_rules_commands.rs`（需求「gamerule 命令」「关于命令的规则起作用」、难度和默认模式的命令场景、「seed 命令」「tick 命令」）
- [x] 2.4 `cargo test -p sim` 通过，提交

## 3. 规则起作用：世界

- [x] 3.1 `advance_weather`（`weather.rs`）、`random_tick_speed`（`grow.rs`）、`block_drops`（`uses.rs` 挖方块的几处、`level.rs destroy_by`）、`entity_drops`（`things.rs`）
- [x] 3.2 `tnt_explodes`（点燃的各处）、三条爆炸掉落衰减（`level.rs explode_with`）、`mob_griefing` 时生物的爆炸不炸方块
- [x] 3.3 `water_source_conversion`、`lava_source_conversion`（`fluid.rs`）、`fire_spread_radius_around_player`、`spread_vines`（`grow.rs`）、`max_snow_accumulation_height`（`weather.rs`）
- [x] 3.4 场景测试 `crates/sim/tests/scenario_world_rules_world.rs`（需求「关于世界的规则起作用」除 `advance_time` 以外的场景）
- [x] 3.5 `cargo test -p sim` 通过，提交

## 4. 规则和难度起作用：玩家和生物

- [x] 4.1 `Player::world`：四种伤害（`vitals.rs hurt_in` 按 `Cause`）、`natural_health_regeneration`、饥饿掉血的下限、和平回血回饥饿（`tick_food`）
- [x] 4.2 `Mobs::world`：`spawn_mobs`、`spawn_monsters`、和平不生成怪物（`populate`、`spawn_group`）、和平时怪物消失、`mob_drops`（`loot`）、`mob_griefing`（吃草、偷吃、翻箱、啄庄稼、踩蛋）、和平时不把玩家当目标
- [x] 4.3 `game`：每刻 `brief`、`brief_mobs`；生物打玩家和爆炸的伤害按难度缩放；蜂毒时间
- [x] 4.4 场景测试 `crates/sim/tests/scenario_world_rules_player.rs`（需求「关于伤害和玩家的规则起作用」前六个场景、难度的饥饿和回血场景）、`crates/sim/tests/scenario_world_rules_mobs.rs`（需求「关于生物的规则起作用」、难度里怪物消失和不打玩家）、`crates/game/tests/scenario_world_rules_damage.rs`（伤害缩放、蜂毒）
- [x] 4.5 `cargo test -p sim`、`cargo test -p game` 通过，提交

## 5. 出生点、重生和死亡

- [x] 5.1 `Game::world_spawn_angle`、`spawn_forced`；`setworldspawn`、`spawnpoint` 命令（`Host` 加带默认实现的方法）；从 `UNDONE` 删掉
- [x] 5.2 重生照 `findRespawnAndUseSpawnBlock`；`respawn_radius` 进 `spawn::Search`；`keep_inventory`（`settle_death`、`respawn`）；`players_sleeping_percentage`；`advance_time`（`pass_time`）
- [x] 5.3 `client`：`immediate_respawn`（`check_death`）、死亡消息进聊天栏（`show_death_messages`）；存档里朝向、强制、俯仰
- [x] 5.4 场景测试 `crates/client/src/scenario_world_rules.rs`（需求「世界出生点的命令」「玩家重生点的命令」、`keep_inventory`、`immediate_respawn`、`show_death_messages`、`respawn_radius`、`players_sleeping_percentage`、`advance_time`、各项存档再读回、旧存档和坏值）
- [x] 5.5 `cargo test -p game`、`cargo test -p client --lib scenario_world_rules` 通过，提交

## 6. 刻速接进客户端

- [x] 6.1 `Controller::frame`：一刻的长度、`runs` 判断；新文件 `client/src/tick_rate.rs`：只有世界的一刻、补跑、冲刺结束的消息、最近 100 刻的耗时；界面的累加器保持每秒 20 刻
- [x] 6.2 场景测试 `crates/client/src/scenario_tick_rate.rs`（需求「刻速」）
- [x] 6.3 `cargo test -p client --lib scenario_tick_rate` 通过，提交

## 7. 视图

- [x] 7.1 试玩视图 `commands:rules`（`client/src/command_play.rs`，走真实输入打命令，后面几个命令变更接着用）：`gamerule`、`difficulty`、`tick freeze` 后生物不动而玩家能走、`tick unfreeze`、`spawnpoint` 后死亡重生；跑一次看截图（拿 `e2e.lock`，第一行 `截图`），不对当组修
- [x] 7.2 提交

## 8. 收尾

- [x] 8.1 自查一次（「临时例外」第 2 条）：场景对照表、通读 `git diff origin/main...HEAD`、数值抽查原版源码；变异检查（每条起作用的规则去掉判断看对应测试失败）；写 `review.md`
- [ ] 8.2 `bench_hooks` 和 main 对照一次（拿 `e2e.lock` 第一行 `跑分`，`RMC_SLOT_ALL=1`），写 `bench.md`；没做的写 `debt.md`
- [ ] 8.3 `git fetch origin`、`git merge origin/main`；推分支让 CI 跑，本机 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过
- [ ] 8.4 拿 `merge.lock`：归档、`git merge --no-ff` 合回 main、推送、删分支、放锁
- [ ] 8.5 收尾说明 `rust-mc-wt\demo\commands-rules收尾说明.md`，留言板追加一行（含"接口："）
