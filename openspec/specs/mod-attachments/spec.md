# mod-attachments Specification

## Purpose

让模组把自己的数据挂在世界、玩家、方块实体上，第一次取时建默认值，可选随存档保存，语义照 NeoForge 的 `AttachmentType` / `IAttachmentHolder`。模组不用再往 `Level`、`Player`、`BlockEntity` 里加字段。

## Requirements

### Requirement: 注册附件类型

模组 SHALL 能在初始化时注册附件类型：id（用这个模组的命名空间）、建默认值的方法、可选的存档写法、死后是否保留。同一个 id 注册两次 SHALL 启动失败，报错里含有这个 id。

#### Scenario: 重复注册

- **WHEN** 模组 `rmc_test_a` 两次注册附件类型 `counter`
- **THEN** 启动失败，报错信息里含有 `rmc_test_a:counter`

### Requirement: 第一次取时建默认值

在一个持有者上取某种附件时，还没有就 SHALL 用默认值建一个存下来再返回，照 NeoForge `IAttachmentHolder#getData`。只问有没有时 SHALL NOT 建。

#### Scenario: 取之前没有，取之后有

- **WHEN** 附件类型 `rmc_test_a:counter` 的默认值是 0；新建的世界先问有没有这个附件，再取它，再问一次
- **THEN** 第一次问是没有，取到的是 0，第二次问是有

### Requirement: 能挂附件的地方

附件 SHALL 能挂在世界、玩家、方块实体上。方块实体被移除（方块被拆掉或者换成别的方块）时，它的附件 SHALL 一起去掉。

#### Scenario: 箱子拆掉后附件没了

- **WHEN** (0,64,0) 的箱子上 `rmc_test_a:counter` 是 5；玩家挖掉箱子，再在同一格放一个新箱子
- **THEN** 新箱子上没有 `rmc_test_a:counter`，取到的是 0

#### Scenario: 三种持有者互不相干

- **WHEN** 世界、玩家、(0,64,0) 的箱子上的 `rmc_test_a:counter` 分别设成 1、2、3
- **THEN** 分别取到 1、2、3

### Requirement: 处理器通过命令改附件

事件处理器 SHALL 通过命令 `SetData` 改附件：指明持有者（世界、做这件事的玩家、某个位置的方块实体）、附件类型和新值，整值替换，照 NeoForge `setData`。命令 SHALL 和其他命令一样在所有处理器调完以后按顺序执行。指明的位置没有方块实体时，这条命令 SHALL 被丢掉，日志写一条警告，警告里含有那个位置。处理器 SHALL 能从事件上下文读到附件的当前值。

#### Scenario: 右键箱子计数

- **WHEN** 右键方块事件的处理器读出被点的方块实体上的 `rmc_test_a:counter`，交出 `SetData` 设成它加 1；玩家空手右键 (0,64,0) 的箱子 3 次
- **THEN** 箱子上的 `rmc_test_a:counter` 是 3

#### Scenario: 那一格没有方块实体

- **WHEN** 处理器交出 `SetData`，持有者是 (0,64,0) 的方块实体，而 (0,64,0) 是石头
- **THEN** 没有东西被改，日志里有一条含 (0,64,0) 的警告

### Requirement: 附件随存档保存

注册时给了存档写法的附件 SHALL 随存档保存，读档后值不变；没给存档写法的 SHALL NOT 保存，读档后是没有。读档时遇到认不得的附件类型 SHALL 在日志里写一条警告（含有那个 id）、跳过，其余照常读；下次保存时它 SHALL 不再出现，照 NeoForge 的做法。

#### Scenario: 三种持有者都读回来

- **WHEN** 世界、玩家、(0,64,0) 的箱子上能存档的 `rmc_test_a:counter` 分别是 1、2、3，保存后重新读档
- **THEN** 分别取到 1、2、3

#### Scenario: 只有附件的方块实体也保存

- **WHEN** (0,64,0) 的箱子是空的、没改过名字，只有 `rmc_test_a:counter` 是 7；保存后重新读档
- **THEN** 箱子上的 `rmc_test_a:counter` 是 7

#### Scenario: 不存档的附件

- **WHEN** 世界上没给存档写法的 `rmc_test_a:scratch` 是 9，保存后重新读档
- **THEN** 世界上没有 `rmc_test_a:scratch`

#### Scenario: 认不得的附件类型

- **WHEN** 用装着 `rmc_test_a` 的模组列表保存了一个世界上有 `rmc_test_a:counter` 的存档，再用不装 `rmc_test_a`、装着 `rmc_test_b` 的模组列表读档，然后保存
- **THEN** 读档成功，日志里有一条含 `rmc_test_a:counter` 的警告；新保存的存档里没有 `rmc_test_a:counter`

