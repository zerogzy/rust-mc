# player-attributes 自查

## 场景对照表

`commands_attribute` 在 sim，`player_attributes` 在 game。

| 需求 | 场景 → 测试 |
|---|---|
| attribute 命令 | 看和改基础值 `get_and_change_base`；修饰符 `modifiers`；已经有了和没有 `modifier_present_or_missing`；没有这种属性 `no_such_attribute`；夹在上下限里 `clamped_to_range`；40 种的默认值和上下限 `all_forty_attributes`；乘倍数后去掉小数 `scale_drops_the_fraction` |
| attributes 的 NBT | 召唤时带上 `summon_with_attributes`；读出来 `read_attributes`、`read_player_attributes`；存和读 `save_and_load`；`data merge` `data_merge_attributes` |
| 玩家的属性 | 生命上限 `生命上限`；移动 `移动`；跳和重力 `跳和重力`、`没有重力不落下`；摔落 `摔落`；够得着多远 `够得着多远`；挖掘和攻击 `挖掘速度`、`攻击伤害`；没改过 `加了又去掉和没碰过一样`；重生 `重生`；正文里其余几样 `潜行上台阶和水里`、`受伤憋气和着火` |

没有单独测试的：第三人称的镜头距离；`attack_knockback`、`mining_efficiency`、`submerged_mining_speed`、`movement_efficiency`；准星选生物的距离在客户端里，测的是 `Player::entity_range`。存和读走 `Attrs::save`、`Mob::save_ext`，没走客户端的存档文件。

## 自查找到的，已改

- 设计写了 `explosion_knockback_resistance` 接在受伤，代码里漏了：炸飞的速度乘上 1 减它，玩家和生物都是。

## 数值抽查（对着 26.3）

- 40 种属性的默认值和上下限照 `Attributes.java` 逐条列在 `all_forty_attributes`。
- 玩家的基础值（`Player.createAttributes`）：攻击 1、移动 0.1、其余是默认值。
- 护甲 20、韧性 0 挨 10 点剩 4（`CombatRules.getDamageAfterAbsorb`）。

## 截图

- `commands:show`（release，`--preset 上次`）：玩家换成生存后仍浮在空中（重力 0）；血条两行，下面一行满，上面一行正在回（上限 40）。前几个变更的内容照旧。

没做的和与原版不同的在 `debt.md`。
