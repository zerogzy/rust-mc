## MODIFIED Requirements

### Requirement: Carry On 在模组列表里

游戏的模组列表 SHALL 有 `carryon`（Carry On 2.12.4，26.3 版的手工移植，搬运的逻辑和画法都在模组里）。它的语言文件从 `run/mods/` 里的 jar 读；jar 不在时 SHALL 照常启动。

#### Scenario: 列表里有 Carry On

- **WHEN** 查游戏的模组列表
- **THEN** 里面有 id 是 `carryon` 的模组

#### Scenario: 不放 jar 也能启动

- **WHEN** 模组目录是空的，模组列表里有 `carryon`
- **THEN** 启动成功，日志里有一条同时含 `carryon` 和 `2.12.4` 的警告

## REMOVED Requirements

### Requirement: 不装时搬不起来

**Reason**: 手上搬着的东西改成模组自己的附件，不装模组就没有这份数据，"不装时已经搬着的还能放下"不再成立（和 NeoForge 上拿掉模组一样）；不装时右键照常由下面的需求接着管。
**Migration**: 见「不装时没有搬运」。

## ADDED Requirements

### Requirement: 不装时没有搬运

模组列表里没有 `carryon` 时，玩家 SHALL 搬不起方块和动物，引擎里没有搬运的规则和数据。

#### Scenario: 不装时右键照常

- **WHEN** 模组列表只有 `incontrol`；两手空着，潜行着右键一个箱子
- **THEN** 箱子还在原处

### Requirement: 搬起和放下

照 `PickupHandler`、`PlacementHandler`。两手空着、按着搬运键右键存着东西的方块或不太大的动物时，SHALL 连里面的东西一起搬到手上，不掉东西、不触发破坏和掉落事件。搬着时右键方块 SHALL 放下，方块的朝向这类照新位置，里面的东西和其余状态照旧；放置事件被取消、或者那里放不下时，东西 SHALL 还在手上，放一声"噗"。搬着动物右键另一只动物 SHALL 摞上去。

#### Scenario: 搬箱子

- **WHEN** 生存模式玩家潜行、两手空着右键一个装着 3 个圆石的箱子，转身，右键地面
- **THEN** 原来那一格空了，新的那一格是箱子，里面是 3 个圆石，手上没有搬着东西，没有掉落物

#### Scenario: 放置被取消

- **WHEN** 另一个模组取消了放置事件，玩家搬着箱子右键地面
- **THEN** 那里没有箱子，手上还搬着箱子

#### Scenario: 搬蜂箱

- **WHEN** 玩家搬起住着 2 只蜜蜂的蜂箱，走一刻，再放下，走一刻
- **THEN** 没有蜜蜂飞出来，新位置的蜂箱里还是 2 只

### Requirement: 搬着东西时的限制

搬着东西时，玩家 SHALL 走得慢（方块看里面有多少东西，动物看大小），不能挖、不能打（`hitWhileCarrying` 开着就能）、不能换快捷栏、丢东西、换手，捡来的东西不放进空着的主手格。死了 SHALL 把搬着的放在旁边，没有空地就掉成物品。

#### Scenario: 搬着时不能打

- **WHEN** 配置是默认值，玩家搬着一个箱子左键一只羊
- **THEN** 羊没有掉血

#### Scenario: 死了放在旁边

- **WHEN** 玩家搬着装着 3 个圆石的箱子死了，游戏走 1 刻
- **THEN** 3 格以内有一个箱子，里面是 3 个圆石

### Requirement: 搬着的东西存进存档

手上搬着的方块（连里面的）和动物 SHALL 随玩家存档，读档后还搬着。

#### Scenario: 搬着箱子存档再读

- **WHEN** 玩家搬着装着 3 个圆石的箱子，存档，再读
- **THEN** 手上还是那个箱子，里面是 3 个圆石
