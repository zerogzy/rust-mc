# commands-entities Specification

## Purpose

命令看到的实体：掉在地上的物品、展示实体和 `marker`、`interaction`，实体的 UUID，实体和方块的 NBT，`execute on`，原版自带的实体类型标签，展示实体的画面。

## Requirements

### Requirement: 实体的 UUID

每个命令看得到的实体 SHALL 有 UUID。玩家的照原版离线模式从名字算（`UUID.nameUUIDFromBytes("OfflinePlayer:" + 名字)`）；别的实体第一次用到时随机给一个版本 4 的，之后不变，随存档。实体参数和记分板的名字里写 UUID SHALL 选到这个实体；非玩家实体在记分板里的名字 SHALL 是它的 UUID（小写、带连字符）。

#### Scenario: 玩家的 UUID

- **WHEN** 名叫 `Player` 的玩家执行 `data get entity @s UUID`
- **THEN** 反馈里是 `[I; -1608632253, -450807400, -1786055591, -2146546415]`

#### Scenario: 用 UUID 选实体

- **WHEN** 召唤一头猪，取它的 UUID 写成字符串 `u`，执行 `tag u add x`
- **THEN** 返回 1，`@e[tag=x]` 选到这头猪；UUID 的版本位是 4；写一个没有实体用的 UUID 报 `argument.entity.notfound.entity`

#### Scenario: 分数记在 UUID 上

- **WHEN** 对一头猪执行 `scoreboard players set @e[type=pig,limit=1] obj 7`，把命令数据和生物存了再读
- **THEN** `scoreboard players list` 列出的名字是这头猪的 UUID；读回来以后这头猪的 UUID 和分数都没变

### Requirement: 掉落物和命令实体

掉在地上的物品（`minecraft:item`）和命令实体（`minecraft:marker`、`item_display`、`block_display`、`text_display`、`interaction`）SHALL 能用 `summon` 召唤，能被选择器选中（`type=`、`tag=`、`distance=` 等条件照常），能 `tp`、`kill`、`tag`、记分。命令实体不动、不受重力、不和别的东西碰撞，随命令数据存档。`kill` 掉落物和命令实体 SHALL 当场去掉。`summon item` 没给 `Item` 时照原版：命令成功，实体随即消失。

#### Scenario: 召唤和选中掉落物

- **WHEN** 执行 `summon item ~ ~1 ~ {Item:{id:"minecraft:stone",count:3},Tags:["d"]}`
- **THEN** 世界里多一个 3 个石头的掉落物；`execute if entity @e[type=item,tag=d]` 返回 1；`kill @e[type=item]` 返回 1，掉落物没了

#### Scenario: 标记实体

- **WHEN** 执行 `summon marker 3 70 3 {Tags:["m"]}`、`tp @e[type=marker] 5 71 5`、`execute at @e[tag=m] run setblock ~ ~ ~ stone`
- **THEN** (5, 71, 5) 是石头；`@e[type=!marker]` 选不到它；`kill @e[tag=m]` 以后选不到

#### Scenario: 命令实体随存档

- **WHEN** 召唤一个带标签的 `marker` 和一个 `block_display`，存了再读
- **THEN** 两个都在，位置、标签、UUID 和 NBT 不变

#### Scenario: 没给物品的掉落物

- **WHEN** 执行 `summon item ~ ~ ~`
- **THEN** 命令返回 1，`@e[type=item]` 选不到东西

### Requirement: 实体的 NBT

`data get|merge|modify|remove entity`、`execute if|unless data entity`、`execute store … entity` SHALL 照 `EntityDataAccessor` 读写实体的 NBT，键名和类型照原版 26.3 的 `saveWithoutId`（见 `commands-entity-data` 的 design.md D3）；方块状态照 `BlockState.CODEC` 写成名字，或者 `{id, properties}`。引擎没有对应东西的键 SHALL 原样记住、读得回来。写的时候类型不对的值照原版忽略；UUID 改不了。对玩家写 SHALL 报 `commands.data.entity.invalid`。`summon` 带的 NBT SHALL 照同样的规则载入。选择器的 `nbt=` SHALL 照 `NbtUtils.compareNbt` 和实体的 NBT 比，可以取反。

#### Scenario: 读

- **WHEN** 玩家站在 (0.5, 64, 0.5)，执行 `data get entity @s Pos`、`data get entity @s Pos[1]`
- **THEN** 前一条的反馈里是 `[0.5d, 64.0d, 0.5d]`；后一条返回 64

#### Scenario: 写生物

- **WHEN** 召唤一头猪，执行 `data merge entity @e[type=pig,limit=1] {Health:3f}`、`data modify entity @e[type=pig,limit=1] Pos[1] set value 80d`
- **THEN** 猪的血是 3，高度是 80；再执行一次同样的 `merge` 报 `commands.data.merge.failed`

