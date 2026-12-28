# 设计

## Context

底层的生物有两套：8 种原有的走 `brain.rs`，模组类型跑原版那样的 Goal（mod-entity-ai）。自然生成已经照原版 `NaturalSpawner`，名单从官方 jar 读，`biome_spawns::find_entity` 先按全名找模组类型，所以只要有一种类型的全名是 `minecraft:zombie`，名单、`/summon`、存档就都对得上。

## 目标和不做的

目标：四种怪物的行为和 26.3 一样，框架给后面几批用。

这一批不做，记在 `debt.md`：盔甲物品（底层没有，僵尸、骷髅的盔甲那一段照原版掷随机数、东西不穿）、附魔、僵尸骑鸡和蜘蛛骑士（要生物骑生物）、门和海龟蛋（破门、踩蛋）、冻成流浪者和淹成溺尸（两种还没有）、僵尸捡东西、玩家用弓。

## Decisions

### D1 模组名和开关

id 是 `vanilla_extra`，加进 `modlist::NO_JAR`，照现行规则放 `vanilla_extra.rmcmod` 才装。单独 dll 那个变更合回以后随它改。

### D2 往 `minecraft:` 注册

`Registrar::in_namespace("minecraft", |r| …)`：闭包里 `own_id` 用给的命名空间。照 NeoForge：`DeferredRegister.create(registry, namespace)` 不要求等于模组 id。

- 物品、方块重名：`Builder` 本来就报重复。
- 实体类型重名：和原有 8 种（`minecraft:cow`…）或已经注册的撞上时报错。
- 报错仍写模组 id。
- 不选"类型用模组 id、另登记别名"：名单、标签、存档、`/summon` 每处都要多查一次别名，漏一处就对不上。

### D3 官方 jar 的战利品表

官方 jar 的路径启动时交给 `modjar::set_official`。规则表建好时，对每个全名在 `minecraft:` 的模组类型读 `data/minecraft/loot_table/entities/<名>.json`，进同一张表。`sim::loot` 补这几张表用到的写法：`entity_properties`（`this`、`attacker`、`direct_attacker` 的种类、着火、幼体、坐骑）、`all_of`、`random_chance_with_enchanted_bonus`（没有附魔，取 `unenchanted_chance`）、`enchanted_count_increase`（等级 0，不变）、`furnace_smelt`、`tag` 项。表里写到、引擎没有的物品那一项掉空，不让整张表作废；写一条警告。没有官方 jar 时不掉东西，写一条警告。

### D4 生成规则

`SpawnCtx` 加分开的天空光、方块光、`dark`（`getSkyDarken`）、`thunder`、随机数。`Monster.isDarkEnoughToSpawn` 写成 `modapi` 里的 `check_monster_spawn_rules`：

1. 天空光 > `nextInt(32)` 不行；
2. 方块光 > 0（主世界 `monster_spawn_block_light_limit`）不行；
3. 亮度（打雷时天空按减 10 算）≤ `monster_spawn_light_level`（主世界 0 到 7 均匀）才行；
4. 难度不是和平；再过 `checkMobSpawnRules`（脚下能站，在 `position_ok` 里查过）。

没有群系的世界（超平坦、真实地球）按气候带放动物，原来没有怪物，这一批不加；`debt.md` 记下。

### D5 `finalizeSpawn`

`EntityClass::finalize_spawn(fn(&mut SpawnFinish))`，在自然生成、刷怪蛋、`/summon`（不带 nbt）放下以后调一次。`SpawnFinish` 给：这只生物、随机数、区域难度、生成原因、一群共用的数据（`SpawnGroupData`）。`Mob.finalizeSpawn` 的公共部分（跟随范围加随机数、左撇子 5%）引擎做，只对登记了这个钩子的类型做，别的模组动物不变。

区域难度照 `DifficultyInstance`。`localGameTime`（区块有人待过多久）引擎没有记，按 0 算：值偏小，盔甲和着火的概率低一点；这一条是偏差，写进 `debt.md` 并在留言板问。

