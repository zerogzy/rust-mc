## MODIFIED Requirements

### Requirement: 用哪支箭

拉弓 SHALL 照 `Player.getProjectile` 找 `#minecraft:arrows` 里的箭（普通的箭、药箭）：先副手，再主手，再从物品栏第一格往后找。找不到时生存模式 SHALL 拉不开弓；创造模式 SHALL 照样能射，不扣箭，弓不掉耐久。

#### Scenario: 没有箭

- **WHEN** 生存模式的玩家身上没有箭，按住右键
- **THEN** 弓拉不开

#### Scenario: 副手有箭

- **WHEN** 副手和物品栏里都有箭，射一支
- **THEN** 副手的少 1 支，物品栏里的不变

#### Scenario: 药箭在前面

- **WHEN** 物品栏里药箭在普通的箭前面，射一支
- **THEN** 少一支药箭，射出去的是药箭

#### Scenario: 创造模式

- **WHEN** 创造模式的玩家没有箭，拉满射出去
- **THEN** 射得出箭，弓不掉耐久

### Requirement: 捡箭

扎在方块里、不再抖动（7 刻）的箭，玩家碰到 SHALL 照 `AbstractArrow.tryPickup` 捡：生存模式射的谁都捡得起来，物品栏满了捡不起来；创造模式射的只有创造模式的玩家能捡，捡了不多一支；怪物射的捡不起来。捡起来的 SHALL 是射出去的那一支，药水还在。

#### Scenario: 捡回来

- **WHEN** 生存模式的玩家射的箭扎在地上，走过去
- **THEN** 箭没了，物品栏多 1 支，听得见捡东西的声音

#### Scenario: 骷髅的箭

- **WHEN** 玩家走过骷髅射在地上的箭
- **THEN** 箭还在，物品栏不变

#### Scenario: 创造模式射的

- **WHEN** 创造模式射的箭，生存模式的玩家走过去
- **THEN** 箭还在

#### Scenario: 物品栏满了

- **WHEN** 物品栏放不下箭的玩家走过自己的箭
- **THEN** 箭还在

#### Scenario: 捡回药箭

- **WHEN** 射出去的迅捷之箭扎在地上，600 刻以内走过去
- **THEN** 物品栏多 1 支迅捷之箭，和没射过的叠在一起
