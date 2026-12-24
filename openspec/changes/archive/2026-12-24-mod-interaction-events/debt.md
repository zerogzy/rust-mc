# mod-interaction-events 欠下的事

design.md 的 Non-Goals 逐条抄过来，后面是自查留下的、性能验收、砍掉的组。每条写现在是什么样、以后要做什么。

## Non-Goals

1. **把 Carry On 的逻辑迁成模组。** 现在搬方块、搬生物还是写死的：`interact.rs` 的 `start_use` 开头走 `put`、`lift`，`haul.rs` 管拿起、放下，这次一行没动。迁的时候可以用这次加的东西：右键实体事件、攻击实体事件、挖掘速度事件、重生事件、丢出事件，读方块实体，整格拿走、摆放并装回方块实体、去掉效果、放声音、挥手、拿走生物、放回生物这几条命令，以及客户端发给服务端的消息。迁之前还缺下面这些：
   - 物品栏的几处拦截。原模组用 Mixin 锁住快捷栏，这边要拦的有：切快捷栏（`guns::select`），丢物品和换手（`main.rs` 的丢弃键、换手键），开物品栏，中键选取，捡到的物品落进当前格。对应 NeoForge 的 `PlayerSwitchHotbarSlotEvent` 和几处 Mixin。要做的是加这些事件，或者给出等价的拦截点。
   - 界面打开事件。原模组在 `ScreenEvent.Init.Post` 里把界面关掉。另外还缺 `PlayerContainerEvent`。
   - `/carryon` 命令。要先有命令接口。
   - 配置和黑名单：方块、实体的标签和配置文件。
   - 旧存档里搬着的东西（`inv.carry`，存档里的 `CarryData`）要转成模组附件。存档要升版本，并写迁移。
   - 搬着东西时变慢，现在靠 `Player.burden`、`Player.hold` 两个字段，要改成缓慢效果（`Cmd::Potion`、`Cmd::RemoveEffect`）。
   - `PlayerLoggedOutEvent`、`ServerTickEvent.Post`。
2. **受伤之前的事件**（`LivingIncomingDamageEvent`、`LivingDamageEvent.Pre`）：现在不能取消伤害，也不能改数值，只有受伤以后的 `LivingDamagePost`，靠 `Player::hurt` 记账、每刻分发，最多晚一刻。要做的话，得把事件总线和世界一路传进 `Player::hurt` 的几十个调用方，或者把伤害改成先排队、再统一结算。
3. **生物受伤的事件。** 受伤事件现在只对玩家。生物受伤在 `Mobs::hurt` 里，要做时在那里触发（经 `Mobs::fire`，上下文不带附件）。
4. **死亡事件的取消。** NeoForge 里死亡事件能取消，取消后不死。现在 `LivingDeath` 不能取消：玩家那边是事后分发的，生物那边在 `loot` 开头触发，这时死亡已经定了。
5. **右键实体事件的细节。** NeoForge 按主手、副手各触发一次，事件带 `location`（点在实体身上的位置），取消时能用 `setCancellationResult` 指定返回值。现在只触发一次，取消一律当作 PASS。
6. **`Mobs` 以外的实体。** 掉落物、船、矿车、盔甲架、别的玩家，右键或攻击它们都不触发右键实体、攻击实体事件。等有了统一的实体层再接。
7. **处理器里查"这样放会放成什么状态、能不能放"**（`getStateForPlacement`、`canSurvive`、`mayPlace`）。现在这几个是 `Edits::placement_state`、`can_replace`、`survives`，都要 `&mut Level`，处理器拿到的上下文是只读的。所以摆放命令只收确切的状态，朝向由模组自己算。
8. **效果的"无粒子、无图标"开关**（`MobEffectInstance` 的 `visible`、`showIcon`），以及给生物加、去效果。现在效果只存（效果，刻，等级）三项，`Cmd::RemoveEffect` 只对玩家。
9. **方块实体、生物快照的可序列化形式**（`saveWithId`、`Entity.save`）。快照只在内存里传（`Arc<BlockEntity>`、`MobSnap`），不能放进随存档的附件，退出世界就没了。方块实体的打包现在在 client 的 `save.rs` 里，要先挪到 sim。
10. **生物那一侧触发的事件**（生物生成、生物掉落、生物的死亡）里读方块实体和附件。这些事件经 `Mobs::fire` 触发，上下文里没有 `Sources`。
11. **放声音命令的类别和排除。** 没有类别（`SoundSource`），也不能"不放给某个玩家"（`except`）。现在声音按 client 那边的现有规则归类。
12. **捡起事件。** 事件里没有掉落物自己的数据（年龄、主人、目标）。漏斗捡东西、生物捡东西都不触发。
13. **丢出事件的覆盖面。** 只接了丢弃键、物品栏界面拖到外面、guns 界面的 `Out::Throw` 三处。别的把物品从玩家身上丢进世界的路径没有逐条对 NeoForge，这次不触发，比如死亡掉落、给物品放不下时掉在脚下。
14. **消息的其余部分。** 没有服务端到客户端的消息（`playToClient`），没有配置阶段的消息，没有消息的编解码（`StreamCodec`），也不真的走网络。现在单进程里只有一条先进先出的队列。
15. **性能验收。** 只在收尾和记录对照一次（见本目录的 `bench.md`），没有逐组跑分，也没有测波动。
16. **统一审查里没采纳的意见。** 冲刺例外：不派审查子代理，主代理只自查一次。自查结论在 `review.md`，没改的记在下面「自查」一节。

## 自查

- **挖掘速度事件把硬度 0 方块的速度改成 0。** 原版的进度是 0/0，得 NaN，挖不掉；这边硬度 0 时照旧一下就挖掉（`interact.rs` 的 `destroy_progress`）。要对齐的话，在 `ask` 分支里 `new_speed <= 0` 时返回 0。
- **SetBlockEntity 摆到状态相同、已经有方块实体的格子，旧内容直接被盖掉。** 原版也是这样，这里只作记录。迁 Carry On 时它只往空气、可替换的格子上放，碰不到这种情况。

## 砍掉的组

没有。第 1～9 组都做了。