#### Scenario: 玩家改不了

- **WHEN** 执行 `data merge entity @s {Health:1f}`
- **THEN** 报 `commands.data.entity.invalid`，玩家的血不变

#### Scenario: 召唤时带 NBT

- **WHEN** 执行 `summon pig ~ ~ ~ {Health:2f,Rotation:[90f,10f],NoAI:1b,CustomName:"Bob"}`
- **THEN** 猪的血是 2、朝向 90、俯仰 10；`data get entity` 读得到 `NoAI` 是 `1b`；反馈里的名字是 `Bob`，`@e[name=Bob]` 选到它

#### Scenario: 多出来的键

- **WHEN** 对一个 `marker` 执行 `data merge entity @e[type=marker,limit=1] {data:{a:{b:5}}}`，再执行 `data get entity @e[type=marker,limit=1] data.a.b`
- **THEN** 返回 5

#### Scenario: nbt 条件

- **WHEN** 有两头猪，一头 `Health` 是 2，执行 `kill @e[type=pig,nbt={Health:2f}]`、再执行 `execute if entity @e[type=pig,nbt=!{Health:2f}]`
- **THEN** 前一条返回 1，后一条返回 1

#### Scenario: 存进实体

- **WHEN** 假人 `#n` 在 `obj` 上是 6，执行 `execute store result entity @e[type=pig,limit=1] Health float 0.5 run scoreboard players get #n obj`
- **THEN** 猪的血是 3

#### Scenario: 展示实体的键

- **WHEN** 执行 `summon block_display ~ ~ ~ {block_state:"stone",transformation:{translation:[0f,1f,0f],left_rotation:[0f,0f,0f,1f],scale:[2f,2f,2f],right_rotation:[0f,0f,0f,1f]}}`，再读 `transformation.scale[0]`、`block_state`、`billboard`
- **THEN** 依次是 2、`"minecraft:stone"`、`"fixed"`

#### Scenario: 方块状态的写法

- **WHEN** 召唤 `block_display`，`block_state` 分别写 `{id:"oak_log",properties:{axis:"x"}}`、旧版本的 `{Name:"minecraft:stone"}`，再读 `block_state`
- **THEN** 第一个是横着的橡木原木，读出来带 `id` 和 `properties.axis` 是 `"x"`；第二个照 26.3 不认，读出来是 `"minecraft:air"`

### Requirement: 没有 AI 的生物

NBT 的 `NoAI` 是真的生物 SHALL 照 `Mob.isEffectiveAi`：不想事、不走、不落、推不动、不打人，照样受伤、叫、长大；是假时 SHALL NOT 写这个键。

#### Scenario: NoAI 的生物不动

- **WHEN** 执行 `summon pig 3 70 0 {NoAI:1b}`，给它一个目的地和一个速度，过 60 刻；再对它执行 `data merge entity … {NoAI:0b}`，过 60 刻
- **THEN** 前 60 刻停在 (3.5, 70, 0.5)，`damage` 照样扣它的血；之后落到地上，`NoAI` 读不到了。有 `NoAI` 的僵尸在玩家旁边 200 刻不打人，去掉以后打

### Requirement: 方块的 NBT

`data get|merge|modify|remove block`、`execute if|unless data block`、`execute store … block` SHALL 照 `BlockDataAccessor` 读写方块实体的 NBT（认得的键见 `commands-entity-data` 的 design.md D5），读出来带 `id`、`x`、`y`、`z`。那一格没有方块实体 SHALL 报 `commands.data.block.invalid`。`setblock`、`fill` 带的 NBT SHALL 载入放下的方块，换掉的方块不带 `destroy` 不掉里面的东西；`execute if block`、`fill … replace` 的方块条件里写的 NBT SHALL 照 `NbtUtils.compareNbt` 比。原版能带战利品表的容器 SHALL 认 `LootTable`、`LootTableSeed`：玩家打开、漏斗吸、被破坏、`item` 和 `loot` 碰到时照表装好，键去掉；`data get` 不装。

#### Scenario: 放下带东西的箱子

- **WHEN** 执行 `setblock 2 70 2 chest{Items:[{Slot:3b,id:"minecraft:stone",count:2}]}`，再执行 `data get block 2 70 2 Items[0].count`、`data get block 2 70 2 x`
- **THEN** 箱子第 3 格是 2 个石头；两条分别返回 2、2

#### Scenario: 改方块

- **WHEN** 对上面的箱子执行 `data modify block 2 70 2 Items[0].count set value 5`、`data remove block 2 70 2 Items[0]`
- **THEN** 第一条以后第 3 格是 5 个石头；第二条以后箱子是空的

#### Scenario: 不是方块实体

- **WHEN** 对一格石头执行 `data get block …`
- **THEN** 报 `commands.data.block.invalid`

