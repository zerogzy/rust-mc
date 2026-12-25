# Design

## Context

命令引擎在 `sim/src/commands/`，执行函数通过 `Host` 拿到 `Level`、`Player`、`Mobs`（`vanilla-commands` design.md D2）。同时有五条线在改代码：联机甲在把一刻的次序收进 `Game::tick`，联机乙在拆 `Streamer`，命令乙、地形会话也在往命令引擎里加命令。所以新状态尽量不加 `Host` 的方法、不改别人会改的函数签名，新代码放新文件。

## Goals / Non-Goals

**Goals:** 见 proposal。7 条命令的语法树、权限、语言键、返回值照 26.3；规则表和原版逐条一致；默认值下行为不变。

**Non-Goals:**

1. 引擎没有对应功能的规则不为它造功能（幻翼、袭击、命令方块、下界传送门等），只存值。
2. 冒险模式（引擎只有生存、创造、旁观）。
3. 刻速大于 20 时玩家自己的身体不加速（见 D5）；联机后服务端和客户端各自的刻速由联机甲接。
4. 规则的设置界面（原版"编辑游戏规则"界面）。

## Decisions

### D1 状态放在 `sim::level::Level`

`Level` 多四个字段：`game_rules: GameRules`、`difficulty: Difficulty`、`default_mode: GameMode`、`tick: TickRate`。`Host::level()`、`Edits`（`self.lv`）、`Game` 都拿得到，不用加 `Host` 的方法。

拿不到 `Level` 的两处每刻抄一份：

- `Player`：`Player::world: gamerules::ForPlayer`（四种伤害、自然回血、难度），由 `Level::brief(&mut Player)` 写。
- `Mobs`：`Mobs::world: gamerules::ForMobs`（生成、敌对生成、破坏、掉落、难度），由 `Level::brief_mobs(&mut Mobs)` 写。

`Level::brief` 同时把非旁观玩家的位置写进 `Level::players: Option<Vec<DVec3>>`（火的蔓延半径要用；`None` = 没人抄过，当作玩家就在旁边，免得不调 `brief` 的测试里火不烧）。

两个结构的 `Default` 就是原版默认值，没人抄也和现在一样。`game` 每刻在生物更新、玩家身体更新之前调；`modtest::Game::tick` 也调。

没用的另一种：给 `mob::Env` 加字段。`Env` 在十几个测试里用结构字面量建，加字段全要改。

### D2 规则表从原版导出

`tools/命令导出/gamerules.py` 读 `reference/原版源码-26.3/net/minecraft/world/level/gamerules/GameRules.java` 的 `registerBoolean`、`registerInteger`，写 `crates/sim/data/gamerules.txt`：每行 `id 类型 默认值 最小 最大 分类`。要求特性开关的（`max_minecart_speed` 要 `MINECART_IMPROVEMENTS`）不导出：默认特性下原版不注册它，`/gamerule` 里没有。

新文件 `sim/src/gamerules.rs`（`rules.rs` 已经是配方和掉落表）里用宏写一张同样的表（每条一个常量 `Rule::KEEP_INVENTORY` 之类，值是下标），单元测试逐行对 `gamerules.txt`。读规则是数组取下标，随机刻这种热路径不查字符串。

值只有布尔和整数两种，统一存 `i32`（布尔 0、1）。`/gamerule` 的返回值照原版：布尔 0、1，整数是它自己。

### D3 哪些规则起作用

引擎有对应功能的在原来写死的地方读规则（位置见 tasks.md 第 3 组）：

`advance_time`、`advance_weather`、`block_drops`、`entity_drops`、`mob_drops`、`drowning_damage`、`fall_damage`、`fire_damage`、`freeze_damage`、`natural_health_regeneration`、`keep_inventory`、`immediate_respawn`、`random_tick_speed`、`spawn_mobs`、`spawn_monsters`、`mob_griefing`、`tnt_explodes`、`block_explosion_drop_decay`、`mob_explosion_drop_decay`、`tnt_explosion_drop_decay`、`water_source_conversion`、`lava_source_conversion`、`fire_spread_radius_around_player`、`spread_vines`、`max_snow_accumulation_height`、`players_sleeping_percentage`、`respawn_radius`、`show_death_messages`、`send_command_feedback`、`max_command_sequence_length`、`max_command_forks`、`max_block_modifications`。

其余的引擎没有对应功能，只存值，列进 `debt.md`。

几条要说明的：

