## ADDED Requirements

### Requirement: damage 命令

`damage <目标> <数值> [<种类>] [at <位置> | by <实体> [from <实体>]]` SHALL 照 `DamageCommand` 打一下目标，没写种类是 `minecraft:generic`。打不动时 SHALL 报 `commands.damage.invulnerable`：创造和旁观的玩家（种类有 `bypasses_invulnerability` 标签的除外）、受伤冷却里、展示实体、`marker`、`interaction`。掉落物有 5 点血，打完就没了。

#### Scenario: 打生物

- **WHEN** 对一头 10 点血的猪执行 `damage @e[type=pig,limit=1] 3`
- **THEN** 猪剩 7 点血，反馈是 `commands.damage.success`，返回 1；马上再执行一次报 `commands.damage.invulnerable`

#### Scenario: 打玩家

- **WHEN** 生存的玩家没有护甲，执行 `damage @s 5 minecraft:magic`；换成创造再执行一次，再执行 `damage @s 5 minecraft:out_of_world`
- **THEN** 第一次掉 5 点血；第二次报 `commands.damage.invulnerable`；第三次打得动

#### Scenario: 谁打的

- **WHEN** 执行 `damage @e[type=wolf,limit=1] 1 minecraft:player_attack by @s`
- **THEN** 狼还手，目标是玩家；`execute as @e[type=wolf] on attacker` 是玩家

#### Scenario: 从哪里打来的

- **WHEN** 猪在 (0, 64, 0)，执行 `damage @e[type=pig,limit=1] 1 minecraft:mob_attack at 5 64 0`；另一头猪用 `minecraft:generic`
- **THEN** 前一头往 −x 退；后一头不退（`no_knockback`）

#### Scenario: 打掉落物

- **WHEN** 对一个掉落物执行两次 `damage @e[type=item,limit=1] 3`
- **THEN** 两次都返回 1，第二次以后掉落物没了

#### Scenario: 没有这个种类

- **WHEN** 执行 `damage @s 1 minecraft:nosuch`
- **THEN** 报 `argument.resource.not_found`

### Requirement: 伤害种类

伤害种类 SHALL 从官方 jar、模组 jar 和数据包的 `damage_type/` 读，标签从 `tags/damage_type/` 读；没有官方 jar 时原版的 51 种照样在。用 `damage` 打的时候 SHALL 照种类算：`bypasses_armor` 不减护甲、`bypasses_resistance` 不减抗性提升、`bypasses_cooldown` 不看受伤冷却，`is_fire` 被抗火挡掉，`is_fire`、`is_fall`、`is_drowning`、`is_freezing` 归各自的游戏规则管；`scaling` 决定随不随难度变；`exhaustion` 是消耗的饱食度；死亡消息用 `death.attack.<message_id>`。

#### Scenario: 护甲

- **WHEN** 玩家穿着全套钻石甲，执行 `damage @s 10 minecraft:mob_attack`，等冷却过去再执行 `damage @s 10 minecraft:magic`
- **THEN** 前一次掉的血少于 10，后一次正好 10

#### Scenario: 难度

- **WHEN** 困难难度，执行 `damage @s 4 minecraft:mob_attack by @e[type=pig,limit=1]`；换成没有 `by` 的再来一次
- **THEN** 前一次掉 6 点，后一次掉 4 点

#### Scenario: 抗火和规则

- **WHEN** 玩家有抗火，执行 `damage @s 1 minecraft:lava`；没有抗火、`fall_damage` 关着，执行 `damage @s 1 minecraft:fall`
- **THEN** 都报 `commands.damage.invulnerable`

#### Scenario: 数据包的种类

- **WHEN** 数据包有 `damage_type/laser.json`，`message_id` 是 `laser`，标签 `bypasses_armor` 里有 `t:laser`；穿着甲的玩家执行 `damage @s 100 t:laser`
- **THEN** 玩家死了，死亡消息的键是 `death.attack.laser`

### Requirement: 骑着的实体

`ride <目标> mount <坐骑>` 和 `ride <目标> dismount` SHALL 照 `RideCommand`。骑着的 SHALL 每刻跟着坐骑，位置照原版的乘客点；坐骑没了、骑着的被传送时下来；传送坐骑时一起走；玩家按潜行下来。一个坐骑能有好几个乘客，能一层套一层。骑着的关系 SHALL 随存档，`execute on vehicle`、`passengers` 认得它。

#### Scenario: 骑上和下来

- **WHEN** 一只鸡和一头猪，执行 `ride @e[type=chicken,limit=1] mount @e[type=pig,limit=1]`，过一刻；再执行 `ride @e[type=chicken,limit=1] dismount`
- **THEN** 鸡的脚在猪的脚上方 0.86875 格，猪走到哪跟到哪；下来以后不再跟着，站在猪右手边那一格的中间（`Animal.getDismountLocationForPassenger`），周围八格都站不下时在猪的碰撞箱顶上；两条都返回 1

#### Scenario: 展示实体

- **WHEN** 一个 `item_display` 骑着一个 `block_display`，把 `block_display` 传送到 (5, 70, 5)；再让 `item_display` 骑一个 `marker`
- **THEN** `item_display` 也到了 (5, 70, 5)；骑 `marker` 报 `commands.ride.mount.failure.generic`（原版的 `marker` 不收乘客）

#### Scenario: 骑不上

- **WHEN** 已经骑着的再骑；骑玩家；猪骑着牛、牛再骑猪；骑自己；没骑着的下来
- **THEN** 依次报 `commands.ride.already_riding`、`commands.ride.mount.failure.cant_ride_players`、`commands.ride.mount.failure.loop`、`commands.ride.mount.failure.loop`、`commands.ride.not_riding`

