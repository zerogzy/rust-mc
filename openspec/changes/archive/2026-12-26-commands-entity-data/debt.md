# commands-entity-data 欠下的事

## 没跑的

- 跑分（命令线不跑）。每刻多一次清扫：有生物或掉落物被命令碰过时，扫一遍它们还在不在；展示实体每帧重新拼顶点，数量很多时要多久没量过。

## 还选不到的实体

- 盔甲架、物品展示框、点着的 TNT、下落的方块、扔出去的东西、拴绳结：引擎里各有各的表，`@e` 选不到，`summon` 列为缺。

## 存得住、没有效果的

- 生物的 `NoAI`、`Silent`、`NoGravity`、`Invulnerable`、`Glowing`、`Fire`、`Air`、`attributes`、`equipment` 等，掉落物的 `Thrower`、`Owner`、`Health`：读写和存档都对，但不改变实体的行为。
- `CustomName` 只在反馈、选择器 `name=`、文字组件里用；头顶不画名字，`CustomNameVisible` 没有效果。
- `Passengers`：不展开成一起召唤的实体，当多出来的键存着；骑着的关系也不写进 NBT。

## 和原版不一样的

- 生物载入 NBT 时，没写的 `PersistenceRequired`、羊的 `Color`、`Rotation`、`Motion` 保持原样；原版回到默认值。别的键没写就回到默认值，同原版。
- NBT 的键按字母序写出来，原版按存的次序。
- 实体的次序：玩家、生物、掉落物、命令实体；`sort=arbitrary` 时原版按它自己的实体表。
- UUID 用到时才给，没被命令碰过的实体存档里没有。
- `Health` 写 0 的生物等到下一次受伤或更新才死。
- `execute on origin` 没有结果，玩家的 `attacker` 也没有：引擎没记东西是谁扔的、玩家是谁打的。生物的 `attacker` 不进存档。
- 物品的组件只认 `minecraft:damage`、`minecraft:custom_name`，写别的会丢（下一个变更 `commands-items` 做）。
- 方块实体只认容器的 `Items`、`CustomName`、告示牌、熔炉的四个计时、漏斗的冷却；别的键忽略。战利品箱（`LootTable`）等 `commands-items`。

## 展示实体的画面

- 没做插值（`interpolation_duration`、`teleport_duration`）、`brightness`、阴影、发光描边、`view_range`。
- `item_display` 的 `head`、`on_shelf` 摆法按不变换画。
- `see_through` 不穿墙；文字一行只有一种颜色。
- 不按视锥剔除。

## 联机

- 命令实体在命令引擎里，不是世界的实体：联机时要另加包同步给客户端（留言板已写"接口："）。
