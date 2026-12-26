# 没做的和已知的差别

## 写死的 FTB 指令

照旧不看权限，`/help` 里只有名字、没有参数。下一个变更把它们搬成 `mods/` 下的模组，权限、名字、参数那时照 jar 做。

## 命令

- `fetchprofile name|id` 不联网：只有玩家自己的档案查得到，别的报查不到。
- `jfr` 没有 JVM，`start` 报原版录制开不起来时的错。
- `perf` 的报告里只有每刻耗时和系统信息，没有原版的线程转储、实体清单等。
- `version` 里的构建时间写死成 26.3 发布时的，按 UTC 写。
- 聊天栏不能画斜体，`msg` 的话是灰色的正体。
- `/help` 有一百多行时，聊天栏只留最近 100 行，同原版。

## 数据包

- 停用 `vanilla` 包，只有数值提供器没了；引擎自带的标签、配方、战利品表不受影响。原版这样做会把它们一起去掉。
- 运行中停用一个包，里面的结构要重新打开世界才没有。
- 要特性开关的三个内置包（`minecart_improvements`、`redstone_experiments`、`trade_rebalance`）启用不了，引擎没有特性开关；原版没开特性时也一样。

## 数值提供器和谓词

- 维度属性的提供器算不出来（报 `invalid`）：引擎没有环境属性系统。
- `inputs`、`terms` 只能写一列，写标签（`#…`）的不载入，写日志。
- `match_block` 的 `nbt`、`components` 不支持，用到的谓词不载入。
- 谓词只做了 `all_of`、`any_of`、`inverted`、`random_chance`、`match_block`、`time_check`、`weather_check`、`int_value_check`、`float_value_check`、`entity_scores`；别的等命令乙的 `commands-items` 接着扩。用到没做的谓词的提供器不载入。
