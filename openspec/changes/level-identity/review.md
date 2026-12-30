# 审查记录

## 场景对照

| 规格 / 需求 / 场景 | 测试 |
|---|---|
| levels / 维度类型的全部字段 / 读官方 jar 里的下界 | `crates/world/tests/scenario/levels.rs`：`official_nether` |
| levels / 维度类型的全部字段 / 读官方 jar 里的主世界和末地 | 同上：`official_overworld`、`official_end` |
| levels / 维度类型的全部字段 / 引擎自带的主世界和 jar 里的一样 | 同上：`builtin_overworld_matches_official` |
| levels / 维度类型的全部字段 / 少字段、超范围 | 同上：`bad_fields_are_refused`、`every_required_field_is_required`、`height_is_at_most_2048` |
| levels / 世界知道自己的维度 / 新建的世界、厚平地 | `crates/client/src/scenario_world_generator.rs`（:448、:462） |
| levels / 世界知道自己的维度 / 发出去的维度 | `crates/server/tests/scenario/player_state.rs`：`出生信息里是世界的维度`、`重生的包里是世界的维度`；`login` 用同一份 `spawn_info` |
| levels / 几个世界的实体不重号 / 两个世界轮流生成 | `crates/sim/tests/scenario/levels.rs`：`mobs_spawned_in_turn_count_together` |
| levels / 几个世界的实体不重号 / 读档放回来的也不重 | 同上：`restored_mobs_do_not_collide_and_stay_leashed` |
| levels / 几个世界的实体不重号 / 掉落物和物件 | `crates/game/tests/scenario/levels.rs`：`drops_do_not_collide`；sim 的 `frames_do_not_collide` |
| mod-server-data / 挂在服务器上的数据 / 三个场景 | `crates/sim/tests/scenario/mod_server_data.rs`，测试名和场景名一样 |
| mod-server-data / 服务器上的数据随存档保存 / 两个场景 | `crates/client/src/scenario_mod_server_data.rs`，测试名和场景名一样 |
| mod-server-data / 共用的模组数据在服务器上 / 背包的内容 | `mods/sophisticatedbackpacks/tests/scenario/mod_server_data.rs` |
| mod-server-data / 共用的模组数据在服务器上 / 传送点和工具包 | `mods/ftbessentials/tests/scenario/essentials.rs`：`路径点和套件记在服务器上` |
| mod-server-data / 共用的模组数据在服务器上 / 别的世界走刻不关这个世界的电脑 | `mods/cc_system_devices/tests/scenario/mod_server_data.rs` |
| mod-server-data / 模组问得到维度 / 两个场景 | `crates/client/src/scenario_mod_server_data.rs`：`每一种上下文`、`加载保存卸载` |

## 源码对照

### 第 1 组（维度类型）

对照 `DimensionType.java`、`CardinalLighting.java`、`IntProviders.java`、`ServerPlayer.createCommonSpawnInfo`、`PlayerList`，看的是 CI 快照 `cc90f6c9d`。

| 意见 | 处理 |
|---|---|
| 可缺省的字段写成 `null`，原版当没写，这里报错 | 采纳，改了，加单元测试 |
| `height` 写 `256.0` 报错，`monster_spawn_light_level` 写 `7.0` 却收，原版都收 | 采纳，整数字段收没有小数部分的数 |
| `trapezoid` 的 `max - min` 会溢出，调试版崩（老代码，现在能从维度类型的 JSON 走到） | 采纳，溢出时报错 |
| `default_clock` 有没有登记没查，没写进偏差 | 采纳，写进 `from_json` 的注释 |
| `DimensionType::new` 不查 `min_y + height` ≤ 2032 | 不改：`rmc:tall` 就到 2047；写进注释 |
| `login` 不带上一个游戏模式 | 本变更之前就这样，要连存档一起做，记进 `debt.md` |
| `is_flat` 在原版是整个服务器一个值，看主世界的生成器 | 现在只有一个世界，一样；写进 `debt.md`，`level-set` 做 |

## 先失败再通过的证据

| 组 | 没有实现时（CI 运行） | 有实现时 |
|---|---|---|
| 1 | 52718846142：新写的 13 条失败，别的照过 | 52721779513 两个 job 全过 |
| 2 | 52721591224：新写的 5 条失败，别的照过 | 同上 |
| 3、4 | 52724192693：新写的 9 条失败，别的照过 | 52724685857 两个 job 全过 |

两处测试守不到的，审查时要看代码：

- `scenario_mod_server_data::加载保存卸载` 查了次序和维度，但是没见过它失败：没有实现的那次也通过，因为只有主世界，占位的写法给的也是主世界。
- `LevelCtx::dimension()`、`BlockView::dimension()` 没有场景直接调。
