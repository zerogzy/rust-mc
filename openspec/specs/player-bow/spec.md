# player-bow Specification

## Purpose

玩家照原版 26.3 拉弓射箭：拉多久射多远多疼，打生物和别的玩家，射出去的箭能捡回来；拉弓时弓的贴图、手臂和视野跟着变，别人也看得见。骷髅的弓和箭也归这里管样子。装着 `vanilla_extra` 才有弓。

## Requirements

### Requirement: 拉弓射箭

装着 `vanilla_extra` 时，玩家拿着弓按住右键 SHALL 开始拉弓，松手时照 26.3 `BowItem.releaseUsing` 射箭：拉了 t 刻的力道是 `((t/20)² + 2·t/20) / 3`，最大 1；力道不到 0.1 不射。箭速是力道乘 3，散布 1，加上玩家自己的速度（站在地上时不加竖直的）；力道满 1 的箭是暴击箭。

#### Scenario: 拉满

- **WHEN** 生存模式的玩家按住 20 刻后松手
- **THEN** 射出一支暴击箭，速度约 3 格每刻，朝着玩家看的方向，箭少 1 支，弓掉 1 点耐久，放 `entity.arrow.shoot`

#### Scenario: 点一下就松

- **WHEN** 按住 2 刻就松手
- **THEN** 不射箭，箭和耐久都不变

#### Scenario: 拉到一半

- **WHEN** 按住 10 刻后松手
- **THEN** 箭速约 1.25 格每刻，不是暴击箭

#### Scenario: 换了手里的东西

- **WHEN** 拉着弓时换到快捷栏的另一格
- **THEN** 不射箭，箭不变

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

### Requirement: 玩家的箭

玩家射的箭 SHALL 照 `AbstractArrow.onHitEntity` 打生物和别的玩家：伤害是速度乘 2 向上取整，暴击箭再加 0 到一半加 1；打中算玩家打的。刚射出来还没离开玩家身边时 SHALL 打不到自己，离开以后落回来 SHALL 打得到。

#### Scenario: 打中僵尸

- **WHEN** 玩家对着 5 格外的僵尸拉满射一箭
- **THEN** 僵尸掉血、往后退，把玩家当成目标

#### Scenario: 射死了掉东西

- **WHEN** 玩家用箭射死一只生物
- **THEN** 只有玩家打死才掉的东西照掉（引擎还没有经验球）

#### Scenario: 朝天上射

- **WHEN** 玩家笔直朝上射一箭，站着不动
- **THEN** 箭落下来时能打到自己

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

### Requirement: 拉弓的样子

拉着弓时，弓的贴图 SHALL 照 `items/bow.json` 换：开始拉是第一张，拉到 0.65（13 刻）是第二张，0.9（18 刻）是第三张。第一人称的弓 SHALL 照 `ItemInHandRenderer` 往后拉、拉满时抖；第三人称 SHALL 照 `HumanoidModel.ArmPose.BOW_AND_ARROW` 两臂举弓。

#### Scenario: 三张贴图

- **WHEN** 拉弓 1、13、18 刻
- **THEN** 画的是 `bow_pulling_0`、`bow_pulling_1`、`bow_pulling_2`；松手后回到 `bow`

#### Scenario: 别人看得见

- **WHEN** 联机时另一个玩家在拉弓
- **THEN** 他两臂举着弓
- **AND** 弓的贴图跟着他拉的刻数换

#### Scenario: 骷髅的弓

- **WHEN** 骷髅拉弓 1、13、18 刻
- **THEN** 它手里的弓画的是 `bow_pulling_0`、`bow_pulling_1`、`bow_pulling_2`；射出去后回到 `bow`

#### Scenario: 视野收窄

- **WHEN** 玩家拉弓拉满
- **THEN** 他的视野收到原来的 0.85 倍（照 `getFieldOfViewModifier`，乘选项里的视场角效果）；松手后回来

### Requirement: 附了魔的弓

弓上的力量、冲击、火矢、无限 SHALL 照 26.3 `AbstractArrow`、`ProjectileWeaponItem` 起作用。箭 SHALL 记住射它的弓，射出去以后换了手里的东西不影响。

#### Scenario: 力量

- **WHEN** 用力量 V 的弓拉满，射中没有护甲的牛
- **THEN** 箭自己的基础伤害还是 2，射中时加上力量的 3 再乘速度，等于按 5 算

#### Scenario: 冲击

- **WHEN** 用冲击 II 的弓射中牛
- **THEN** 牛沿箭飞的方向多退一段，速度和 26.3 的公式一样

#### Scenario: 火矢

- **WHEN** 用火矢的弓射中牛
- **THEN** 箭带着火飞，牛着火 5 秒；箭穿过水以后不点火

#### Scenario: 无限

- **WHEN** 生存玩家用无限的弓、身上有 1 支箭，射一次
- **THEN** 箭还是 1 支，射出去的那支捡不起来；身上一支都没有时拉不开弓
