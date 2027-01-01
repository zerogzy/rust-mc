# 设计

## Context

经验的数（`Xp`、`give_xp`）、经验条、`/experience` 都有了，缺的是球和来源。物件的同步在 `crates/server/src/sync/object.rs`（`Thing`），客户端自己走、只在不一致时纠正的在 `flight.rs`。破坏方块、打死生物都在 sim 里算，掉落的物品由 game 收（`Event::Pop`、`Event::Throw`）。

照抄的来源（26.3）：`ExperienceOrb`、`ExperienceOrbRenderer`、`Player.aiStep`、`LivingEntity.dropExperience`、`Mob.getBaseExperienceReward` 和各子类的 `xpReward`、`Block.tryDropExperience`、`popExperience`、`BlockBehaviour.onExplosionHit`、`AbstractFurnaceBlockEntity`、`Animal.finalizeSpawnChildFromBreeding`、`EnchantmentHelper` 的 `processBlockExperience`、`processMobExperience`、`modifyDurabilityToRepairFromXp`、`getRandomItemWith`；NeoForge 26.3 的 `BlockDropsEvent`、`IBlockExtension.getExpDrop`、`LivingExperienceDropEvent`、`PlayerXpEvent`。

## Goals / Non-Goals

**Goals:** 引擎里已有的方块、生物、炉子该给的经验都给；别的线能直接用 `award`。

**Non-Goals:** 钓鱼、交易、砂轮、附魔之瓶、末影龙（各自的变更里调 `award`）；幽匿方块（引擎没有）；`/summon experience_orb` 和选择器选经验球（和药水云等物件一样还选不到，记进 `debt.md`）；兼容桥转发新事件（记进 `debt.md`）。

## Decisions

### D1 球放在 `Level.orbs`

新文件 `crates/sim/src/orb.rs`：`Orb { pos, old, delta, on_ground, value, count, age, health, tick, fire, following, key }`。给经验的地方都在 sim，放 game 就要再过一次事件；放 `Level` 和 `clouds` 一致，区块没加载时停着、存档、编号（`name_objects`）都有现成的做法。

- `Level::award(世界, pos, amount)`、`award_toward(世界, pos, 大致方向, amount)`（给附魔之瓶），`Edits` 上也有一个 `award(pos, amount)`；要看世界是因为卡在方块里的新球要挪到旁边的空处；`Level::spawn_orb(世界, pos, value)` 只给繁殖和以后的交易用，不拆，仍有初速度且会脱困。
- 编号要在并球时用到（除以 40 的余数），所以生成时当场编号，不等 `name_objects`。
- 存档照原版的键（`Pos`、`Motion`、`Health`、`Age`、`Value`、`Count`、`Fire`），short 的几个按 i32 读再截断，写坏的数不会让整个世界读不进来；`following`、`tick` 不存。
- 跟着玩家飞要看眼睛多高，`Body` 加 `eye`。
- `level-set` 按字段在几个世界之间换 `Level`，`orbs` 属于一个世界，加进它的清单；合并时谁后合谁加。

### D2 走一刻的函数两端共用

服务端是 `Edits::tick_orbs`，客户端是 `Orb::replay(方块, 边界, 玩家们)`，中间推、飞、碰方块这几步是同一份。服务端多做：合并、卡在方块里时往空处推、岩浆里的随机横向速度、受伤、消失。随机数用 `Level` 的，不用球自己的：原版每个实体一个随机源，结果本来就不能逐刻对照。

每 20 刻的合并只在 `tick % 20 == 1` 的球上做，先比编号余数和点数再比位置。2000 个球一刻大约 100 个扫一遍，20 万次整数比较。

### D3 同步：按原版的节奏，不用"不一致才发"

`Thing` 加第 9 种 `Orb { value }`。`flight.rs` 的做法是服务端替客户端再走一份影子，不一致才发；球跟着玩家飞，而服务端不知道客户端眼里玩家在哪（自己的位置领先、别人的位置落后），影子不准。改成照原版：出现时发位置、速度、点数，之后每 20 刻看一次，位置或速度变了才发。客户端用 D2 的函数自己走，跟最近的玩家，自己的玩家用本地位置。

