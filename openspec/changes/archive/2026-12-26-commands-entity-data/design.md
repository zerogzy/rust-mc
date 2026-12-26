## Context

`sim::commands` 现在只认玩家和生物（`EntityId::{Player, Mob}`）。掉落物在 `game::Drops`，展示实体、`marker`、`interaction` 引擎里没有。生物（`sim::mob::Mob`）没有 UUID，也没有通用的 NBT；方块实体（`sim::level::BlockEntity`）是引擎自己的结构。联机的三条线同时在改 `game`、`client`、`sim::mob`，所以这一步尽量不碰它们。

## Goals / Non-Goals

**Goals:** 数据包里对实体和方块的读写（`data`、`nbt=`、`summon` 的 NBT、`execute on`）照原版 26.3 的写法能用；展示实体看得见。

**Non-Goals:** 物品的数据组件（下一个变更）；引擎里另有一套的实体（盔甲架、物品展示框、TNT、下落的方块、投掷物）仍然选不到；乘客叠在命令实体上（`Passengers`）。

## Decisions

### D1 实体编号

`EntityId` 加 `Item(u32)`（掉落物，`ItemEntity::id`）和 `Thing(u32)`（命令实体）。命令实体由引擎自己管（`Commands::things`），不进 `sim::mob`、`game`：它们不动、不碰撞，只有数据，放在引擎里存档、选择都在一处，别的线不用跟着改。画面由客户端读 `Commands::things()`。

### D2 UUID

引擎里一张表 `EntityId → UUID`，第一次要用时才给（`Mth.createInsecureUUID`：随机的 122 位加版本 4），随命令数据存档。不往 `Mob`、`ItemEntity` 加字段。玩家的 UUID 照原版离线模式：`UUID.nameUUIDFromBytes("OfflinePlayer:" + 名字)`（MD5，版本 3）。记分板里非玩家实体的名字是 UUID 的字符串。

存档：生物、掉落物的编号读档后会变，UUID 和标签按"第几只"存（和 `vanilla-commands` D8 一样），读回来再对上新编号；分数按 UUID 字符串存，不用换名字。

### D3 实体的 NBT

每类实体一对函数：`save(实体) → Compound`、`load(Compound, 实体)`，键名照原版 `saveWithoutId` / `load`。引擎有对应字段的键读写字段：

- 都有：`Pos`、`Motion`、`Rotation`、`UUID`、`Tags`、`OnGround`、`fall_distance`、`CustomName`、`data`。
- 生物：`Health`、`HurtTime`、`DeathTime`、`Age`、`InLove`、`PersistenceRequired`、`Sitting`、`Color`、`Sheared`、`active_effects`、`Glowing`。
- 掉落物：`Item`、`Age`、`PickupDelay`、`Health`。
- 展示实体、`interaction`、`marker`：照 `Display`、`Interaction`、`Marker` 的全部键。
- 玩家（只读）：`Pos`、`Motion`、`Rotation`、`Health`、`foodLevel`、`foodSaturationLevel`、`SelectedItemSlot`、`Inventory`、`playerGameType`、`OnGround`、`UUID`、`Tags`、`active_effects`、`Dimension`。

引擎没有对应东西的键（`Silent`、`NoGravity`、`NoAI`、`Invulnerable`、`Fire`、`Air`……）放进引擎里每个实体一份的"多出来的 NBT"，读的时候并回去，随存档。这样数据包拿它们当记号用是对的；它们本来的效果没有，记 `debt.md`。类型不对的值照原版忽略。

`data merge|modify entity` 照原版：读出整份、改、整份写回（`EntityDataAccessor.setData`），UUID 不让改。玩家报 `commands.data.entity.invalid`。

`nbt=` 照 `NbtUtils.compareNbt(…, true)`：读出实体的 NBT 再比。玩家的还要带上 `SelectedItem`。

### D4 掉落物

`Host` 加几个带默认实现的方法（默认是"没有掉落物"）：列出、取一个、改一个、加一个、删一个。传的是 `ItemView`（位置、速度、物品、年龄、拾取冷却、着地），`client` 和 `modtest` 的宿主各实现一份。`game::Drops` 不改。

### D5 方块的 NBT

`block_nbt.rs`：`save(方块, 位置, &BlockEntity) → Compound`、`load`。认得的：容器的 `Items`（`Slot`、`id`、`count`、`components`）、`CustomName`、告示牌的 `front_text`、`back_text`、`is_waxed`、熔炉的 `lit_time_remaining`、`lit_total_time`、`cooking_time_spent`、`cooking_total_time`、漏斗的 `TransferCooldown`；都带 `id`、`x`、`y`、`z`。没有方块实体的方块报 `commands.data.block.invalid`。模组的方块实体只有 `Items` 和名字。

### D6 `execute on`

照 `ExecuteCommand.createRelationOperations`。引擎里的关系：`vehicle`、`passengers`、`controller`（玩家骑着生物）、`owner`（驯服的生物 → 玩家）、`leasher`（拴绳的另一头是玩家时）、`target`（生物在打谁）、`attacker`（生物记着的上一个打它的）、`origin`（引擎里的投掷物选不到，总是空）。宿主加一个方法给出玩家骑着谁。

### D7 实体类型标签

`tools/命令导出/entity_tags.py` 从官方 jar 的 `data/minecraft/tags/entity_type/` 导出成 `crates/sim/data/vanilla_entity_tags.txt`（一行一个标签：名字、成员；引用别的标签的展开）。引擎有的种类算成员，没有的略过。数据包里同名的标签照原版合并或替换。

### D8 展示实体的画面

客户端新文件 `display_entities.rs`：每帧读 `Commands::things()`，`block_display` 用方块模型、`item_display` 用物品模型、`text_display` 用文字，乘上 `transformation`（平移、左旋转、缩放、右旋转）和实体的朝向；`billboard` 照原版四种。插值（`interpolation_duration`、`teleport_duration`）、亮度、阴影、发光描边、视距先不做，记 `debt.md`。`interaction`：玩家左键、右键时看准星对着的 `interaction` 的盒子，记下 `attack`、`interaction`（玩家的 UUID 和时刻）。

## Risks / Trade-offs

- 命令实体放在引擎里，联机时要同步它们得另加包 → 留言板写"接口："，`debt.md` 记一条。
- UUID 用时才给：没被命令碰过的生物存档里没有 UUID，下次读档再碰到会是新的 → 对数据包没有影响（它没见过旧的）。
- 多出来的 NBT 键没有效果（`NoAI` 的生物照样走）→ `debt.md`，后面的变更里挑常用的补。

## Migration Plan

`world.json` 的 `commands` 一项：`tags` 的键从"第几只生物"改成带种类前缀的（`mob:3`、`item:0`、`thing:<编号>`），多 `uuids`、`extra`、`things`。旧存档里生物的标签和分数读不回来（写一条日志），别的照常；不写迁移。
