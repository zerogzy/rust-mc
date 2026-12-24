# mod-config-commands 欠下的事

照三天冲刺的规矩（`docs/冲刺.md`）没做的。冲刺结束后并进 `docs/待办.md`。

## 审查和性能

- 没派审查子代理，也没派源码对照，只有主代理自查一次（`review.md`）。场景测试没有逐个做变异检查。
- 性能只和 main 对照跑了一次（`bench.md`），没按"不装新模组时不变慢"的线逐项判。

## 配置

- Carry On 里写进文件、改了没有效果的配置项：`scaleDistance`、`relativePlayerScale`、`pickupHostileMobs`（引擎现在本来就能搬敌对生物，和 jar 的默认值 false 不一致，是早就有的偏差）、`allowBabies`、`useWhitelistBlocks` 等白名单开关、`dropCarriedWhenHit`、`useScripts`、`placementStateExceptions`、`pickupPlayers`、`modelOverrides`，以及白名单、黑名单、自定义条件三个分类。等 Carry On 的逻辑迁成模组时一起接。
- Waddles 的 `dropFish` 打开只多一条警告（引擎不读模组实体的战利品表），`dropExp` 没有作用（引擎的生物不掉经验）。
- Mouse Tweaks 原件每次换界面都重读配置文件，这里只在启动时读一次。`Debug` 没有作用。
- 没有配置界面，没有文件改动的监视，也不分世界存配置（NeoForge 的 `serverconfig/`）：design.md 的非目标。

## 指令

- 选择器不支持条件（`@a[...]`）；没有重定向和分叉。
- 带空格的补全候选补不了（聊天框按最后一个空格切词，原来就这样）。
- `/carryon debug` 的 NBT 是引擎内部数据的调试文字，不是真的 NBT；不写进日志。
- `/carryon place` 和死亡放下找空位，原件每个方向找到 14 格左右（`getNearbyPositions` 的半径 15），这里沿用引擎原来的 3 格。
- 单人玩家总是最高一级权限，没有"允许作弊"开关（待用户定）。
- `haul::Rules`、`Cmd::LegacyCarryClear`、`Cmd::LegacyCarryPlace`、`CommandContext::legacy_carry` 是遗留衔接，Carry On 的逻辑迁成模组以后删。