网络连接出现时发一次速度，让客户端从下一刻起自己走。出现当刻由 `Kept.fresh` 挡住，`Orb::replay` 不重复跳过。点数用正的变长整数，后面跟目标玩家序号（变长整数，0 表示没有，玩家编号取负），出现或目标变化时随物件数据发送。晚加入者也沿用已经选定的目标，按同一公式算加速度，不用旧的玩家状态重选。编号、位置和速度沿用物件的包，个数和年龄不发。联机和单人都从零开始算颜色的年龄。同步列表跳过点数不在 1 到 32767 之间的坏球，避免把客户端不接受的数发出去。

网络连接每 20 刻检查一次，爆炸推球时用只在服务端记的计数提前检查并重新计时。位置用现有的跟踪器比较，位置变了、速度与上次通知的差的平方超过 1e-7 或速度从非零变成零时发速度。停着的不发。内存连接沿用每刻跟随位置，不额外推演。

捡走用已有的 `ClientboundTakeItemEntity`，带的数是 1；客户端认出编号是球时放捡球的声音、复制一份飞过去，球不删（个数没用完的还在），真没了由移除包说。协议小版本取合并时的下一个。

### D4 捡

`crates/game/src/drops.rs` 的旁边加 `orbs.rs`：每个玩家每刻在 `pick_part` 里挑一个。`Player` 加 `take_xp_delay`，不存档。次序照 `Player.aiStep`：先减冷却，物品先碰，再碰一个球。

碰到的记进 `Level.orb_takes`（球的 `key`、玩家编号），移除之前只给见过球的连接发 `ClientboundTakeItemEntity`。额外同步只到内存连接，各连接记下已经发到哪一条，完整同步后才清空，避免远端漏收或本地重收。

经验修补在 `Level::repair_with_xp`：遍历玩家装备着的格子（主手、副手、盔甲，看附魔的 `slots`），挑出有 `repair_with_xp`、掉了耐久的，随机一件，递归照抄。`XpChange`、`LevelChange` 在给经验的函数里触发：`Player::gain_asking` 每次给之前问一声，`game::bus::gain` 把问接到事件上，捡球、`/experience` 和进度的奖励（`commands::Host::gain`）都走它（NeoForge 的补丁就打在 `giveExperiencePoints`、`giveExperienceLevels` 里）。

### D5 方块

经验表也预留幽匿方块（1 点）、幽匿催发体、幽匿感测体、校频幽匿感测体和幽匿尖啸体（各 5 点）的名字。本变更不登记这些方块。

`BlockBehavior` 加 `exp_drop(&self, 视图, id, pos, 方块实体, 工具, 随机数) -> i32`，默认 0；原有的矿石在 sim 里按名字列一张表。`BlockDrops` 加 `xp: i32`，在触发事件前算好（先 `exp_drop`，再过 `block_experience`；刷怪笼跳过后一步，原版就是这样，NeoForge 修了 MC-273642，这里照原版）。掉东西的四处（`destroy_by`、`dig_replaced`、`dig_as`、爆炸）改成调同一个函数，免得漏一处。水冲掉、活塞推掉的也走 `destroy_by`，和原版 `dropResources` 不带工具时一样给。

爆炸只有 `getIndirectSourceEntity` 是玩家时给。为此点燃的 TNT 要记着是谁点的（`Tnt.by`，玩家用打火石点的、被人引起的爆炸连带点着的；红石、发射器、火点着的没有主人，和 `TntBlock.prime` 一样）。这样 TNT 的爆炸就有了 `by`，死亡消息会写是谁炸的，`pvp` 关着时伤不到人：原版就是这样。每个方块各自给，不合起来。

### D6 生物

