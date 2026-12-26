## ADDED Requirements

### Requirement: attribute 命令

`attribute <目标> <属性> get [<倍数>]`、`base get [<倍数>]`、`base set <值>`、`base reset`、`modifier add <id> <值> add_value|add_multiplied_base|add_multiplied_total`、`modifier remove <id>`、`modifier value get <id> [<倍数>]` SHALL 照 `AttributeCommand`。原版的 40 种属性都认得。`get` 类返回值乘倍数以后去掉小数。

#### Scenario: 看和改基础值

- **WHEN** 对一头猪执行 `attribute @e[type=pig,limit=1] max_health get`、`… base set 40`、`… get 2`、`… base reset`、`… base get`
- **THEN** 依次返回 10、1、80、1、10；反馈是 `commands.attribute.value.get.success`、`commands.attribute.base_value.set.success`、`commands.attribute.value.get.success`、`commands.attribute.base_value.reset.success`、`commands.attribute.base_value.get.success`

#### Scenario: 修饰符

- **WHEN** 给玩家的 `max_health` 加 `t:a` 10 `add_value`、`t:b` 0.5 `add_multiplied_base`、`t:c` 1 `add_multiplied_total`，再看值
- **THEN** 值是 90，返回 90；`modifier value get t:b 10` 返回 5；去掉 `t:c` 以后是 45

#### Scenario: 已经有了和没有

- **WHEN** 同一个 id 再加一次；去掉不存在的 `t:nosuch`；看不存在的 `t:nosuch`
- **THEN** 依次报 `commands.attribute.failed.modifier_already_present`、`commands.attribute.failed.no_modifier`、`commands.attribute.failed.no_modifier`

#### Scenario: 没有这种属性

- **WHEN** 对猪执行 `attribute … attack_damage get`；对掉落物执行 `attribute … max_health get`；属性写 `minecraft:nosuch`
- **THEN** 依次报 `commands.attribute.failed.no_attribute`、`commands.attribute.failed.entity`、`argument.resource.not_found`

#### Scenario: 夹在上下限里

- **WHEN** 玩家执行 `attribute @s max_health base set 5000`，再 `get`、`base get`
- **THEN** 值是 1024，基础值是 5000

### Requirement: 玩家的属性

玩家 SHALL 有 `Player.createAttributes` 的那些属性，改了 SHALL 马上影响：生命上限、移动、潜行、跳、上台阶、重力、摔落伤害、触及距离、挖掘速度、攻击、护甲、击退、憋气、着火时间、第三人称镜头距离。没有改过时每个数 SHALL 和没有这个功能时相等。死了重生 SHALL 留下基础值、去掉修饰符。

#### Scenario: 生命上限

- **WHEN** 满血的玩家执行 `attribute @s max_health base set 6`，再 `base set 40`
- **THEN** 血先变成 6，再改大时还是 6，之后能回到 40

#### Scenario: 移动

- **WHEN** 玩家在平地上往前走 20 刻；基础速度改成 0.2 再走 20 刻
- **THEN** 后一次走得比前一次远，稳定下来的每刻位移是两倍

#### Scenario: 跳和重力

- **WHEN** `jump_strength` 改成 0.84 跳一次；还原，`gravity` 改成 0.04 跳一次
- **THEN** 两次都跳得比平常高；`gravity` 是 0 时跳起来不落下

#### Scenario: 摔落

- **WHEN** 从 10 格高摔下；`safe_fall_distance` 改成 8 再摔；还原，`fall_damage_multiplier` 改成 0 再摔
- **THEN** 依次掉 7、2、0 点血

#### Scenario: 够得着多远

- **WHEN** 生存的玩家看着 7 格外的石头；`block_interaction_range` 改成 8；`entity_interaction_range` 改成 6 打 5 格外的猪
- **THEN** 石头先点不到、后来点得到；猪打得到

#### Scenario: 挖掘和攻击

- **WHEN** `block_break_speed` 改成 2 挖石头；`attack_damage` 改成 5、空手蓄满力打猪
- **THEN** 挖的刻数是原来的一半（向上取整）；猪掉 5 点血

#### Scenario: 没改过

- **WHEN** 加一个修饰符再去掉，走、跳、摔、挖同样的刻数，和从没碰过属性的玩家比
- **THEN** 位置、速度、血完全相等

#### Scenario: 重生

- **WHEN** 基础生命改成 40、加一个 +10 的修饰符，死了重生
- **THEN** 生命上限是 40，血是 40，修饰符没了

### Requirement: attributes 的 NBT

生物和玩家的 NBT 里 SHALL 有 `attributes`：改过的每一种一项 `{id, base, modifiers:[{id, amount, operation}]}`，没有修饰符时不写 `modifiers`。`summon`、`data` 命令写进去 SHALL 当场起作用，不认识的属性和这个实体没有的 SHALL 跳过。SHALL 随存档。

#### Scenario: 召唤时带上

- **WHEN** 执行 `summon pig ~ ~ ~ {attributes:[{id:"minecraft:max_health",base:40d},{id:"minecraft:nosuch",base:1d}],Health:40f}`
- **THEN** 猪 40 点血，`attribute … max_health base get` 返回 40

#### Scenario: 读出来

- **WHEN** 给猪的 `movement_speed` 加修饰符 `t:a` 0.1 `add_value`，执行 `data get entity … attributes`
- **THEN** 里面有 `id` 是 `minecraft:movement_speed`、`base` 是 0.25、`modifiers` 里有 `t:a` 的一项

#### Scenario: 存和读

- **WHEN** 改了玩家和猪的基础值、各加一个修饰符，存了再读
- **THEN** 都还在，值和存之前相等
