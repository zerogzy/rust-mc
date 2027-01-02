# Design

## Context

sim 的 Source.level 是权限。当前 in 直接返回原命令源，维度条件只和主世界比，clone 解析了两端的名字却只用一个世界，forceload 的反馈写死主世界。game 的 Seen 已经借到 Game 和 EditWorld，能用 level-set 的 Game::in_level 同时换模拟和地形。命令引擎、计分板、函数和两只钟全服一份。

## Goals / Non-Goals

- 让已有命令在玩家输入、控制台和函数里按同一套规则找世界，保留权限、反馈对象、命令预算和每刻函数的次数。
- 不加传送、不更换玩家所在世界，不扩展可生成的维度或时钟注册表。模组命令宿主留给 level-mods。沿用现有网络和存档。

## Decisions

对照 Horizon 833aa39ae 的 crates/horizon-client/src/game/administration/commands，下文相对路径都从这里算。各组先逐方法核对，再移植能共用的代码，文件头写版本、路径和改动。Horizon 面向 26.4.1，语义以原版 26.3 为准。保留现有命令树和错误类型，不引入 Horizon 的区域服务器、固定维度枚举和资源文件。

### D1 命令源

照 CommandSourceStack.withLevel、DimensionType.getTeleportationScale、DimensionArgument.getDimension 和 listSuggestions、ExecuteCommand.register 和 addConditionals，对照 execute.rs 中的位置换算和来源记录。Source 单加 dimension，复制命令源时一起带走。解析只读名字，执行时查已打开的世界，包括 if 和 unless。补全复用登录维度名单或现有服务端建议通道。

给 Host 加对象安全的按维度临时访问接口，Seen 复用 Game::in_level 的换回保护。Ctx 让队列里的每个重定向、条件、命令和写回调在自己的世界运行。函数继承调用源，分叉不共用可变位置。不能只在解析 in 时换世界，队列稍后才执行。执行者仍用原实体编号，发消息和实际改玩家时单独找人。查不到世界或访问失败不能继续写当前世界。

### D2 选择器

照 EntitySelectorOptions、EntitySelector.findEntities 和 findPlayers、ExecuteCommand 的 as 和 at。移植 selector.rs 的候选世界选择、@s 单独处理和合并后排序。空间限制看选项是否出现，不能从 distance 下限或坐标值是否为零推断。按开世界顺序收集候选，用同一执行坐标计算距离；玩家查询走玩家名单。保留全服唯一 EntityId，按编号找到实体所在世界再取快照和修改；命令实体也要能区分归属。读写实体时恢复原执行世界，at 直接取目标位置，不再缩放。不能把次世界的占位玩家当成在线玩家。

Horizon 的 world/levels/residency.rs 用实体位置索引，execute.rs 的 beside 先查当前世界，找不到才去实体的世界。这里用 Game 已有的 Parked 名单和全局编号。命令实体由 Commands 持有，按维度换入、换出整份列表，沿用已有渲染、交互和同步路径。存档仍是 things 列表，次维度条目才写 dimension。没有打开的维度保留其列表，不参加选择。检查没有维度名的旧条目和跨世界恢复。

### D3 两端复制

照 CloneCommands 的参数构造和 clone、BlockPosArgument.getLoadedBlockPos、LevelTicks.copyAreaFrom，移植 clone.rs 的两端解析、加载检查和快照顺序，核对 clone_payload.rs。先解相对坐标，按源、目标次序查两端角和范围，在同世界才查相交。校验成功后收集源方块、方块实体和方块刻，按现有 masked、filtered、move 和 strict 分支处理，切到目标放置、通知并安排方块刻。不同时持有两份世界的可变借用，不让切换后的容器引用指向另一边。

和 26.3 CloneCommands.java:222 有一处差别（2027-01-02 规划裁定 A）。原版把原始角点传给 LevelReader.hasChunksAt，逆序时可能跳过中间列，后续服务器读方块会加载该列。本引擎读未加载列可能得到空气，照搬会用空气覆盖目标，移动还会清空源。因此先规范化两角，正序、逆序都检查整个范围，缺列时写入前报 argument.pos.unloaded。

### D4 世界管理

照 ForceLoadCommand、WorldBorderCommand 和 TimeCommand 的 getDefaultClock、queryGameTime。对照 command_host/forceload.rs、worldborder.rs、time.rs 的维度、边界和钟访问。沿用本地票和边界接口，反馈用实际维度名。未写 of 时从执行世界的 DimensionType.default_clock 取钟，缺失报维度类型名；显式指定和游戏刻查询单独处理。全服钟不能随切换多走一次。

### D5 验证

game/tests/scenario/level_commands.rs 借用 level_set 的多世界 EditWorld 测试做法，按维度分别记方块、已加载列和高度，用真实命令入口观察结果。server/tests/scenario/level_commands.rs 复用 level_set 的临时数据包、强制票和存档重开，补全走现有联机入口。无需新测试视图。复用默认单人和专服的超平坦洞穴测试世界，凭聊天反馈、两边方块和存档交叉核对。只在命令路径增加工作，若改到每刻路径，按项目规则先测原版分支基线再对照同场景。

## Risks / Trade-offs

- 反复换世界会把正在处理的玩家换成占位符。分别测试跨维度 @s、分叉、函数返回、错误后的下一条命令，检查实际物品和标签。
- 选择器不能提前截断各世界的最近目标。只在需要时遍历全部世界，不复制区块。跨世界复制按现有限量分配，不为超限请求建快照。
- 合车后合入 main，不变基。共用文件动手前先在留言板说明，优先把逻辑放在命令模块。
