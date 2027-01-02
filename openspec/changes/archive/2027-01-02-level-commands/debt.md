# 待办

## 时钟注册表和管理命令（2027-01-02 规划裁定 A）

引擎只登记了主世界和末地两只钟。后续支持数据包时钟注册表时，连同以下已有差异一起处理。路径相对于 26.3 net/minecraft/。

- server/level/ServerLevel.java:1642，forceload 新增票后立即加载区块；当前要等下一次世界准备，先查询到票不代表方块已能读取。
- world/clock/ServerClockManager.java:104，time add 保留小数进度；当前主世界连加零也清零。
- world/timeline/Timelines.java:205，补非周期的 minecraft:early_game，已过时间为时钟总刻数，重复次数为零。
- world/timeline/Timeline.java:112 和 server/commands/TimeCommand.java，周期重复次数先窄化到有符号 int 再计算命令结果；当前直接用 i64 取余。

- 2027-01-02 规划裁定 A：另开任务统一同一世界内无空间限制的 @e 顺序。现有 entity::all 按种类拼接，跨种类的 arbitrary limit 或等距时可能选错。26.3 net/minecraft/world/level/entity/EntityLookup.java 用 Int2ObjectLinkedOpenHashMap 的 byId.values() 按加入顺序遍历。需在实体加入、离开、重载时维护每个世界的顺序，覆盖不同种类交替加入的场景。本次只处理跨世界路由。

- 统一审查 1：沿用原有 clone move 高度行为。26.3 CloneCommands.java 检查起点和加载范围，目标末端超高时放置失败可能损失源格；现有实现也如此，跨世界时两边高度可不同。若要另加整段高度保护，须先定与原版的差异。
- 统一审查 1：旧有损坏存档的标记 ID 达 u32::MAX 后继续召唤可使计数溢出。另查 commands/mod.rs 读档和 entities.rs 分配编号的上限。
- 统一审查 3，2027-01-02 规划裁定 A：`/tp`、`/spreadplayers`、`/spectate` 碰到别的维度里的实体时报"暂不支持跨维度传送"，什么都不改。entity-travel 变更要实现跨维度传送、去掉这条限制（`Ctx::all_in` 的五处调用，在 `tp_pos`、`tp_entity`、`spread`、`spectate` 里），并列进它的 tasks.md。
- 统一审查 4：在别的维度执行 `spectate <标记>`、标记和旁观者同在一个世界时，标记检查只查执行世界、查不到就跳过，会附到标记上（26.3 `SpectateCommand` 一律拒绝）。改法是用 `c.beside(t, …)` 读目标；随 entity-travel 一起改。
- 统一审查 3（性能，可选）：`commands/slots.rs` 查次维度里玩家的 `container.*` 时每个格子换一次世界；`commands/loot/mod.rs` 的掉落物谓词经 `entity::get` 每次复制该世界全部掉落物。都要加分支，留后。