### D6 消失

`Mob.checkDespawn`：只管怪物分类（`mob::monster`）——离最近的玩家超过 128 格当刻消失；`noActionTime` > 600 而且超过 32 格时每刻 1/800。原版刷怪蛋、`/summon`、被玩家打过都不调 `setPersistenceRequired`，所以怪物在这三处不标 `KEEP`（别的生物照旧标）；标了 `KEEP` 的（事件处理器要的）不消失。原来"超出半径加 40 格"的规则对别的生物不变。

`noActionTime` 照原版：怪物在亮处（亮度 > 0.5）每刻多加 2（`Monster.updateNoActionTime`）。

### D7 着火

`Mob` 加 `fire: i16`（`remainingFireTicks`），照 `Entity.baseTick`：每 20 刻受 1 点 `OnFire`，进水、淋雨灭掉；`fire_immune` 的不着。日晒照 `Mob.burnUndead`：类型标签 `burn_in_daylight`（官方标签表里有）里的，白天（`monsters_burn` 按官方 jar 的 `timeline/day.json` 的起止时刻）、亮度 > 0.5、看得见天、不在水里雨里，按 `nextFloat * 30 < (亮度 - 0.4) * 2` 点着 8 秒；头上有东西时改成磨东西。岩浆、火照旧直接伤，另外点着。画面用玩家着火同一套火焰，存档写 `Fire`。

### D8 箭和手里的东西

- `Shot` 改成带种类：蛋、土块照旧，加 `Arrow`。箭照 `AbstractArrow.tick`：空气 0.99、水里 0.6、重力 0.05，扎在方块里 1200 刻后消失，扎的方块没了就掉下来。伤害 = ⌈速度 × 基础伤害⌉，基础伤害照 `setBaseDamageFromMob`。打中玩家走 `out.hits`，原因是新的 `Cause::Arrow(种类)`。怪物射的箭玩家捡不起来（`Pickup.DISALLOWED`）。
- 箭在哪、朝哪、扎没扎住要同步：状态多一项朝向和扎住。客户端照 `ArrowRenderer` 的模型画，贴图从官方 jar 读。
- `Mob` 的手里、身上的东西放在 `Ext::gear`：6 格，存档写 `equipment`，同步给客户端。掉落照 `dropCustomDeathLoot`，概率 8.5%。
- 手里的东西照 `ItemInHandLayer` 画：渲染器给出手臂的矩阵，用掉落物那套物品网格画。

### D9 四种怪物

逐个照 26.3 的类：`Zombie`、`Skeleton`（含 `AbstractSkeleton`）、`Creeper`、`Spider`。每个一个文件，文件头写照的哪几个类、哪里没照。苦力怕爆炸走现成的 `Cmd::Explode`（`ExplosionInteraction::Mob`）。生物挨爆炸原来不看被挡住多少，改成和玩家一样照 `ServerExplosion.getSeenPercent`。

`GoalCtx` 加：`strafe`、`leap`（改速度）、`set_aggressive`、`start_using_item`/`ticks_using_item`、`can_see_sky`、`brightness`、`shoot_arrow`、`difficulty`、`ignite`。内置 Goal 加 `WaterAvoidingRandomStroll`、`RestrictSun`、`FleeSun`、`LeapAtTarget`。

### D10 后面几批

次序按"生成权重 × 群系常见程度"（量法和数字见 `order.md`）：二、其余的暗处生物；三、水里的；四、常见动物；五、少见的；六、下界的。

## Risks

- 怪物让生物数多到 70 只上下，寻路预算是所有生物共用的。量 `bench_hooks` 的自然生成一项，再量一次带怪物的 `mob_tick`，数字写进 `bench.md`。
- `Shot`、`Mob` 的字段变多，热循环布局会动。不装模组时的数字和改前比，照「sim 基准」的做法。
