# 设计

## D1 恼怒

26.3 的 `NeutralMob` 是接口，末影人、北极熊、狼、蜜蜂都实现它。这边写成 `anger.rs`：字段 `Anger`（还剩几刻、对谁）、trait `NeutralMob`（从自己的字段里取 `Anger`）、几个泛型函数，和 `ResetUniversalAngerTargetGoal`。末影人改用它，行为不变。

## D2 给登记的生物加的接口

- `MeleeAttackGoal::tick_with`：最后一步 `checkAndPerformAttack` 由子类给；连带 `can_perform_attack`、`reset_attack_cooldown`、`is_time_to_attack`。
- `NearestAttackableTargetGoal::interval`、`follow_distance`：构造参数 `randomInterval` 和重写的 `getFollowDistance`。
- `HurtByTargetGoal` 公开；`GoalCtx::alert_others_if` 照重写的 `alertOther` 挑叫谁。
- `GoalCtx::any_nearby`：身边一块地方里有没有某种生物。
- `MobView::burnt_by_surroundings`：最近一次受伤的原因在标签 `panic_environmental_causes` 里。
- `EntityClass::water_slow_down`（`getWaterSlowDown`，不写是 0.8）。

一群里几只小的（`AgeableMobGroupData`）不用新接口：`finalizeSpawn` 里读写一群共用的数据，写在模组的 `animal.rs`，以后的动物共用。

## D3 站起来

26.3 只同步站没站着，几刻站到位由客户端自己数。这边和史莱姆的压扁一样由服务端数、一起同步，画的时候两刻之间照样插值。
