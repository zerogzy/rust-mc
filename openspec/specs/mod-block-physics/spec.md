# mod-block-physics Specification

## Purpose

模组方块怎么和身体打交道：坐上去和站起来、落下来弹起、底下空了自己掉下去、碰到就挨打、摔在上面、被扔出去的东西砸到，都照 26.3 或 NeoForge 的方法名。

## Requirements

### Requirement: 坐在方块上

模组方块被右键时 SHALL 能让这个人坐上去，由模组给出坐的位置和朝向；按潜行、方块没了 SHALL 下来。同一个座位上有人时，模组 SHALL 查得到。

#### Scenario: 坐下和站起来

- **WHEN** 甲右键模组的凳子，乙再右键同一张，甲按潜行
- **THEN** 甲坐在给的位置上，乙坐不上去；甲下来以后乙能坐

#### Scenario: 凳子拆了

- **WHEN** 甲坐着的时候凳子被拆掉
- **THEN** 甲站起来了

### Requirement: 方块弹人

模组方块 SHALL 能改站在上面的人起跳的力气，和落在上面以后往上弹多快、摔多少伤害；按着潜行时 SHALL 不弹。没有登记的方块 SHALL 和原版一样。

#### Scenario: 落下来弹起

- **WHEN** 玩家从 5 格高落到登记了弹起的方块上
- **THEN** 往上的速度是模组给的那个数，没有受伤

#### Scenario: 起跳更高

- **WHEN** 玩家站在登记了起跳力气的方块上起跳
- **THEN** 起跳的速度是原版的那么多倍

### Requirement: 方块自己掉下去

模组方块 SHALL 能像沙子一样变成掉落的方块（照 `FallingBlockEntity.fall`），落地以后 SHALL 变回同一个状态。

#### Scenario: 底下空了

- **WHEN** 模组的碟子底下的方块被挖掉，模组让它掉
- **THEN** 它落到下面的地上，状态不变

### Requirement: 碰到就挨打

模组 SHALL 能让一块范围里的玩家和生物挨打；创造模式的玩家 SHALL 不受伤。

#### Scenario: 吊扇打人

- **WHEN** 生存模式的玩家站在通了电的吊扇的扇叶里，再走到外面
- **THEN** 在扇叶里掉血，走开以后不掉

### Requirement: 人拆方块以前先告诉方块

玩家拆一格模组方块时，SHALL 在方块没掉以前调它的 `player_will_destroy`（照 26.3 `Block.playerWillDestroy`），参数里有是不是创造模式。

#### Scenario: 拆上半格的冰箱

- **WHEN** 创造模式的玩家拆两格高的冰箱的上半格
- **THEN** 下半格也没了，不掉东西

### Requirement: 掉东西时看得到方块实体

`BlockDrops` 事件 SHALL 带着被拆那一格的方块实体（没有就是空的），模组能按里面存的改掉的东西。

#### Scenario: 画过的门垫

- **WHEN** 拆一块画过的门垫
- **THEN** 模组从事件里读得到画，掉的门垫带着这张画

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

### Requirement: 模组方块的站位和踩踏

模组方块 SHALL 能重写放在这里站不站得住（`canSurvive`），站不住 SHALL 放不下；SHALL 能在玩家踩着它的每一刻收到通知（`stepOn`），通知里能让玩家受自己登记的伤害类型的伤。没有重写的 SHALL 照它继承的原版类。

#### Scenario: 站不住放不下

- **WHEN** 模组方块说脚下只能是耕地，放在石头上，再放在耕地上
- **THEN** 石头上放不下，耕地上放下了

#### Scenario: 踩着受伤

- **WHEN** 模组方块在 `stepOn` 里让踩着的人受 1 点伤，玩家站上去
- **THEN** 玩家少了 1 点血

### Requirement: 身子在方块里

模组 SHALL 能按标签登记身子碰着时每刻做什么而不去掉方块的碰撞（`BlockBehaviour.entityInside`），方块 SHALL 能让身子在里面时走得慢（`makeStuckInBlock`）。

#### Scenario: 花椒叶

- **WHEN** 玩家站在花椒叶里 45 刻
- **THEN** 玩家受过伤
