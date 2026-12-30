## REMOVED Requirements

### Requirement: 效果冒的粒子

**Reason**: 玩家身上的原有效果也要冒（规划会话 2026-12-30 07:41 定照 26.3），原来有一个场景正相反。
**Migration**: 换成「身上的效果冒粒子」，别的场景都搬过去。

## ADDED Requirements

### Requirement: 身上的效果冒粒子

照 `LivingEntity.tickEffects`：活着的玩家和生物身上有开着粒子的效果时，每刻 SHALL 有 1/4 的概率（隐身的 1/15）冒一个粒子，身上的效果全是信标这类（`ambient`）给的时概率再乘 1/5。从这些效果里随机挑一种，位置在身体的范围里随机。粒子默认是 `minecraft:entity_effect` 加效果的颜色；注册时写了粒子的用那种。关掉粒子的效果 SHALL NOT 冒。自己和看得见的别人 SHALL 都看到。

#### Scenario: 模组效果冒自己颜色的粒子

- **WHEN** 玩家有 `bleeding`（颜色 `0xAA0000`）4000 刻，走 400 刻
- **THEN** 冒出的粒子都是颜色 `0xAA0000` 的 `minecraft:entity_effect`，数量在 60 到 140 之间，位置都在玩家身体的范围里

#### Scenario: 关掉粒子就不冒

- **WHEN** 玩家有关掉粒子的 `bleeding`，走 400 刻
- **THEN** 没有冒出粒子

#### Scenario: 用注册时写的粒子

- **WHEN** 效果 `rmc_test_a:marked` 注册时写了粒子 `rmc_test_a:ember`，玩家有它，走 100 刻
- **THEN** 冒出的都是 `rmc_test_a:ember`

#### Scenario: 生物身上的原版效果

- **WHEN** 一头牛有中毒 1000 刻，走 200 刻
- **THEN** 冒出的粒子都是 `minecraft:entity_effect`，颜色是 `0x87A363`

#### Scenario: 玩家身上的原版效果也冒

- **WHEN** 玩家有速度，走 400 刻
- **THEN** 冒出的粒子都是颜色 `0x33EBFF` 的 `minecraft:entity_effect`，数量在 60 到 140 之间

#### Scenario: 隐身和信标给的少冒

- **WHEN** 一个玩家有隐身，另一个只有 `ambient` 的速度，各走 3000 刻
- **THEN** 隐身的冒 140 到 260 个，另一个冒 100 到 200 个

#### Scenario: 别的客户端看得到

- **WHEN** 专用服务器上一个玩家有速度，另一个在旁边看 200 刻
- **THEN** 两个客户端都收到这种颜色的粒子