- `advance_time`：停的是一天里的时刻（`Game::time`），游戏刻 `Level::time` 照走，同原版。不和玩家的暂停键共用 `Time::paused`。
- `fire_spread_radius_around_player`：照 `FireBlock`、`BaseFireBlock` 的用法，−1 不限，0 不蔓延，否则只在离玩家这么多格以内蔓延。
- `max_snow_accumulation_height`：0 不积雪，1 以上积到这么多层（照 `ServerLevel.tickPrecipitation`）。
- `players_sleeping_percentage`：单人时照原版 `SleepStatus`，要睡的人数是 `max(1, ceil(人数 × 百分比 / 100))`，大于 100 时永远凑不够，躺着不跳夜；0 时也要 1 个人睡。
- `spawn_monsters`、和平难度："敌对"指生物类型的分类是 `MobCategory::Monster`（模组注册的类型带分类）。内置的 23 种没有一种在原版或原模组里是怪物分类，不受影响；主动打人的野狼、郊狼、熊照 `LivingEntity.canAttack`，和平时不把玩家当目标。
- `mob_griefing`：引擎里生物改方块的几处（吃草、偷吃庄稼、老鼠翻箱子、麻雀啄庄稼、狐狸踩蛋）照原版对应生物的写法都看这条规则；蜜蜂授粉、下蛋、产奶不算。羊吃草在规则关着时照原版 `EatBlockGoal` 不改方块、照样算吃到（长毛）。
- `spawn_mobs`：关着时每刻的自然生成和第一次见到区块时的成群生成都不做，害虫（老鼠、麻雀进农田）也不来。
- `mob_drops`：关着时 `Mobs::loot` 整个不掉，鞍、拴绳这些身上的东西也不掉（原版里装备掉不掉也看这条）。
- `tnt_explodes`：只管原版的 TNT；模组的火药桶照原模组不看这条规则。
- `show_death_messages`：单人时原版把死亡消息发给全服（就是自己的聊天栏），这里开着时往聊天栏加一行，死亡界面写死因；关着时聊天栏不加，死亡界面的死因是空的（`ServerPlayer.die` 给客户端发空文字）。
- 降水：`random_tick_speed` 是 3 时走原来那一个随机数的判断（结果和以前逐位一样），别的值照原版每次 1/48。

### D4 难度

`Difficulty` 四级，编号 0～3，默认 `Normal`。起作用的地方照原版：

- `FoodData.tick`：和平不掉饥饿值；饿到 0 时掉血的下限（简单 10、普通 1、困难掉到死）。
- `ServerPlayer.tickRegeneration`：和平且 `natural_health_regeneration` 开着，每 20 刻回 1 点血、饱和加 1，每 10 刻饥饿值加 1。
- `Player.hurtServer`：按难度缩放的伤害（生物打的、爆炸）和平是 0，简单 `min(d/2+1, d)`，困难 `d×1.5`。蜂毒照 `Bee.doHurtTarget`：简单没有，普通 10 秒，困难 18 秒。
- `Mob.checkDespawn`：和平时怪物分类的生物消失；`NaturalSpawner`：和平时不生成怪物分类的生物。

单人没有锁定难度和极限模式，不做。

### D5 刻速

`TickRate` 照 `TickRateManager` 加 `ServerTickRateManager`：`rate`（默认 20，最小 1）、`frozen`、`steps`（冻结时还要走几刻）、冲刺的四个量。不存档。

现在客户端和服务端是同一个循环（`Controller::frame`），照原版两端各自的做法这样合：

- 一刻多长：`max(50 ms, 1000/rate ms)`（`Minecraft.getTickTargetMillis`）。刻速低于 20 时整个游戏连玩家一起慢，同原版客户端。
- 刻速高于 20、或者在冲刺：玩家照旧每秒 20 刻；世界的部分（函数文件、生物、世界、掉落物、时间）每帧补跑，叫"只有世界的一刻"。刻速高于 20 时按 `rate − 20` 每秒补；冲刺时每帧补到用掉 15 ms 或者冲刺的刻数走完。原版服务端这时玩家的服务端部分（饥饿、效果计时）也跟着快，这里不快，记进 `debt.md`。
- 冻结：`runs = !frozen || steps > 0`。不 `runs` 时跳过世界的部分（生物、世界、掉落物、时间、天气），玩家照动，函数文件照跑（`MinecraftServer.tickChildren` 里函数在判断之前）。
- 冲刺结束时照 `finishTickSprint` 给一条 `commands.tick.sprint.report`，并恢复冲刺前的冻结状态。
- `tick query` 的三个百分位和平均耗时用最近 100 刻世界部分的耗时（`MinecraftServer.tickTimesNanos` 是 100 个）。

`frame` 里只加：一刻的长度从 `lv.tick` 取、世界那几步前面一个 `runs` 判断、最后调一次新文件 `client/src/tick_rate.rs` 里的补跑。联机甲把一刻收进 `Game::tick` 以后，后合回的一方照这三处接。

