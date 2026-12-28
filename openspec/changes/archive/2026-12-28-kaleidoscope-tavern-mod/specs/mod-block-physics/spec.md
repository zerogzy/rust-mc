## ADDED Requirements

### Requirement: 摔在方块上

生物和玩家落在模组方块上时 SHALL 调它的 `fall_on`（照 26.3 `Block.fallOn`），参数里有落了多高。

#### Scenario: 踩一下

- **WHEN** 玩家从一格高落在这种方块上
- **THEN** `fall_on` 调了一次，高度是落下来的高度

### Requirement: 被扔出去的东西砸到

扔出去的物品撞上模组方块时 SHALL 先调方块的 `on_projectile_hit`（照 26.3 `BlockBehaviour.onProjectileHit`），再调物品的。

#### Scenario: 砸碎

- **WHEN** 扔出去的物品砸到一种会碎的方块
- **THEN** 方块按自己的规则碎了，物品自己的效果也发生了
