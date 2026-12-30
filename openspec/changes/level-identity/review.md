# 审查记录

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
