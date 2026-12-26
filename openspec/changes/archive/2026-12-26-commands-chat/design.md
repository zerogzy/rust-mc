# Design

## Context

命令引擎在 `sim/src/commands/`，执行函数通过 `Host` 拿到世界和玩家。命令乙同时在改 `args.rs`、`exec.rs`、`component.rs`、`source.rs` 和 `Commands::save/restore`，所以新代码放新文件，改共用文件时只加行。

写死的 FTB 指令在 `client/src/essentials.rs`，执行要 `&mut App`（开界面、聊天栏、补区块）。模组指令有一套照 Brigadier 写的分发器 `sim::hooks::command`。

## Goals / Non-Goals

**Goals:** 见 proposal。

**Non-Goals:**

1. 联网。`fetchprofile name|id` 照原版查不到时的表现，只有玩家自己的档案查得到。
2. JVM 的飞行记录：没有 JVM，`jfr start` 报原版录制开不起来时的错。
3. 数值提供器里引擎没有对应系统的（附魔等级）和谓词的大部分种类：命令乙的 `commands-items` 接着扩。
4. FTB 指令（D1）。

## Decisions

### D1 写死的 FTB 指令这次不动

用户 2026-12-26 定了把它们搬出底层、做成 `mods/` 下的模组。权限、名字、参数照 jar 都在那个变更里做；这里只让 `/help` 把它们各列一行。

### D2 `help` 由两边合出来

`tree.rs` 加 `usage(level, 路径)`，照 `CommandDispatcher.getSmartUsage`：唯一的子节点接着写，多个子节点写成 `(a|b)`，能在这里停的话子节点加方括号。模组分发器加同样的 `usage`。

无参的 `/help` 要列 FTB 和模组的，`sim` 看不到它们，所以 `Host` 加 `fn more_usage(&self, level) -> Vec<(String, Vec<String>)>`（名字、各行用法），默认是空的，客户端宿主给 FTB 和模组的。`help <命令>` 先在引擎的树里找，再在这里找第一个词。

次序照原版：原版命令按 `Commands.java` 注册的次序，再是 NeoForge 事件里注册的（FTB、别的模组）。引擎的节点另有一张名字次序表 `ORDER`，不在表里的排最后。

玩家死着时指令照常执行，同原版。引擎以前死着只让用 `/help`；用户 2026-12-26 定了"废弃以前的规则，都要遵循原版"，这条作废。

### D3 谁在线

`Host` 加带默认实现的方法，名字照联机丙的建议：

- `fn players(&self) -> Vec<(u128, String)>`：默认是自己一个，UUID 用现有的玩家 UUID。
- `fn send_to(&mut self, id: u128, text: String, color: Option<u32>) -> bool`：默认 id 是自己就 `message`，否则 false。
- `fn player_limit(&self) -> i32`：默认 8（内嵌服务器的上限）。
- `fn dedicated(&self) -> bool`：默认 false。

`permission_level` 我用不到，不立。

消息文字：`me` 用 `chat.type.emote`；`msg` 给发送者 `commands.message.display.outgoing`、给目标 `commands.message.display.incoming`，灰色。聊天栏还不能画斜体，记 `debt.md`。执行者没有 2 级时消息里的 `@a` 不解析、当原文；整条超过 256 个字报 `argument.message.too_long`。

### D4 数据包的名单

新文件 `packs.rs`：

- `Packs { enabled: Vec<String>, disabled: BTreeSet<String> }`，放在 `Commands` 里，存进命令数据的 `datapacks`。
- 找得到的包：`vanilla`（内置，内容在引擎里，不读文件）、三个要特性开关的内置包（`minecart_improvements`、`redstone_experiments`、`trade_rebalance`，特性都没开）、`mod_data`（全部模组 jar，必须启用，照 NeoForge 的 `ResourcePackLoader`；各模组的子包不列出来）、`file/<文件名>`（世界的 `datapacks` 目录）。命令行 `--datapack` 给的包不进名单，一直启用。
- 打开世界时（`MinecraftServer.configurePackRepository`）：名单里还在的照名单，不在 `enabled` 也不在 `disabled` 的新包加到最上面；读不出来的不算。
- `mod_data` 停不掉：`disable` 时下一次重建名单又会加回来，照 `PackRepository.rebuildSelected`。

