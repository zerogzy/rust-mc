# net-effects Specification

## Purpose

规定世界的一次性表现（声音、粒子、世界事件、爆炸、方块事件）怎样由服务端写成包、发给多远的玩家，客户端怎样只照收到的包放，以及收到坏包时怎么办。单人和联机同一条路。

## Requirements

### Requirement: 世界的表现走下行包
一刻里权威一侧交出的声音、粒子和别的一次性表现 SHALL 变成包发给玩家，客户端 SHALL 只照收到的包放，同一刻里放。单人和联机 SHALL 是同一条路。原版有对应包的 SHALL 用原版的包，没有的 SHALL 用 `rust_mc:show`。

#### Scenario: 挖掉一个方块
- **WHEN** 世界里一格方块碎了，走完这一刻
- **THEN** 玩家收到编号 2001 的 `ClientboundLevelEvent`，位置是那一格，`data` 是那种方块；客户端同一刻拿到这件事

#### Scenario: 每一种表现都到
- **WHEN** 每一种表现各交出一件
- **THEN** 客户端按同样的次序拿到同样的内容

#### Scenario: 渲染代码不直接读
- **WHEN** 搜客户端里直接读权威一侧表现列表的地方
- **THEN** 只有名单里写明的几处

#### Scenario: 生物死后的白烟

- **WHEN** 一头牛死了，过 20 刻
- **THEN** 它消失的那一刻正好冒一次 20 颗 `minecraft:poof`，灰白的，散在左右各一个身宽、整个身高里（`LivingEntity.makePoofParticles`）

### Requirement: 只发给够近的玩家
声音 SHALL 发给 `SoundEvent.getRange` 以内的玩家：音量大于 1 时是 16×音量格，否则 16 格。世界事件、爆炸、方块事件 SHALL 发给 64 格以内的。`playsound` 和 `stopsound` 的 SHALL 不看远近。

#### Scenario: 声音远近
- **WHEN** 离玩家 15 格、17 格各放一个音量 1 的声音，30 格处放一个音量 2 的
- **THEN** 收到 15 格和 30 格的，收不到 17 格的

#### Scenario: 世界事件远近
- **WHEN** 离玩家 63 格、65 格各碎一个方块
- **THEN** 只收到 63 格的

#### Scenario: 专用服务器上的两个人
- **WHEN** 专用服务器上两个人相距 2000 格，其中一人旁边碎了一个方块
- **THEN** 近的那个收到世界事件，远的收不到

#### Scenario: 命令放的声音
- **WHEN** `playsound` 交出一个离玩家 100 格的声音
- **THEN** 玩家收到

### Requirement: 爆炸
音量是 4 的爆炸 SHALL 发 `ClientboundExplode`，客户端放声音和烟。别的音量 SHALL 只发声音，不出烟。

#### Scenario: 普通爆炸
- **WHEN** 玩家 10 格外有一次威力 3 的爆炸
- **THEN** 收到 `ClientboundExplode`，中心和半径对得上，同时没有另外的爆炸声

#### Scenario: 枪的爆炸
- **WHEN** 音量 4.01 的爆炸
- **THEN** 只收到一个 `entity.generic.explode` 的声音

### Requirement: 停声音
`stopsound` SHALL 发 `ClientboundStopSound`，带着写了的类别和名字；没写的 SHALL 空着。

#### Scenario: 只写类别
- **WHEN** 执行 `/stopsound @s music`
- **THEN** 客户端拿到类别是音乐、名字空着的停声音

### Requirement: 箱盖和钟
箱盖开合和钟响 SHALL 走 `ClientboundBlockEvent`，客户端 SHALL 按包里的方块分清是哪一种。

#### Scenario: 开箱子和敲钟
- **WHEN** 一个箱子打开，一口钟被从东面敲响
- **THEN** 客户端拿到那一格的开盖和另一格从东面来的钟响

### Requirement: 烟花一刻走一步
烟花爆炸的效果 SHALL 每个游戏刻只推进一次，不管模组这一帧发了什么。

#### Scenario: 几颗星的烟花
- **WHEN** 放一个三颗星、不闪烁的烟花，每刻推进
- **THEN** 三颗星在第 0、2、4 刻爆开

### Requirement: 坏的包不影响游戏
读不出来的表现 SHALL 丢掉，不断开、不崩，别的照放。

#### Scenario: 内容不对
- **WHEN** 收到一个 `rust_mc:show`，种类不认识，另一个内容只有一半，之后来一个正常的声音
- **THEN** 前两个什么也不放，声音照常拿到

### Requirement: 别人动手的声音
玩家放下方块、走路、游泳、弄坏工具时，服务端 SHALL 把声音发给够近的别的玩家，MUST NOT 发给他自己；他自己的客户端 SHALL 当场放。

#### Scenario: 旁边的人放方块
- **WHEN** 两个人相距 5 格，一个放下一块石头
- **THEN** 另一个收到石头的放置声，位置在那一格的中心；放的人收不到

#### Scenario: 离得远
- **WHEN** 两个人相距 40 格，一个放下一块石头
- **THEN** 另一个收不到放置声

#### Scenario: 旁边的人走路
- **WHEN** 两个人相距 5 格，一个在草地上走 5 格
- **THEN** 另一个收到草的脚步声，走的人收不到；潜行走同样远时谁也收不到

### Requirement: 挖掘中的碎屑和敲击声
玩家挖一个方块时，服务端每刻 SHALL 给 64 格内的所有玩家发一个世界事件，连他自己：每 4 刻一次是 2020（碎屑和敲击声），其余是 2019（只有碎屑），`data` 是挖的那一面。客户端 SHALL 照它放。开始挖的那一下 SHALL 只由挖的人自己放。

#### Scenario: 挖一块石头
- **WHEN** 两个人站在一起，一个空手挖石头 8 刻
- **THEN** 两个人都收到 2 次 2020 和 6 次 2019，位置和面都对

#### Scenario: 自己不响两遍
- **WHEN** 单人空手挖石头 8 刻
- **THEN** 敲击声一共 3 次：开始时一次，之后每 4 刻一次

### Requirement: 别人挖的裂纹
玩家挖的那一格的裂纹阶段变了时，服务端 SHALL 给离那一格不到 32 格的别的玩家发 `ClientboundBlockDestruction`；停手、挖掉、换一格时 SHALL 清掉旧的；离开时不清，由客户端到时候去掉（原版也是）。客户端 SHALL 画出来，同时有几处就画几处，同一格只画阶段最大的；400 刻没有更新的 SHALL 去掉。

#### Scenario: 看别人挖
- **WHEN** 两个人站在一起，一个挖石头，挖到一半停手
- **THEN** 另一个看到那一格的裂纹一级级变大，停手后没有了；挖的人收不到自己的

#### Scenario: 两个人各挖一格
- **WHEN** 两个别的玩家各挖一格
- **THEN** 两格都有裂纹

#### Scenario: 很久没有更新
- **WHEN** 收到一个阶段 5 的裂纹，之后 420 刻没有再收到
- **THEN** 那一格不再有裂纹
