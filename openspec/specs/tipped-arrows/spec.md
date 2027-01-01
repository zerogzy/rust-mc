# tipped-arrows Specification

## Purpose

规定药箭的合成、命中效果、粒子表现和发射器行为。箭携带自身的药水内容，命中并造成伤害时施加相应效果，客户端根据同步的数据绘制药箭粒子。

## Requirements

### Requirement: 合成药箭

八支箭围着一瓶滞留药水 SHALL 在工作台合成八支药箭（官方 jar 的 `tipped_arrow` 配方，类型 `minecraft:crafting_imbue`），药水的内容（`potion_contents`）SHALL 原样跟过去，瓶子上别的数据（铁砧起的名字）不跟。九格 SHALL 都有东西、中间那格是滞留药水。模组 jar 里这一类配方 SHALL 一样能用。

#### Scenario: 迅捷之箭

- **WHEN** 工作台中间放滞留型迅捷药水，周围放八支箭
- **THEN** 产出八支迅捷之箭；取出来以后九格各少一个

#### Scenario: 摆错了

- **WHEN** 滞留药水不在正中间，或者少一支箭，或者中间是喷溅型的
- **THEN** 没有产出

#### Scenario: 模组 jar 里的

- **WHEN** 模组 jar 带一条 `minecraft:crafting_imbue`，和几条缺项、产出不认识的
- **THEN** 好的那条合得出来，坏的各写一条带配方 id 的警告、不加载

#### Scenario: 自定义的药水

- **WHEN** 中间的滞留药水有自定义颜色和自定义效果
- **THEN** 药箭的颜色、效果和它一样

### Requirement: 药箭射中

药箭射伤了生物或玩家以后 SHALL 照 26.3 `Arrow.doPostHurtEffects` 给它带的每一种效果，时长乘 `potion_duration_scale`（药箭是 0.125），至少 1 刻，无限的还是无限。瞬时效果 SHALL 也这样加上 1 刻，下一次走效果时作用一次，不当场作用；这时还在箭伤的无敌时间里，伤害只算比箭伤多出来的部分。没射伤的（创造模式的玩家；还在无敌时间里、这一箭又不比上一下重的）SHALL 不给。

#### Scenario: 中毒

- **WHEN** 剧毒之箭（45 秒）射中一头牛
- **THEN** 牛中毒 112 刻

#### Scenario: 瞬间治疗打僵尸

- **WHEN** 治疗之箭射中僵尸，箭伤是 2 点
- **THEN** 僵尸先挨箭的 2 点（护甲减过是 1.92 点），下一次走效果时再掉 4 点（瞬间治疗的 6 点减去箭伤的 2 点）

#### Scenario: 箭伤比瞬时伤害大

- **WHEN** 拉满弓射治疗之箭打僵尸，箭伤不小于 6 点
- **THEN** 僵尸只掉箭伤

#### Scenario: 射不伤的

- **WHEN** 剧毒之箭射中创造模式的玩家
- **THEN** 箭弹开，玩家没有中毒

### Requirement: 药箭的粒子

带药水的箭飞的时候 SHALL 每刻冒两个药水颜色的 `entity_effect`，扎在方块里 SHALL 每 5 刻冒一个，别的客户端也看得到。扎满 600 刻 SHALL 一次冒 20 个，然后变成普通的箭。

#### Scenario: 别人看得到

- **WHEN** 联机时一个人射出剧毒之箭
- **THEN** 另一个人的客户端上箭带着剧毒的颜色，飞的时候冒粒子

#### Scenario: 药没了

- **WHEN** 药箭在地上扎了 600 刻
- **THEN** 不再冒粒子，捡起来是一支普通的箭

#### Scenario: 普通的箭

- **WHEN** 射出一支普通的箭
- **THEN** 不冒 `entity_effect`

#### Scenario: 自己的世界里

- **WHEN** 单人世界里一支箭飞出去，扎在方块里
- **THEN** 自己的客户端上它往下掉时低头，扎进去抖 7 刻，扎着时按每 5 刻一个冒粒子

### Requirement: 发射器射箭

发射器 SHALL 把箭和药箭射出去（`ProjectileDispenseBehavior`：速度 1.1，散布 6），放发射的声音；射出去的箭谁都能捡。投掷器 SHALL 照旧吐出来。

#### Scenario: 射中前面的

- **WHEN** 发射器里有一支剧毒之箭，对着一头牛通电
- **THEN** 牛受伤、中毒，发射器空了

#### Scenario: 投掷器

- **WHEN** 投掷器里有一支箭，通电
- **THEN** 前面掉出一支箭