#### Scenario: 方块条件里的 NBT

- **WHEN** 箱子里有石头，执行 `execute if block 2 70 2 chest{Items:[{id:"minecraft:stone"}]}`、`execute if block 2 70 2 chest{Items:[{id:"minecraft:dirt"}]}`
- **THEN** 前一条返回 1，后一条失败

#### Scenario: 告示牌

- **WHEN** 执行 `setblock 2 70 2 oak_sign{front_text:{messages:["a","b","",""]}}`，再读 `front_text.messages[1]`
- **THEN** 告示牌正面第二行是 `b`；读出来是 `"b"`

#### Scenario: 箱子的战利品表

- **WHEN** 执行 `setblock 2 70 2 chest{LootTable:"t:a",LootTableSeed:5L}`（`t:a` 掉 3 个石头），先 `data get block 2 70 2 LootTable`，再由玩家打开
- **THEN** 先读到 `"t:a"`，箱子还是空的；打开后里面一共有 3 个石头，`LootTable` 没有了

#### Scenario: 换掉带东西的方块

- **WHEN** 箱子里有 3 个石头，执行 `setblock 2 70 2 dirt`；另一次执行 `setblock 2 70 2 dirt destroy`
- **THEN** 第一次什么都不掉；第二次掉出 3 个石头

### Requirement: execute on

`execute on <关系>` SHALL 照 `ExecuteCommand.createRelationOperations` 把执行者换成有这个关系的实体：`vehicle`、`passengers`、`controller`、`owner`、`leasher`、`target`、`attacker`、`origin`；位置、朝向不变。没有这个关系的实体 SHALL 让这一支不执行。

#### Scenario: 主人

- **WHEN** 有一只驯服了的狼，执行 `execute as @e[type=wolf] on owner run tag @s add o`
- **THEN** 玩家有标签 `o`

#### Scenario: 骑着

- **WHEN** 玩家骑着一头猪，执行 `execute on vehicle run tag @s add v`、`execute as @e[type=pig] on passengers run tag @s add p`、`execute as @e[type=pig] on controller run tag @s add c`
- **THEN** 猪有标签 `v`，玩家有标签 `p` 和 `c`

#### Scenario: 没有这个关系

- **WHEN** 玩家没骑东西，执行 `execute on vehicle run say x`；对一头猪执行 `execute as @e[type=pig] on origin run say x`
- **THEN** 都不执行，聊天栏没有多出话

### Requirement: 原版的实体类型标签

原版 26.3 自带的实体类型标签 SHALL 能在 `type=#minecraft:…` 里用，成员是其中引擎有的种类；一个成员都没有的标签选不到东西，不报错。数据包里同名的标签照原版和它合并，`replace` 为真时替换。

#### Scenario: 用原版的标签

- **WHEN** 有一头猪和一只羊，原版的 `#minecraft:followable_friendly_mobs` 里有猪和羊，执行 `execute if entity @e[type=#minecraft:followable_friendly_mobs]`
- **THEN** 返回 2

#### Scenario: 没有成员的标签

- **WHEN** 执行 `execute if entity @e[type=#minecraft:skeletons]`
- **THEN** 解析得过，执行失败（一个都没选到），不列为缺

### Requirement: 展示实体的画面

客户端 SHALL 把 `block_display`、`item_display`、`text_display` 画在它们的位置上，乘上 `transformation` 和实体的朝向；`billboard` 是 `center` 时朝着镜头。`interaction` 不画；玩家的准星对着它的盒子（`width`、`height`）按右键、左键时 SHALL 分别记进它的 `interaction`、`attack`（玩家的 UUID 和世界时间）。命令实体随世界存档。

#### Scenario: 要画的东西

- **WHEN** 世界里有一个 `block_display`（石头，放大 2 倍）和一个 `text_display`（文字 `hi`）
- **THEN** 这一帧要画的展示实体有两个：一个是石头的模型、矩阵带着 2 倍缩放和实体的位置，一个是文字 `hi`

#### Scenario: 点 interaction

- **WHEN** 玩家面前 2 格有一个 `interaction`（宽 1、高 1），对着它按右键
- **THEN** `data get entity @e[type=interaction,limit=1] interaction.player` 是玩家的 UUID；没对着它时按右键不记

#### Scenario: 存档

- **WHEN** 在游戏里召唤一个 `marker`，存档再打开
- **THEN** `@e[type=marker]` 还选得到它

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

#### Scenario: 重读数据包

- **WHEN** 开着世界时改了一个伤害种类、删掉一个、加了一个，又把第一个放进 `bypasses_armor` 标签，执行 `/reload`
- **THEN** 伤害种类还是打开世界时的那些，内容不变，但第一个不再减护甲；重开世界以后种类才换（`RegistryDataLoader.WORLD_REGISTRIES`）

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