### D6 出生点和重生点

- 世界出生点：`Game::world_spawn` 不改类型，旁边加 `world_spawn_angle: [f32; 2]`（偏航、俯仰）。`setworldspawn` 写这两个，在世界出生点周围找到落脚处时玩家朝向用它；原来没有世界出生点的世界（超平坦、真实地球）执行以后就有了。
- 玩家重生点：`Game::spawn: Option<(IVec3, f32)>` 不改类型，旁边加 `spawn_forced: Option<f32>`（强制时的俯仰角）。`spawnpoint` 把 `spawn` 设成（位置、偏航）并标成强制；点床照旧标成不强制。
- 重生照 `ServerPlayer.findRespawnAndUseSpawnBlock`：那格是床就站床边；不是床且强制的，脚下那格和上面一格都能待人（`Block.isPossibleToRespawnInThis`：不是实心、不是液体）就站在那格中间高 0.1 处，朝向用存的；否则说 `block.minecraft.spawn.not_valid`，回世界出生点，重生点清掉。

### D7 存档

`WorldData` 多一项 `game_rules: Option<Value>`，由 `sim::gamerules::save(&Level)` 给：`{"game_rules": {id: 值}, "difficulty": "normal", "game_type": "survival"}`。值照原版 `level.dat` 的写法：布尔写 `true`/`false`，整数写数。读的时候不认识的 id、类型不对或超出范围的值写一条警告、用默认值。世界出生点的朝向、玩家重生点的强制和俯仰角各加一个带默认值的字段。

旧存档没有这些项，读成默认值，行为和以前一样。规则全是默认值、难度普通、默认游戏模式等于玩家的模式时不写这一项（读出来一样），旧存档读进来再存内容不变。

### D8 命令

新文件 `sim/src/commands/cmd/rules.rs`，7 条命令的节点和执行函数。`gamerule` 照 `GameRuleCommand`：每条规则两个字面量（`keep_inventory` 和 `minecraft:keep_inventory`），值的参数按规则的类型和范围。`seed` 照 `SeedCommand`：单人时 `checkPermissions` 是假（`Commands` 构造函数里 `commandSelection != DEDICATED`），权限是 0 级；返回 `(int) seed`。`seed` 的反馈里种子是可点击复制的文字，聊天栏不支持点击，只显示数。

`defaultgamemode` 照原版：`getForcedGameType` 单人时是 null，`enforceGameTypeForPlayers` 返回 0，玩家现在的模式不变。

`exec.rs` 的两个上限、`world.rs` 的 `FILL_LIMIT` 改成读规则；`Ctx::success` 多看 `send_command_feedback`。

`setworldspawn`、`spawnpoint` 要写 `Game` 里的东西，`Host` 加两个带默认空实现的方法 `set_world_spawn`、`set_respawn`（只加不改，别的宿主不用动）。位置的范围照 `Level.isInSpawnableBounds` 按方块算：x、z 从 −30000000 到 29999999，y 从 −20000000 到 19999999；`cmd/mod.rs` 原来的 `spawnable` 用绝对值比，−30000000 被拒绝，一起改对。

### D9 给别的线的接口

- `Level::game_rules`、`Level::difficulty`、`Level::default_mode`、`Level::tick` 是公开字段；联机的线同步给客户端时照原版的包（`ClientboundChangeDifficultyPacket`、`ClientboundTickingStatePacket`、`ClientboundTickingStepPacket`、`ClientboundGameEventPacket` 的 `IMMEDIATE_RESPAWN`）。
- `default_mode` 现在没人读：新玩家进服时用它，联机丙、乙接。

合回时在留言板写一行"接口："。

## Risks / Trade-offs

- [联机甲同时在改 `Controller::frame` 和 `game/src/tick.rs`] → 这两个文件里只加几行，逻辑在新文件；谁后合回谁解冲突。
- [规则多，每条一个判断，漏接或接错地方] → 每条起作用的规则一个场景测试；收尾做变异检查。
- [刻速高于 20 时补跑世界的一刻会让一帧变长] → 每帧补跑有 15 ms 的上限；默认 20 时不走这条路。
- [读规则放在随机刻这样的热路径上] → 数组下标读取；收尾和 main 对照跑一次 `bench_hooks`。

## Migration Plan

旧存档读成默认值。新存档给旧程序读，旧程序跳过不认识的项，再保存时丢掉规则、难度、默认模式。

## Open Questions

无。野狼、郊狼、熊在和平难度下不打玩家是照 `canAttack` 推的；要不要把它们算成怪物分类（和平时消失）等以后迁移原模组时照 jar 看。