`session.rs` 先读存档的名单、算出启用的包，再拿去建地形（结构）和命令引擎，两边用同一个函数，不会不一致。运行中停用一个包，结构要重新打开世界才变，因为地形是打开世界时建的；原版也是世界生成的内容重开才变。

`enable`、`disable` 改完名单当场 `reload`，反馈照原版。`create` 写目录，用 `create_new` 一类的调用，不覆盖已有的。`create` 要 4 级。

### D5 数值提供器

`numbers.rs`：浮点和整数共用一个 `enum Num`，从 NBT 解析（json 先换成 NBT，和命令里直接写的走同一条路），`NumCtx::float`、`NumCtx::int` 算。26.3 的 28 种浮点、23 种整数全部能解析；引擎没有维度属性：浮点的照原版只认能变成浮点的 18 个名字，算到时报 `invalid`，记 `debt.md`，整数的原版没有一个属性能用，解析时就报错；附魔等级在命令里没有，照原版当 0 级。

命令里的提供器照 `ResourceOrIdArgument` 先当名字读：`compute default integer 7` 的 `7` 是名字 `minecraft:7`，报没有这个元素；要写数得用 `+7` 或者 `{type:"minecraft:constant",value:7}`。

整数溢出、除以 0、`0^0` 是算术错误，浮点结果不是有限数也算错，命令给 `command.compute.result.*.invalid`、返回 0。引用自己的提供器在载入时查出来，写日志、不载入。

`Library` 多两张表，和函数一起从启用的包读；原版的 30 个从官方 jar 读（和别的数据一样运行时读，不进仓库）。读不到官方 jar 时没有这 30 个。

`conditions.rs` 只做提供器里用得到、又不牵涉物品和实体谓词的：`all_of`、`any_of`、`inverted`、`random_chance`、`match_block`、`time_check`、`weather_check`、`int_value_check`、`float_value_check`、`entity_scores`、`reference`。别的种类解析时报缺，那个提供器不载入并写日志。命令乙做谓词时把这个文件接过去。

### D6 `debug`、`perf`、`jfr`

- `debug start/stop`：`Commands` 记开始的时刻和刻数，`stop` 报秒、刻、每秒刻数，返回每秒刻数取整。和原版一样不写文件。
- `debug function`：`exec.rs` 的 `Ctx` 多 `trace: Option<Box<dyn Tracer>>`，四个点调它（`command`、`ret`、`call`、`error`），没开时只是一次判断。写到 `Host::debug_dir()` 下的 `debug-trace-<日期>.txt`；默认是 None，报 `commands.debug.function.traceFailed`。客户端给存档根目录旁的 `debug/`，测试给临时目录。
- `perf`：节点标上 `dedicated`，`Commands::dedicated` 是真时才注册。`start` 后 200 刻自动停，`stop` 提前停；报告是 zip，里面是这段时间每刻的耗时和系统信息。
- `jfr`：注册（原版在 HotSpot 上就有）；`start` 报 `commands.jfr.start.failed`，`stop` 报 `commands.jfr.dump.failed`。

### D7 `fetchprofile`

`entity` 选到玩家给 `commands.fetchprofile.entity.success`，不是玩家报 `commands.fetchprofile.no_profile`。`name`、`id` 当场返回 1，随后给失败的那一行。不发网络请求：引擎没有账号系统，玩家的名字也不该发给外面。

## Risks / Trade-offs

- [命令乙的 `commands-entity-data` 大改 `exec.rs`、`args.rs`] → 每组开始前合 main；共用文件里只加行。
- [`/help` 有上百行，聊天栏放不下] → 原版也是这样，聊天栏能往上滚。
