# 没做的和欠的

## 没做的（design.md 的 Non-Goals）

1. 寻路算法没改：原版 `Path` 的节点、代价、`PathType` 不搬，模组不能换导航。
2. 实体不同步到别的客户端，没有 `SynchedEntityData`；渲染直接读同一只生物。
3. 不给生物起名，`custom_name` 照旧永远是 None。
4. 原有 23 种生物不用 Goal 系统，也不能往它们身上加 Goal。
5. 其余原版 Goal（`LeapAtTargetGoal`、`RangedAttackGoal`、`OpenDoorGoal`、`WaterAvoidingRandomStrollGoal` 等）没有，登记了写警告。
6. `Brain`、`Behavior`、`Sensor` 没有。
7. 玩家没有属性表，不能给玩家加修饰符。
8. 其余属性（`attack_knockback`、`attack_speed`、`step_height`、`scale` 等）登记了不用。
9. 模组生物不带装备，护甲只看属性。
10. 减伤修改器（`addReductionModifier`）、`LivingShieldBlockEvent`、`LivingKnockBackEvent`、`LivingUseTotemEvent` 没有。
11. 玩家受伤前、扣血前、死亡事件里读不到方块实体。
12. 玩家的先后是「受伤后 → 死亡」，和 NeoForge 的「死亡 → 受伤后」相反（`interaction-events` 的现行场景这么定）；生物照 NeoForge。
13. 性能只和 main 对照跑了一次（`bench.md`），没有按性能线验收。

## 欠的

- 有几处扣血手里没有世界：吃辣椒、模组效果回调里的扣血（`EffectCtx::hurt`）。处理器在这些受伤事件里看到的世界全是空气。别的都看得到真的世界；玩家自己每刻的伤害（火、仙人掌、摔落这些）读不到真的光照和群系，只有方块。
- `openspec/specs/interaction-events/spec.md` 的「玩家受伤事件」写着“这次只对玩家触发”，「死亡事件」写着“这次不能取消”，本变更以后过时了。冲刺例外第 6 条不改已有能力的规格，所以没动，由用户定。
- 读档时认不得的附件、属性修饰符写警告后跳过，没有对应的场景测试。
- 稻草人（盔甲架）受伤不触发伤害事件。
