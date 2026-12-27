## Context

照原版 26.3 `world/entity/ai/attributes/`、`LivingEntity`、`Player`、`server/commands/AttributeCommand`。

引擎里已有的：`mob/attributes.rs` 有 `calculate_value`、修饰符、生物的取值；`Attribute` 认八种，别的是 `Other(id)`。玩家身上的数写在用它的地方：`WALKING_SPEED`、`JUMP_STRENGTH`、`GRAVITY`、`STEP_HEIGHT`、`MAX_HEALTH`、触及距离 4.5 和 3；效果、负重、装备各自往上加。

## Goals / Non-Goals

**Goals:** 命令照原版；改了玩家和生物的属性看得出来；没改过的一位不差。

**Non-Goals:** 物品的 `attribute_modifiers` 组件；把引擎原有的效果、装备都改写成修饰符。

## Decisions

### D1 属性表

`crates/sim/src/attribute.rs` 一张表：名字、默认值、下限、上限，照 `Attributes.java` 抄全部 40 种。`Attribute::named(id)` 认全部，不带命名空间的当 `minecraft:`；`range()` 查表。

生物有哪些：`createLivingAttributes` 的 26 种加 `follow_range`；动物加 `tempt_range`；伤害不是 0 的加 `attack_damage`；模组类型再加它登记的。玩家照 `Player.createAttributes`。问没有的报 `commands.attribute.failed.no_attribute`。

### D2 玩家的属性

`Vitals` 里放 `attrs: Attrs { bases, modifiers }`，平时是空的。取值 `Attrs::value(a, 基础值, 引擎加的, 引擎乘的)`：引擎原有的东西（冻伤减速、龙血加血、负重、迅捷）当成 `add_value` 和 `add_multiplied_total` 参加计算，次序照 `calculateValue`。

每个用到的地方先问这种属性动没动过，没动过走原来的式子。这样没改过的一位不差，移动的对照测试不受影响。

`attribute get` 报的是起作用的那个数，包括装备和效果。

### D3 起作用的属性

| 属性 | 接在哪 |
|---|---|
| `max_health` | `Vitals::max_health`，变小时血跟着压下来 |
| `max_absorption` | 有基础值或修饰符时，伤害吸收不超过它 |
| `movement_speed`、`sneaking_speed`、`movement_efficiency`、`water_movement_efficiency` | 走、潜行、减速方块、水里 |
| `jump_strength`、`gravity`、`step_height` | 跳、下落、上台阶 |
| `safe_fall_distance`、`fall_damage_multiplier` | 摔落伤害 |
| `block_interaction_range`、`entity_interaction_range` | 准星；创造模式的 +0.5、+2 照旧加在上面 |
| `block_break_speed`、`mining_efficiency`、`submerged_mining_speed` | 挖掘 |
| `attack_damage`、`attack_speed`、`attack_knockback` | 攻击 |
| `armor`、`armor_toughness`、`knockback_resistance`、`explosion_knockback_resistance` | 受伤 |
| `oxygen_bonus`、`burning_time` | 憋气、着火 |
| `camera_distance` | 第三人称 |

其余的只有数，记 `debt.md`。

### D4 生物的基础值

`MobExt` 多一张 `bases`，`attribute_base_value` 先查它。最大生命、移动、护甲、击退、攻击、跟随距离原来就走 `attribute_value`，改了基础值跟着变；没查的地方补上。

### D5 NBT 和存档

键 `attributes`：一串 `{id, base, modifiers:[{id, amount, operation}]}`。读出来照 `AttributeMap.pack`：只写客户端要知道的和改过的；这里写改过的。`summon`、`data merge` 写进去的当场起作用，不认识的跳过。玩家的跟着玩家存。

## Risks / Trade-offs

- [移动、跳、下落的式子是和原版逐位对照过的，插一步可能差最后一位] → 没动过属性时不走新路；测试断言没动过时结果相等。
- [联机时客户端自己算移动，要知道自己的属性] → 现在单机同一份 `Vitals`；同步归联机，记 `debt.md`。
