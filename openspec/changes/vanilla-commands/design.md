# Design

## Context

模组指令（`sim/src/hooks/command.rs`）的执行函数拿到的是只读世界，改动交成延后命令。函数文件做不到这样：上一行 `setblock`，下一行 `execute if block` 就要看到新方块。所以原版命令另写一套引擎，直接读写世界。物品栏在 client，不在 sim，引擎通过一个接口用它。

别的变更同时在改 `hooks/mod.rs`、`mob/mod.rs`、`player.rs`、`vitals.rs` 和 client 的 `main.rs`、`hooks.rs`、`interact.rs`，新代码放新文件。

## Goals / Non-Goals

**Goals:** 见 proposal 的 What Changes。解析、执行次序、返回值、反馈和报错的语言键都照 26.3。

**Non-Goals:** 下面这些只解析、列为缺，执行到时报错：

1. 实体和方块的 NBT（`data … entity`、`data … block`、`execute store … entity|block`、选择器的 `nbt=`、方块谓词的 `{…}`）。
2. 物品的数据组件和组件谓词。`give`、`setblock` 等带着它们时忽略那部分照样执行。
3. 引擎没有的实体种类、粒子。
4. 进度、谓词、物品修饰器、战利品、`bossbar`、`dialog`、队伍，以及上面没列的原版命令。没列的命令：整行只认开头的命令名，后面不检查。
5. 掉落物、下落的方块、箭等不是生物的实体：选择器选不到。
6. 主世界以外的维度。
7. 单人“允许作弊”开关：照旧总是最高权限，等用户定。

## Decisions

### D1 自己的引擎，放 `sim/src/commands/`

| 文件 | 内容 | 照 |
|---|---|---|
| `nbt.rs`、`snbt.rs`、`path.rs` | NBT 值、文字格式、路径 | `net/minecraft/nbt`、`NbtPathArgument` |
| `tree.rs` | 节点、解析、补全 | brigadier `CommandDispatcher` |
| `args.rs`、`selector.rs`、`coords.rs` | 参数类型 | `commands/arguments` |
| `source.rs`、`exec.rs` | 执行者、执行队列 | `CommandSourceStack`、`commands/execution` |
| `cmd/*.rs` | 各命令 | `server/commands` |
| `scoreboard.rs`、`function.rs` | 记分板；函数库、宏、排期 | `world/scores`、`commands/functions`、`ServerFunctionManager` |
| `ids.rs` | 原版 id 清单 | 导出 |

`hooks/command.rs` 的 `Text`、`CommandError`、`Feedback`、`PermissionLevel`、`Reader` 直接用。没有把模组指令搬到新引擎上：模组的执行函数靠只读世界加延后命令，换掉要改接口。

### D2 宿主接口 `Host`

`Host` 让引擎拿到 `Level`、`Player`、`Mobs`、方块编辑、物品栏，以及聊天栏和标题的输出。client 和测试各实现一份。改动当场生效。引擎自己的状态（记分板、标签、存储、排期、函数库）在 `Commands` 里，不塞进 `Level`、`Mob`、`Player`。

实体标签按生物编号记。生物没有 UUID，记分板里用由编号拼成的 UUID 形状的名字（`00000000-0000-0000-0000-<编号>`）。编号读档后会变，所以存档时换成“存活生物里的第几只”，读档时换回来。

### D3 解析一次，执行多次

函数文件的每行在读入时解析成 `Parsed`：一串阶段（每次重定向一个阶段），参数已读成值；选择器、相对坐标、记分项名在执行时才求值。宏行在代入参数后解析，每个函数缓存 8 组参数，照 `MacroFunction`。

### D4 执行队列

照 `ExecutionContext`：双端队列，新入口插到队头；每个修饰阶段、每次调函数、每次执行命令各花 1 个配额，上限 65536（`max_command_sequence_length` 默认值）；分叉上限 65536。帧、`return`、`return run`、多个函数累加结果的规则照 `BuildContexts`、`FunctionCommand`、`ReturnCommand`。`store` 和函数的返回值用回调链传。

### D5 缺的内容

解析时把用到但引擎没有的东西记进 `Parsed::missing`。判断“原版有”用 `data/vanilla_ids.txt`（方块、物品、实体、粒子、效果的 id，脚本从参考源码抽出）：清单里有、引擎没有的算缺；清单里也没有的照原版报错。执行到缺的东西时报 `command.exception`，文字写明缺什么；给物品、放方块时只是忽略多出来的部分。

### D6 数据包

先读模组 jar 的 `data/`（按 jar 文件名），再读世界存档目录的 `datapacks/`：里面的目录和 zip，有 `pack.mcmeta` 的才算，按名字排序。同名函数后读的盖掉先读的；标签合并，`"replace": true` 清掉前面的。zip 按不可信数据处理：单个条目最多 1 MiB，名字不拼成磁盘路径。模组 jar 指已经装上的模组；只有数据的 jar 改名成 `.zip` 放进 `datapacks/`。

### D7 每刻在哪跑

照 `MinecraftServer.tickChildren`：函数在世界更新之前。client 在每刻的玩家事件之后、世界更新之前调 `Commands::tick`：先跑 `#load`（重载后第一刻）、`#tick`，再跑到点的排期（原版的排期在随后的世界更新里跑，次序一样）。

### D8 存档

`world.json` 里多一项 `commands`：记分板、标签、存储（SNBT 文字）、排期、随机序列。不另开文件：标签和分数记的是第几只生物，要和生物同一次写进去，中途断电也不会对错。没有这一项就是空的；旧版游戏读新存档时不认识这一项，跳过。

### D9 文字组件

`tellraw`、`title` 的参数是 SNBT 写的文字组件。支持 `text`、`translate`、`with`、`score`、`selector`、`nbt`＋`storage`、`extra`、`color` 和列表。聊天栏一行只有一种颜色，取第一个有颜色的。

## Risks / Trade-offs

- [排期原版在世界更新中跑，这里在世界更新之前] → 和 `#tick` 的先后一致，差别只在同一刻的天气、时间推进先后，记进 debt.md。
- [函数写了死循环] → 配额用完就停，写一条日志。
- [数据包每刻跑很多命令，拖慢游戏] → 解析结果复用；没有 `#tick` 函数和排期时每刻只查两个空表。收尾不跑分，记进 debt.md。
- [id 清单和引擎对不上] → 单元测试检查引擎的 `minecraft:` 生物都在清单里。

## Migration Plan

旧存档的 `world.json` 没有 `commands` 这一项，读成空的；新存档给旧版本读，旧版本跳过不认识的项，再保存时丢掉命令数据，别的不受影响。

## Open Questions

单人“允许作弊”开关仍等用户定。
