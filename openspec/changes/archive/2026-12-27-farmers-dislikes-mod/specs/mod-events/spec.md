## ADDED Requirements

### Requirement: 用骨粉的事件

用骨粉之前 SHALL 触发 `BonemealEvent`（照 NeoForge：位置、方块），取消时不催、不扣；处理器说"成功"时不催但算用掉。

#### Scenario: 取消骨粉

- **WHEN** 处理器取消小麦的 `BonemealEvent`，玩家对着 `age=3` 的小麦用骨粉
- **THEN** 小麦还是 `age=3`，骨粉没少

#### Scenario: 处理器自己办了

- **WHEN** 处理器把 `BonemealEvent` 标成成功，玩家对着 `age=3` 的小麦用骨粉
- **THEN** 小麦还是 `age=3`，骨粉少一个

### Requirement: 耕地随机刻和堆肥桶的事件

耕地每次随机刻 SHALL 触发 `FarmlandRandomTick`；从堆满的堆肥桶里拿东西（右键、漏斗）时 SHALL 触发 `ComposterExtract`，处理器能换掉出来的东西。原版和 NeoForge 都没有这两个事件，原模组用 mixin 做；名字是本项目自己起的。

#### Scenario: 耕地随机刻

- **WHEN** 耕地过 10 次随机刻
- **THEN** 处理器收到 10 次，位置是这格

#### Scenario: 换掉堆肥桶出的东西

- **WHEN** 处理器把 `ComposterExtract` 的结果换成泥土，玩家右键堆满的堆肥桶
- **THEN** 掉出来的是泥土，桶空了；没有处理器时掉骨粉

### Requirement: 吃完喝完的事件

玩家吃完、喝完手里的东西，饥饿值、数量、换成的容器都结算以后 SHALL 触发 `UseItemFinish`（NeoForge `LivingEntityUseItemEvent.Finish`），带着吃之前的那叠和手里剩下的。处理器改了剩下的，手里 SHALL 变成它。

#### Scenario: 换掉剩下的

- **WHEN** 模组把喝完奶桶剩下的换成别的东西，生存玩家喝完一桶奶
- **THEN** 手里是模组换的那样，不是空桶