#### Scenario: 玩家骑着

- **WHEN** 执行 `ride @s mount @e[type=cow,limit=1]`，按移动键走几刻，再按潜行
- **THEN** 潜行之前玩家一直在牛背上，之后下来了；`execute on vehicle` 潜行之前是牛、之后没有

#### Scenario: 坐骑没了

- **WHEN** 一只鸡骑着猪，执行 `kill @e[type=pig]`，过 20 刻
- **THEN** 鸡还在，`execute as @e[type=chicken] on vehicle` 没有结果

#### Scenario: 存和读

- **WHEN** 鸡骑着猪、玩家骑着牛，存了再读
- **THEN** 两个都还骑着

### Requirement: Passengers

`summon` 的 NBT 里的 `Passengers` SHALL 照 `EntityType.loadEntityRecursive` 一起召唤出来并骑上，可以一层套一层；没有 `id` 或者 `id` 不认识的那一项跳过。实体的 NBT 里 SHALL 有 `Passengers`，每一项带 `id`，不含玩家；没有乘客时没有这个键。往 `Passengers` 里写 SHALL 没有作用。

#### Scenario: 一起召唤

- **WHEN** 执行 `summon interaction 0 70 0 {Passengers:[{id:"minecraft:item_display",Tags:["a"]},{id:"minecraft:block_display",Tags:["b"],Passengers:[{id:"minecraft:pig",Tags:["c"]}]}]}`
- **THEN** 命令返回 1；四个实体都在，`execute as @e[tag=c] on vehicle` 是 `b`，`b` 的坐骑是 `interaction`；坐骑换成 `marker` 时只召唤出 `marker`

#### Scenario: 读出来

- **WHEN** 接着执行 `data get entity @e[type=interaction,limit=1] Passengers[1].Passengers[0].id`
- **THEN** 反馈里是 `"minecraft:pig"`

#### Scenario: 不认识的一项

- **WHEN** `Passengers` 里一项的 `id` 是 `minecraft:nosuch`、一项没有 `id`、一项是 `minecraft:pig`
- **THEN** 只召唤出坐骑和猪

### Requirement: rotate 命令

`rotate <目标> <朝向>`、`rotate <目标> facing <位置>`、`rotate <目标> facing entity <实体> [eyes|feet]` SHALL 照 `RotateCommand` 只改朝向、不改位置；`~` 相对执行者的朝向，写在目标自己身上就是接着转。俯仰夹在 −90 到 90。

#### Scenario: 转到

- **WHEN** 执行 `rotate @e[type=pig,limit=1] 90 10`；再执行 `execute as @e[type=pig] at @s run rotate @s ~15 ~`
- **THEN** 猪的朝向先是 90、10，再是 105、10；位置不变；返回 1，反馈是 `commands.rotate.success`

#### Scenario: 朝着

- **WHEN** `item_display` 在 (0, 64, 0)，执行 `rotate @e[type=item_display,limit=1] facing 0 64 10`；再朝着 (10, 64, 0) 的一头猪的脚
- **THEN** 朝向先是 0，再是 −90

#### Scenario: 选了不止一个

- **WHEN** 有两头猪，执行 `rotate @e[type=pig] 0 0`
- **THEN** 解析不过，报 `argument.entity.toomany`

### Requirement: swing 命令

`swing [<目标>] [mainhand|offhand] [<动作>] [<时长>]` SHALL 照 `SwingCommand` 让目标挥手，不写目标是执行者自己，不写手是主手；动作是 `none`、`whack`、`stab`，时长至少 1 刻。返回挥了手的活物个数，一个都没有时报 `commands.swing.failed.notliving`。

#### Scenario: 玩家挥手

- **WHEN** 执行 `swing`；再执行 `swing @s offhand whack 10`
- **THEN** 主手、副手各挥一次，后一次挥 10 刻；都返回 1

#### Scenario: 不是活物

- **WHEN** 有一头猪和一个 `marker`，执行 `swing @e[type=!player]`；再执行 `swing @e[type=marker]`
- **THEN** 前一条返回 1；后一条报 `commands.swing.failed.notliving`

#### Scenario: 写错的动作

- **WHEN** 执行 `swing @s mainhand nosuch`、`swing @s mainhand whack 0`
- **THEN** 都解析不过

### Requirement: spectate 命令

`spectate [<目标>] [<玩家>]` SHALL 照 `SpectateCommand` 让旁观的玩家附在目标上：位置、朝向和看到的画面跟着目标。不写目标 SHALL 回到自己。按潜行、目标没了、不再旁观时 SHALL 也回到自己。

#### Scenario: 附上和回来

- **WHEN** 旁观的玩家执行 `spectate @e[type=pig,limit=1]`，猪走开几格；再执行 `spectate`
- **THEN** 前一条返回 1，玩家的位置和朝向一直跟着猪；后一条的反馈是 `commands.spectate.success.stopped`，之后不再跟着

#### Scenario: 附不上

- **WHEN** 生存的玩家附猪；旁观的玩家附自己；附一个 `marker`
- **THEN** 依次报 `commands.spectate.not_spectator`、`commands.spectate.self`、`commands.spectate.cannot_spectate`

#### Scenario: 按潜行

- **WHEN** 附着猪时按一下潜行
- **THEN** 回到自己，之后能自己飞

#### Scenario: 目标没了

- **WHEN** 附着猪时执行 `kill @e[type=pig]`，过 25 刻
- **THEN** 回到自己
