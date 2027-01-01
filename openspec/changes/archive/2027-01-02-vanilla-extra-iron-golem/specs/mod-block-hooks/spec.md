# mod-block-hooks 规格增量

## ADDED Requirements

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
