# Spec Delta

## MODIFIED Requirements

### Requirement: 按列表顺序各初始化一次

启动时 SHALL 按模组列表的顺序调用每个模组的初始化，每个模组只调用一次。模组在初始化时订阅事件，也注册内容（方块、物品、别名、数据附件类型，见 `content-registry`、`mod-attachments`）。所有模组初始化完以后，事件处理器的集合和注册表都固定下来，游戏运行中不再增减。

#### Scenario: 初始化顺序

- **WHEN** 列表依次是 `a`、`b`、`c`，每个模组初始化时把自己的 id 记到同一个记录里
- **THEN** 建好事件总线后，记录依次是 `a`、`b`、`c`，每个 id 只出现一次

#### Scenario: 初始化后处理器不再变化

- **WHEN** 用同一份模组列表建好事件总线，然后触发同一个事件两次
- **THEN** 两次调用到的处理器一样多，顺序也一样

#### Scenario: 初始化时注册的内容在冻结后查得到

- **WHEN** 列表只有 `rmc_test_a`，它在初始化时注册了方块 `widget` 和附件类型 `counter`
- **THEN** 建好以后能查到方块 `rmc_test_a:widget` 和附件类型 `rmc_test_a:counter`

### Requirement: 游戏装载的模组列表

游戏 SHALL 只有一份模组列表，客户端启动时用它建事件总线和注册表。本变更里列表 SHALL 依次含有 `incontrol` 和 `mcwwindows`，而且这份列表能通过启动检查。

#### Scenario: 列表里有 InControl

- **WHEN** 读取游戏的模组列表
- **THEN** 其中有且只有一个 id 为 `incontrol` 的模组

#### Scenario: 列表里有窗户

- **WHEN** 读取游戏的模组列表
- **THEN** 其中有且只有一个 id 为 `mcwwindows` 的模组

#### Scenario: 游戏的列表能通过检查

- **WHEN** 用游戏的模组列表建事件总线
- **THEN** 启动检查通过

## ADDED Requirements

### Requirement: 测试时只装一部分模组

客户端 SHALL 接受命令行参数 `--mods <id,id,…>`，只装列表里这些 id 的模组（顺序仍按游戏的模组列表）；给了列表里没有的 id SHALL 启动失败，报错里含有那个 id。不给这个参数时装全部模组。这个参数用于跑分和测试，对照"不装某个模组"时的数字。

#### Scenario: 只装 InControl

- **WHEN** 客户端带 `--mods incontrol` 启动
- **THEN** 注册表里查不到 `mcwwindows:oak_window`，事件总线里有 InControl 的处理器

#### Scenario: 不认识的 id

- **WHEN** 客户端带 `--mods incontrol,nothing_here` 启动
- **THEN** 启动失败，报错信息里含有 `nothing_here`

### Requirement: 不装新模组时不变慢

只装和 main 一样的模组（`--mods incontrol`）时，和 main 对照（同一次开机里交替跑，各至少 3 次，比中位数）：挖方块、爆炸、自然生成、随机刻四项基准各自 SHALL NOT 慢超过 2%；客户端跑分的平均帧时间 SHALL NOT 慢超过 2%，1% 低帧 SHALL NOT 比 main 差；启动到标题画面、进世界的时间各自 SHALL NOT 慢超过 5%。

#### Scenario: 四项基准

- **WHEN** 在同一次开机里，本分支和 main 的四项基准程序交替各跑 3 次
- **THEN** 每一项本分支的中位数不超过 main 中位数的 1.02 倍

#### Scenario: 客户端跑分

- **WHEN** 本分支（带 `--mods incontrol`）和 main 的 release 客户端用同一个预设、同一个测试世界交替各跑 3 次跑分
- **THEN** 本分支平均帧时间的中位数不超过 main 的 1.02 倍；1% 低帧时间的中位数不超过 main 的中位数

#### Scenario: 启动和进世界

- **WHEN** 同上，记下每次的启动到标题画面、进世界的时间
- **THEN** 两项本分支的中位数各不超过 main 中位数的 1.05 倍

### Requirement: 装上窗户以后的启动时间

装着全部模组、`run/mods/` 里放着窗户 jar 时，release 客户端启动到标题画面 SHALL 少于 2 秒，进世界 SHALL 少于 1 秒。

#### Scenario: 带窗户启动

- **WHEN** release 客户端装着全部模组、放着窗户 jar，用同一个预设和测试世界跑 3 次
- **THEN** 每次启动到标题画面少于 2000 毫秒，进世界少于 1000 毫秒
