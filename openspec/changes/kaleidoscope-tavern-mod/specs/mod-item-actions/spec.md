## ADDED Requirements

### Requirement: 按住用到松手

`ItemUse::start_using` SHALL 让玩家开始按住用手上的物品（照 26.3 `Player.startUsingItem`），最多用给的刻数（`getUseDuration`）。按住时每刻调 `on_use_tick`；松手时 SHALL 调一次 `release_using`（照 26.3 `Item.releaseUsing`），参数里有还剩几刻，行为能改手上这一叠、交出命令。换了手上的东西 SHALL 停下来而且不调。

#### Scenario: 松手

- **WHEN** 按住 12 刻再松手
- **THEN** `release_using` 调了一次，算出来用了 12 刻，改过的物品在手上

#### Scenario: 中途换东西

- **WHEN** 按住时换到别的快捷栏格
- **THEN** 停下来了，`release_using` 没有调

### Requirement: 扔出去的物品

`Level::throw_item` SHALL 让一叠物品照 26.3 `ThrowableItemProjectile` 飞：每刻先看这一步撞没撞上，再走、乘 0.99、按物品给的重力往下掉；世界边界也算撞上，刚出手 5 刻以内不砸扔的人。撞上时 SHALL 调物品行为的 `on_projectile_hit`（照 `Projectile.onHit`）并消失；没有行为的物品只是消失。联机的玩家 SHALL 看得到它飞。

#### Scenario: 砸到方块

- **WHEN** 朝一面墙扔一件带行为的物品
- **THEN** 行为收到撞上的点和那一格，物品没了

#### Scenario: 不砸自己

- **WHEN** 玩家贴着自己扔出去
- **THEN** 前几刻从自己身上穿过去
