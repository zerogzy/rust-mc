# mob-hurt-cooldown Specification

## Purpose

规定生物和玩家受伤后的无敌时间，以及在这段时间里再次受到伤害的结算。更重的一击只结算超过前一击的伤害，较轻或等量的伤害按同一套规则忽略。

## Requirements

### Requirement: 无敌时间里更重的一下

生物受伤后的前 10 刻里再挨打 SHALL 照 26.3 `LivingEntity.hurtServer`，和上一下没算护甲的伤害比：不比它重的 SHALL 不受伤；更重的 SHALL 只扣两下的差额（再算护甲、抗性、附魔），记下这一下的伤害，不重新开始无敌时间，不变红、不击退、不叫。标了 `bypasses_cooldown` 的伤害 SHALL 不受限制。

#### Scenario: 更重的一下

- **WHEN** 牛刚受了 2 点伤，马上又受 5 点
- **THEN** 一共掉 5 点血；第二下没有击退，没有受伤的声音，无敌时间不从头算

#### Scenario: 一样重或者更轻

- **WHEN** 牛刚受了 5 点伤，马上又受 5 点或 2 点
- **THEN** 只掉 5 点血

#### Scenario: 差额打死

- **WHEN** 剩 3 点血的牛刚受了 2 点伤，马上又受 6 点
- **THEN** 牛死了，照常掉东西，没有死亡的声音
