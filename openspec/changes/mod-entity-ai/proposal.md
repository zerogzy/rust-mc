# mod-entity-ai

## Why

模组注册的生物现在只能从引擎写死的行为里挑几个开关：不能自己写 Goal，`AvoidEntityGoal`、`MeleeAttackGoal` 登记了不起作用，属性只认最大生命和移动速度，实体不能带自己的字段，伤害和死亡拦不下来。这是冲刺第三波的一项（`mod-entity-ai`），补上以后模组才能写会追着打人的生物、会拦伤害的物品。

## What Changes

- 模组类型的生物改由 Goal 系统驱动（照 26.3 `Goal`、`GoalSelector`）：优先级、互斥标志、`canUse`、`canContinueToUse`、`start`、`stop`、`tick`；模组能自己写 Goal。原有 23 种生物照旧走原来的行为，一行不改。
- 目标选择器（照 `targetSelector`）和常用的原版 Goal：`AvoidEntityGoal`、`MeleeAttackGoal`、`NearestAttackableTargetGoal`、`HurtByTargetGoal`、`LookAtPlayerGoal`、`RandomLookAroundGoal`，加上模组已经在用的 `PanicGoal`、`BreedGoal`、`TemptGoal`、`FollowParentGoal`、`RandomStrollGoal`、`FloatGoal`。
- 实体自己的字段：存档读写（照 `addAdditionalSaveData`、`readAdditionalSaveData`），客户端填渲染状态时读得到；数据附件能挂在生物上。
- 属性修饰符（加、按基础值乘、按总值乘）；攻击伤害、护甲、护甲韧性、击退抗性、跟随范围起作用。
- 伤害事件：`LivingIncomingDamageEvent`（能取消、能改伤害）、`LivingDamageEvent.Pre`（能改最后的伤害）；`LivingDamageEvent.Post` 对生物也发；`LivingDeathEvent` 能取消。
- 试点：Waddles 企鹅的 Goal、字段照 jar 接上；Carry On 受伤时放下搬着的东西。一只会追着打玩家的测试生物，带走真实输入的试玩视图。

## Capabilities

### New Capabilities

- `mod-entity-ai`：Goal 系统、目标选择、常用原版 Goal、实体字段和附件、属性和修饰符、Waddles 的接法。
- `mod-damage-events`：受伤前、扣血前、扣血后、死亡四个事件对玩家和生物的语义，Carry On 的接法。

### Modified Capabilities

没有。冲刺例外第 6 条不改已有能力的规格。`interaction-events` 里有两句说明文字会过时：受伤事件「这次只对玩家触发，生物受伤不触发」、死亡事件「这次不能取消」。那两条需求的场景都还成立。这两句等冲刺结束后再改，记进 `debt.md`。

## Impact

- `crates/sim`：新目录 `mob/ai/`（选择器、Goal、上下文）、新文件 `mob/attributes.rs`、`mob/ext.rs`、`hooks/damage.rs`；`mob/mod.rs`、`mob/types.rs`、`hooks/entity.rs`、`hooks/interaction.rs`、`hooks/mod.rs`、`vitals.rs`、`attach.rs` 加必要的几行。
- `crates/client`：`save.rs`（生物的可选字段）、`modmobs.rs`（渲染状态）、`hooks.rs`、`camera.rs`、`fx.rs`、`interact.rs`（把世界交给受伤判定）；新文件 `play_ai.rs`（试玩视图）。
- `crates/modapi`：导出；`modapi::client::entity` 的渲染状态多一个放模组数据的字段。
- `mods/waddles`、`mods/carryon`；新的测试模组 `mods/testai`（id `rmc_test_ai`，只有 `--mods` 点名时才装）；`crates/modlist`。
- 存档：生物记录多三个可以不写的字段，旧存档照常能读，不升版本。