`EntityTypeBuilder` 加 `experience(fn(&Mob) -> i32)`，对应 `Mob.xpReward`。没写的按类别：怪物 5，动物和水生动物 1 到 3，`Ambient`、`Misc`（蝙蝠、村民、铁傀儡）0；内置的种类都是动物。`vanilla_extra` 里和默认不一样的照原版登记：僵尸一族小的 12，史莱姆和岩浆怪按大小。装备加的 1 到 3 只对基数大于 0、写了 `experience` 的和怪物，动物的不加（子类改写了整个方法）；六格里有东西、掉落几率不超过 1 的都算，鞍不算。

玩家功劳独立于最后的攻击者 `attacker`，其他生物补刀不覆盖，每刻递减。存档用可选的玩家 UUID 和剩余刻数，离线后不把编号交给下一人。先后照 NeoForge：掉落表、装备、经验（`LivingExperienceDrop`），再是掉落事件。装备实际掉出来就清空对应格子，之后只算还穿戴着的装备。攻击者的 `mob_experience`：生物自己有装备；玩家的由 `Game::mob_tick` 每刻把有这种附魔的抄进 `Mobs::xp_gear`，原版没有这种附魔，所以一般是空的。

生物在自己的模块里算，拿不到 `&mut Level`，发 `Event::Xp { pos, amount }`，由 `Game::settle` 调 `award`。繁殖发 `Event::Orb { pos, value }`，调 `spawn_orb`，不拆。

玩家死亡在 `bus::settle_death` 里、东西掉完以后，一次死亡只走一次；它为了发事件多要一个 `w`。

### D7 熔炉

配方编号和点数：`tools/命令导出/recipes.py` 多导出一份 `crates/sim/data/vanilla_cooking.txt`（编号、炉子、原料、成品、经验），规则加载时读成"炉子 + 原料 → 编号、经验"；模组 jar 的配方在 `rules/jar.rs` 里已经解析，把 `experience`（缺了是 0）和编号留下。

方块实体加 `used: Vec<(Name, i32)>`，空的不分配，不发给客户端。NBT 照原版写成 `RecipesUsed` 复合标签；没有这个字段的旧存档读成空的。次数和原版一样不查范围，0 和负数算出来不给经验；认不出的编号留着、给经验时跳过。老模块自己的烧炼没有配方编号，不记、不给。

取成品：菜单的 `took` 在成品格调。整叠 shift 拿、数字键、丢出去都经过它。同时照 `awardRecipes` 让玩家学会用过的配方，触发 `recipe_crafted`。炉子没了的时候在中心给，不看规则 `block_drops`（原版直接调 `ExperienceOrb.award`）。

### D8 画

画在已有的广告牌通路里，半透明；光照、颜色、图标在 `client` 里算，`gfx` 不加新的着色器。地面阴影半径 0.15、强度 0.75。光影包里走实体半透明。

拾取包按编号类别区分物件和掉落物。每次收到球的拾取通知，保留一份当时的球，向拾取者脚底和眼睛的中点飞 3 刻，插值比例为已过时间占 3 刻的比例的平方。播放一次玩家类别的拾取声，音量 0.1，音高 0.9 加两个独立均匀随机数之差乘 0.35。

### D9 测试和基准

- `crates/bench_hooks` 加 `orbs`：2000 个球散在 64×64 的石头地上，一个玩家在中间，量每刻时间。挖石头、打生物用已有的。
- 测试视图加 `--ui-test orbs`：给一排各种大小的球，玩家站在 10 格外，能拉近、换夜里；再走近捡。
- 性能怎么判：和改前的 CI 产物轮流各跑五轮，比中位数，波动看 `bench-noise`。

## Risks / Trade-offs

- 客户端自己走，和别人抢同一个球时，球会先往自己飞再被纠正，原版也这样。
- 掉落多了一步算经验，挖方块是热路径：没有经验的方块只多一次默认方法调用，第 3 组提交后马上量。
- `level.rs`、`step.rs`、`tick.rs` 和多个世界同时在改：改动集中在新文件，那几个文件里只留一两行调用。
