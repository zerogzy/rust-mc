# level-commands Specification

## Purpose

让玩家、控制台和数据包函数在一局里的几个世界间执行命令。规定执行位置怎么换算，选择器查哪些世界，跨世界复制和管理世界时读写哪一份数据。

## Requirements

### Requirement: 命令在哪个世界执行

命令源 SHALL 记住执行维度。照 26.3 的 CommandSourceStack.withLevel、ExecuteCommand 和 DimensionArgument，in 只把 x、z 乘原维度与目标维度的坐标比例之比，保留执行者和朝向。维度条件 SHALL 比较当前执行维度。每条分支、函数和结果回调 SHALL 用建立它时的命令源。维度参数和补全 SHALL 以实际打开的世界为准。

#### Scenario: 换算后放方块
- **WHEN** 主世界比例为 1，rmc_test:cave 为 8，两边区块已加载，从主世界执行 `execute positioned 17 64 -9 in rmc_test:cave run setblock ~ ~ ~ stone`
- **THEN** 洞穴 (2,64,-2) 变石头，主世界两处均不变，玩家位置和维度不变

#### Scenario: 维度条件和返回
- **WHEN** 在洞穴执行 if dimension rmc_test:cave 和 unless dimension minecraft:overworld，分别放石头，再从洞穴 in minecraft:overworld 放泥土
- **THEN** 两块石头只在洞穴，泥土只在主世界，随后普通命令仍在主世界执行

#### Scenario: 缺少维度
- **WHEN** 本局没有 rmc_test:void，分别用它做 execute in、if dimension、unless dimension 的参数
- **THEN** in 和行尾的两个条件都报 `argument.dimension.invalid`；条件后接 run 时按 BuildContexts 和 CommandSourceStack.handleError 静默结束该分支。后续放方块均未执行，下一条主世界命令仍成功

#### Scenario: 函数和结果各用原处
- **WHEN** 主世界用 execute store result block 记下在洞穴执行的函数的返回值，函数在洞穴放石头并 return 7
- **THEN** 主世界目标方块实体的数值变为 7，洞穴同位置的值不变，石头只在洞穴

#### Scenario: 维度补全
- **WHEN** 服务器打开主世界和 rmc_test:cave，没有打开下界，玩家请求补全 execute in 和 clone from 的维度名
- **THEN** 两处都列主世界和洞穴，不列下界

### Requirement: 执行地点和实体所在地

照 EntitySelector 和 ExecuteCommand，带 distance、x、y、z、dx、dy、dz 任一项的选择器 SHALL 只查执行维度，其他选择器 SHALL 跨世界收集后统一排序、限量。@s SHALL 只检验执行者。as 只换执行者，at 换维度、位置和朝向。实体读写 SHALL 落在目标身上，不能用别的世界的同序号实体代替。

#### Scenario: 空间条件
- **WHEN** 两个世界同一位置各有一头牛，在洞穴用 @e[type=cow] 查找，再分别加 distance=0..、x、y、z、dx、dy、dz 单个包含该位置的条件
- **THEN** 不加条件找到两头，七种条件各只找到洞穴的牛

#### Scenario: 跨世界取最近一个
- **WHEN** 主世界的牛离执行点十格，洞穴的牛按坐标相差一格，从主世界用 @e[type=cow,sort=nearest,limit=1] 加标签
- **THEN** 只有洞穴的牛得到标签，对带标签的牛执行 kill 后主世界的牛仍活着

#### Scenario: 分叉和执行者
- **WHEN** 两个世界各有一头牛，在主世界 execute as 每头牛，用 @s 给自己加标签，在执行处放泥土，再 at @s 在脚下放石头
- **THEN** 两头牛各有标签，泥土只在主世界的原执行处，石头各在一头牛脚下，随后玩家仍在主世界

#### Scenario: 跨世界看自己
- **WHEN** 主世界玩家执行 execute in rmc_test:cave，在同一坐标分别用 @s 和带 distance=0.. 的 @a 给玩家加两个不同标签
- **THEN** 玩家只有 @s 加的标签，洞穴没有多出玩家

#### Scenario: 标记实体的空间隔离
- **WHEN** 洞穴里召唤一个 marker，在主世界分别用带距离和不带距离的选择器找它，执行 as 该标记 at @s 放石头，把命令数据存下再恢复
- **THEN** 带距离找不到，不带距离只找到一次，石头只在洞穴，恢复后标记和标签仍在洞穴，主世界列表为空

### Requirement: 在两个世界之间复制

clone SHALL 照 CloneCommands 分别解析起点和目标维度，省略的一端用命令源维度。两端用同一命令源解析坐标，不按维度比例换算。只有同一世界才检查重叠。写之前 SHALL 检查两边加载范围，按原有模式复制方块、方块实体和方块计划刻。

#### Scenario: 同坐标复制
- **WHEN** 两维度比例不同，主世界有装三个泥土的箱子和排好方块刻的方块，用 clone from minecraft:overworld 指定两格，to rmc_test:cave 的目标坐标和起点相同
- **THEN** 返回 2，两个世界的箱子各有三个泥土，洞穴目标有对应的方块刻，拿走一边的物品不影响另一边

#### Scenario: 省略一端并移动
- **WHEN** 在洞穴用 clone from minecraft:overworld 省略 to，masked move 移动一块石头和旁边的空气到洞穴两格泥土上，再省略 from 把石头复制回主世界另一处
- **THEN** 原石头处变空气，洞穴是石头和泥土，主世界另一处是石头

#### Scenario: 写前检查
- **WHEN** 用 move 分别指定不存在的源、存在但未加载的源、未加载的目标，再在同一维度用 normal 复制到重叠范围
- **THEN** 依次报 argument.dimension.invalid、argument.pos.unloaded、argument.pos.unloaded、commands.clone.overlap，两边方块和箱子内容不变

### Requirement: 各世界的管理命令

forceload 和 worldborder SHALL 只管执行维度。time SHALL 按执行维度类型的 default_clock 选择服务器共用的钟，显式 of 和 query gametime 不依赖默认钟。

#### Scenario: 强制加载和边界分开保存
- **WHEN** 主世界和洞穴各强制加载一个不同的区块，在洞穴设边界直径 80，中心 (2,3)，保存重开，分别查询，再在洞穴 forceload remove all
- **THEN** 重开后两边各查到自己的区块，反馈带各自维度名，只有洞穴的边界改变，最后主世界仍有一张强制票，洞穴没有

#### Scenario: 选钟
- **WHEN** 洞穴默认钟为 minecraft:the_end，在洞穴 time set 100，主世界查询两个钟
- **THEN** 末地钟为 100，主世界钟不变

#### Scenario: 没有默认钟
- **WHEN** 洞穴没有默认钟，在洞穴 time set 100、time of minecraft:overworld set 200、time query gametime
- **THEN** 第一条报 commands.time.no_default_clock 并指出维度类型，第二条把主世界钟设为 200，第三条返回服务器游戏刻数
