# vanilla-commands 收尾说明

## 做了什么

聊天栏能执行原版 26.3 的命令；存档的 `datapacks/` 目录和模组 jar 里的函数文件能跑，包括每刻函数、宏、`return`、`schedule`。命令有 `execute`、`function`、`return`、`schedule`、`reload`、`scoreboard`、`tag`、`data`（只有命令存储）、`random`、`give`、`clear`、`tp`、`setblock`、`fill`、`summon`、`kill`、`time`、`weather`、`gamemode`、`effect`、`particle`、`playsound`、`say`、`tellraw`、`title`。同名时次序是写死的、模组的、原版的。

记分板、实体标签、命令存储、没到点的排期存进 `world.json` 的 `commands` 一项，旧存档照常打开。

Factory Mechanics 的 196 个函数文件全部解析得过，108 个还缺东西，主要是展示实体和物品实体，逐个列在 `gaps.md`。所以这个模组现在能载入，机器还动不起来。

没做的和与原版不同的见 `debt.md`。

## 全量测试

提交 `d7e96d1`：CI 运行 51654418255（release 编译、测试）通过；本机 `test.ps1 -Local` 220 过、0 失败。没跑收尾的端到端和跑分。

## 测试数据包和视图

在 worktree 根目录跑，不用环境变量和额外的特性，也不要求 `run/mods/` 里有哪个 jar（只要平时的客户端能启动）。

```
target\release\client.exe --offscreen --preset 上次 --no-minimap --ui-test commands:show --out <png>
```

退出码 0。截图里要有：一排五块羊毛（从右往左红、橙、黄、黄绿、淡蓝）、石头台子、金色大字 `demo:done`、小字“羊毛 5 块，羊 1 只”、聊天栏五行“第 N 块”和绿色的“schedule 到点了”。羊会走动，可能被标题挡住或走出画面，数目看小字。上下黑边是预设里开着 `cinematic`。

想自己玩：把 `crates/client/testdata/datapacks/rmc_demo` 整个目录复制到某个存档的 `datapacks/` 下，进那个世界就开始，或者在世界里打 `/reload`。它会切成创造模式、把时间设成中午，在玩家面前 8 格处放方块，用新建的世界试。别的数据包（目录或 zip）也这样装。

每个函数缺什么：`cargo test -p sim --test jar_factory_mechanics -- --nocapture`，要 `run/mods/factory-mechanics-1.0.1.jar`。

## 要用户定的

1. “允许作弊”开关：现在单人世界里命令总能用，生存世界也能 `/give`。要不要照原版加开关，默认开还是关。
2. 模组 jar 里带的函数，装上就每刻跑，没有单独的开关。要不要加。
