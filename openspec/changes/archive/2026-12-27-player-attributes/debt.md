# player-attributes 没做的、和原版不同的

## 只有数，没有效果的属性

- `scale`（体型）、`bounciness`、`air_drag_modifier`、`friction_modifier`、`flying_speed`、`name_tag_distance`、`below_name_distance`、`spawn_reinforcements`。
- `sweeping_damage_ratio`：来自横扫之刃附魔，附魔不做。
- `waypoint_transmit_range`、`waypoint_receive_range`：定位栏在 `commands-display` 做，它读实体 NBT 的 `attributes`；要换来源改它的 `commands/display.rs` 的 `mob_range`。
- `luck` 只在命令和进度开箱子的战利品里用，钓鱼没有用。

## 生物

- 起作用的有生命上限、移动速度、跟随和引诱的距离、攻击伤害、护甲、韧性、击退、爆炸击退、重力、台阶、安全摔落高度、摔落伤害倍数；跳跃力度、水里、憋气、着火时间只有数。
- 哪种生物有哪些属性按数值表推（会打的有 `attack_damage`，能引诱的有 `tempt_range`），没有逐种照 `DefaultAttributes`；个别种类原版另加的（僵尸的 `spawn_reinforcements`、马的跳跃力度）没有。
- 生物的重力照比例缩放：引擎的生物有自己的重力数，不全是 0.08。

## 玩家

- 护甲、武器的数照旧由装备那边算，不是物品的属性修饰符，`attribute … modifier` 列不出它们；值算进去了。物品组件 `attribute_modifiers` 没有。
- 速度、缓慢、力量这类效果也不挂修饰符，NBT 的 `attributes.modifiers` 里没有。
- 联机时客户端要知道自己的属性（移动在客户端算），协议里的 `update_attributes` 由联机接。