### Requirement: 玩家死后的附件

玩家死后重生时，注册时标明死后保留的附件 SHALL 留着原来的值，没标明的 SHALL 去掉，照 NeoForge `AttachmentType.Builder#copyOnDeath`。

#### Scenario: 死后保留和不保留

- **WHEN** 玩家上标明死后保留的 `rmc_test_a:counter` 是 4，没标明的 `rmc_test_a:scratch` 是 9；玩家死亡后重生
- **THEN** `rmc_test_a:counter` 还是 4；没有 `rmc_test_a:scratch`

### Requirement: 附件发给客户端

附件类型 SHALL 能登记怎么写、怎么读（`AttachmentType.Builder#sync`）。挂在生物身上的这种附件，写出来的和上次不一样时 SHALL 发给看得见这只生物的客户端；挂在玩家身上的 SHALL 发给他自己和看得见他的客户端。客户端的模组 SHALL 用同一个取值方法读到它；没登记的 MUST NOT 发。方块实体、世界上的附件现在不发。

#### Scenario: 客户端读得到

- **WHEN** 服务端给一头牛设两种附件，一种登记了发给客户端，值是 3，另一种没登记，值是 9
- **THEN** 客户端读第一种是 3，读第二种是默认值；服务端去掉第一种以后，客户端读到默认值

#### Scenario: 玩家的附件自己和别人都读得到

- **WHEN** 甲、乙连着同一个服务器，互相看得见；服务端给甲设两种附件，一种登记了发给客户端，值是 3，另一种没登记，值是 9
- **THEN** 甲的客户端在自己身上、乙的客户端在甲身上读第一种都是 3，都没有第二种

### Requirement: 玩家的附件什么时候发

照 NeoForge `AttachmentSync`：玩家进来时 SHALL 把他自己的全部发给他，刚看得见一个人时 SHALL 把那个人的全部发给看的人，重生以后 SHALL 重新发全部、旧身体上的不留。之后设值、去掉、取默认值时新建、模组调 `sync_data` 时 SHALL 只发那一种；没有这些就 MUST NOT 发。头一次给全部时处理器什么也没写的 SHALL 跳过。

#### Scenario: 进来时已经有的

- **WHEN** 甲身上已经有值是 3 的附件，乙这时进来、看得见甲
- **THEN** 乙的客户端在甲身上读到 3

#### Scenario: 进来以后变了

- **WHEN** 甲、乙互相看得见，服务端把甲身上的附件设成 4，再去掉
- **THEN** 甲、乙的客户端先读到 4，之后都没有了

#### Scenario: 直接改了值

- **WHEN** 服务端直接改甲身上已有的那份值，过一刻；再调 `sync_data`
- **THEN** 调之前乙的客户端还是旧值，调之后是新值

#### Scenario: 没变不发

- **WHEN** 甲身上有要发的附件，站着不动走 20 刻
- **THEN** 这 20 刻里乙没有收到附件的包

#### Scenario: 重生

- **WHEN** 甲身上有死后保留的附件和不保留的附件，都发给客户端；甲死了再重生
- **THEN** 甲、乙的客户端在甲身上都读到保留的那种，没有不保留的那种

#### Scenario: 走远再回来

- **WHEN** 甲传送到乙看不见的地方，服务端把甲的附件设成 5，甲再传送回来
- **THEN** 甲的客户端一直跟着服务端，乙的客户端重新看见甲时读到 5

### Requirement: 发不发给某个人

登记时 SHALL 能给处理器（`AttachmentSyncHandler`）：`send_to_player` 看持有者和收的人决定发不发，没写就是都发；写的时候知道是不是头一次给全部，读的时候拿得到上一次的值，读出 None 就是去掉。生物身上的附件 SHALL 同样照 `send_to_player` 办。

#### Scenario: 只发给自己

- **WHEN** 附件的 `send_to_player` 只认持有者自己；服务端给甲设成 3，甲、乙互相看得见
- **THEN** 甲的客户端读到 3，乙的客户端在甲身上没有它；丙后来进来，在甲身上也没有

#### Scenario: 生物身上的不发给某个人

- **WHEN** 附件的 `send_to_player` 不认旁观的人；一头牛身上有这种附件，值是 3
- **THEN** 发给生存模式玩家的数据里有它，发给旁观者的没有

#### Scenario: 只写变化

- **WHEN** 处理器头一次写全部、之后只写新添的一项，读的时候接在上一次的值后面；服务端先后添了三项，乙在第二项以后进来
- **THEN** 甲、乙的客户端读到的都是同样的三项
