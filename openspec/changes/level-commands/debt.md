# 待办

## 时钟注册表和管理命令（2027-01-02 规划裁定 A）

引擎只登记了主世界和末地两只钟。后续支持数据包时钟注册表时，连同以下已有差异一起处理。路径相对于 26.3 net/minecraft/。

- server/level/ServerLevel.java:1642，forceload 新增票后立即加载区块；当前要等下一次世界准备，先查询到票不代表方块已能读取。
- world/clock/ServerClockManager.java:104，time add 保留小数进度；当前主世界连加零也清零。
- world/timeline/Timelines.java:205，补非周期的 minecraft:early_game，已过时间为时钟总刻数，重复次数为零。
- world/timeline/Timeline.java:112 和 server/commands/TimeCommand.java，周期重复次数先窄化到有符号 int 再计算命令结果；当前直接用 i64 取余。

- 2027-01-02 规划裁定 A：另开任务统一同一世界内无空间限制的 @e 顺序。现有 entity::all 按种类拼接，跨种类的 arbitrary limit 或等距时可能选错。26.3 net/minecraft/world/level/entity/EntityLookup.java 用 Int2ObjectLinkedOpenHashMap 的 byId.values() 按加入顺序遍历。需在实体加入、离开、重载时维护每个世界的顺序，覆盖不同种类交替加入的场景。本次只处理跨世界路由。
