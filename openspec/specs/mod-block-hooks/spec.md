# mod-block-hooks Specification

## Purpose

模组方块能照 26.3 的名字给出红石信号、捆绑线信号，决定中键拿到什么、方块实体的组件跟不跟着掉落；没有覆盖这些方法的方块照原来的样子。

## Requirements

### Requirement: 模组方块给红石
模组方块 SHALL 能说自己是红石源、每一面给多少弱红石和强红石，还能给捆绑线；变了以后 SHALL 能只叫那一面的邻居重算。

#### Scenario: 给一面红石
- **WHEN** 模组方块只在一面给红石，那一面和别的面都有红石灯
- **THEN** 只有那一面的灯亮

### Requirement: 掉落和中键照方块实体
模组方块 SHALL 能照方块实体说中键拿到什么；方块实体类型标了 `copies_components` 的，掉落的那个方块物品 SHALL 带上同样的组件。

#### Scenario: 带着数据掉落
- **WHEN** 拆掉标了 `copies_components`、方块实体里有数据的方块
- **THEN** 掉下来的物品带着这份数据

### Requirement: 方块被放上时的回调

模组 SHALL 能给底层的方块登记「被放上了」的回调（照 `BlockBehaviour.onPlace`）：不管谁放的，写进格子以后、通知邻居之前调一次；只换了同一种方块的状态时不调；客户端的预测里不调。没有这种方块时 SHALL 启动失败，报错带名字。

#### Scenario: 谁放的都算

- **WHEN** 玩家放一个登记过的方块；用命令再放一个；把其中一个换个朝向
- **THEN** 回调一共调了两次，给的是新状态、位置和原来的方块

#### Scenario: 回调里拆掉了

- **WHEN** 回调把刚放上的这一格换成空气
- **THEN** 这一格是空气，旁边的方块不会收到放上它的通知

### Requirement: 发射器怎么用一种物品

模组 SHALL 能登记发射器对一种物品的用法（照 `DispenserBlock.registerBehavior`），盖过引擎自己的；投掷器不受影响。用成了换成返回的东西，没成时物品 SHALL 留在里面，响失败的那一声。

#### Scenario: 用成和没用成

- **WHEN** 发射器里放着登记过的物品，前面的条件满足时触发一次，不满足时再触发一次
- **THEN** 头一次用掉一个；第二次个数不变，响 `block.dispenser.fail`
