# Review

## 1.6 现状对照（合进 origin/main `895ba02` 以后）

- `Ctx`（`crates/sim/src/hooks/mod.rs`）：只读视图、时间天气、生物数量、随机数、命令表、`Sources`（世界、玩家、方块实体表）。和 design.md 一致；D8 的 `block_entity` 读 `data.entities` 就行。
- `Cmd`：除了 design.md Context 列的几种，vanilla-parity 又加了 `InventoryAdd`、`SpawnAtPlayer`（都是玩家命令）。新变体照 D15 加在它们后面，`for_player` 的分类照样按变体列。不改要求。
- `Hooks`：13 张处理器表，后面是 `attachments`、`jar_resources`、`mods`；`freeze` 逐个 `sort::<E>`，`has` 是通用的 `!E::list(self).is_empty()`。新表加在 `level_unload` 后面（处理器表放一起）、`freeze` 末尾加排序，`has` 不用改。
- `interact.rs` 的 `start_use`：搬着东西走 `put` 返回、潜行空手 `lift` 成功返回，然后右键方块事件，再是扳手拉线，再是 `tick_mob` 的 `touch`。和 D2、D13 一致。
- `interact.rs` 的 `start_attack`：`tick_mob` 时 `swap_for_mob`、`strike`，然后 `ResetSwap`、`Swing`。`strike` 里先 `self.strength = 0` 再结算（创造模式打稻草人那条在清冷却之前就返回）。D4 的"取消也清冷却、挥手照常"做法：取消时在 `strike` 外面清 `strength`，挥手本来就在外面。
- `interact.rs` 的 `destroy_progress(p, inv, id)`：硬度小于 0 返回 0，等于 0 返回 1，然后算速度。调用方有 `start_destroy`、`continue_destroy` 两处，都有 `lv`、`w`。D5 照写。
- `hooks.rs` 的 `apply`：`for_player` 分两类，方块命令攒着交 `Edits::run`。和 Context 一致。
- `camera.rs` 的 `respawn`：先 `take` 附件再 `on_death` 筛，然后建新玩家。D6 在 `take` 之后、`on_death` 之前留一份旧附件和旧位置就行。玩家每刻事件在 `camera.rs` 的 `crate::hooks::player_tick` 那一行（交互之后），D6 的分发函数放它前面。
- `entities.rs` 的捡起循环（`ItemEntities::tick` 里）：条件是 `picked`、数量、`pickup_delay > 0`、碰撞箱相交，然后 `backpack::work::pickup` 和 `inv.add`。D7 照写。
- `main.rs` 的三处 `fx.world.throw`（丢弃键、`Out::Throw`、界面的 `Action::Throw`）都在。

## 场景对照表（10.1）

测试名前缀：`c:` 是 client 的 `#[cfg(test)]` 模块（`cargo test -p client --bins <模块>`），`s:` 是 sim 的集成测试（`cargo test -p sim --test <文件>`）。

### interaction-events（31 个）

| 需求 | 场景 | 测试 |
|---|---|---|
| 没有处理器时行为不变 | 不订阅时打生物照常 | c:scenario_interaction_events::不订阅时打生物照常 |
| 没有处理器时行为不变 | 不订阅时喂食照常 | c:scenario_interaction_events::不订阅时喂食照常 |
| 没有处理器时行为不变 | 搬起生物的那一下不触发 | c:scenario_interaction_events::搬起生物的那一下不触发 |
| 没有处理器时行为不变 | 搬着东西时右键不触发 | c:scenario_interaction_events::搬着东西时右键不触发 |
| 右键实体事件 | 触发一次并带着生物 | c:scenario_interaction_events::右键实体_触发一次并带着生物 |
| 右键实体事件 | 取消后生物不反应 | c:scenario_interaction_events::右键实体_取消后生物不反应 |
| 右键实体事件 | 取消后物品还能对空用 | c:scenario_interaction_events::右键实体_取消后物品还能对空用 |
| 右键实体事件 | 空手也触发 | c:scenario_interaction_events::右键实体_空手也触发 |
| 攻击实体事件 | 触发一次并带着生物 | c:scenario_interaction_events::攻击实体_触发一次并带着生物 |
| 攻击实体事件 | 取消后不掉血 | c:scenario_interaction_events::攻击实体_取消后不掉血 |
| 攻击实体事件 | 取消后冷却照样重置 | c:scenario_interaction_events::攻击实体_取消后冷却照样重置 |
| 挖掘速度事件 | 带着原来的速度 | c:scenario_interaction_events_speed::break_speed_carries_original_speed |
| 挖掘速度事件 | 速度翻倍 | c:scenario_interaction_events_speed::break_speed_doubled_halves_ticks |
| 挖掘速度事件 | 取消后挖不动 | c:scenario_interaction_events_speed::break_speed_cancel_cannot_dig |
| 挖掘速度事件 | 创造模式不触发 | c:scenario_interaction_events_speed::break_speed_not_fired_in_creative |
| 玩家受伤事件 | 摔伤 | s:scenario_interaction_events::fall_damage_fires_once |
| 玩家受伤事件 | 命令扣的血也触发 | c:scenario_interaction_events_life::命令扣的血也触发 |
| 玩家受伤事件 | 没受伤不触发 | s:scenario_interaction_events::creative_fall_fires_nothing |
| 死亡事件 | 生物死亡在掉落之前 | s:scenario_interaction_events::mob_death_before_drops |
| 死亡事件 | 玩家死亡 | s:scenario_interaction_events::player_death_after_hurt |
| 死亡事件 | 一次死亡只触发一次 | s:scenario_interaction_events::player_death_fires_once |
| 玩家重生事件 | 带着旧位置 | c:scenario_interaction_events_life::带着旧位置 |
| 玩家重生事件 | 读得到没保留的旧附件 | c:scenario_interaction_events_life::读得到没保留的旧附件 |
| 玩家重生事件 | 用命令把数据带到新玩家身上 | c:scenario_interaction_events_life::用命令把数据带到新玩家身上 |
| 捡起物品事件 | 默认时照常捡 | c:scenario_interaction_events_items::pickup_default_picks_up |
| 捡起物品事件 | 不允许时不捡 | c:scenario_interaction_events_items::pickup_denied_stays_on_ground |
| 捡起物品事件 | 允许时不等延迟 | c:scenario_interaction_events_items::pickup_allowed_ignores_delay |
| 捡起物品事件 | 物品栏放不下时只捡一部分 | c:scenario_interaction_events_items::pickup_partial_when_full |
| 丢出物品事件 | 按丢弃键触发 | c:scenario_interaction_events_items::toss_by_drop_key |
| 丢出物品事件 | 取消后物品没了 | c:scenario_interaction_events_items::toss_cancelled_item_gone |
| 丢出物品事件 | 在界面里拖到外面也触发 | c:scenario_interaction_events_items::toss_from_screen_outside |

### mod-payloads（6 个）

| 需求 | 场景 | 测试 |
|---|---|---|
| 注册客户端到服务端的消息 | 注册后拿到句柄 | s:scenario_mod_payloads::register_returns_handle_with_name |
| 注册客户端到服务端的消息 | 重名 | s:scenario_mod_payloads::duplicate_name_fails_startup |
| 发送和送达 | 下一刻送达，在玩家每刻事件之前 | s:scenario_mod_payloads::delivered_next_tick_before_player_tick |
| 发送和送达 | 按发出的先后 | s:scenario_mod_payloads::delivered_in_send_order |
| 发送和送达 | 处理器读得到玩家并能交命令 | s:scenario_mod_payloads::handler_sees_player_and_issues_cmd |
| 发送和送达 | 不带进下一个世界 | c:scenario_mod_payloads::不带进下一个世界（另有对照 c:scenario_mod_payloads::不退出世界照常送达） |

### world-access（21 个）

| 需求 | 场景 | 测试 |
|---|---|---|
| 处理器读方块实体 | 箱子里的物品 | s:scenario_world_access::read_be_chest_items |
| 处理器读方块实体 | 没有方块实体的格子 | s:scenario_world_access::read_be_none_on_stone |
| 处理器读方块实体 | 读到的是命令执行之前的样子 | s:scenario_world_access::read_be_before_cmds_run |
| 整格拿走 | 箱子拿走不掉东西 | s:scenario_world_access::remove_block_chest_no_drops |
| 整格拿走 | 含水的方块留下水 | s:scenario_world_access::remove_block_waterlogged_leaves_water |
| 整格拿走 | 邻居照常更新 | s:scenario_world_access::remove_block_updates_neighbors |
| 整格拿走 | 没有方块实体的方块也能拿走 | s:scenario_world_access::remove_block_plain_stone |
| 摆放并装回方块实体 | 换个地方放回 | s:scenario_world_access::set_be_move_elsewhere |
| 摆放并装回方块实体 | 熔炉的进度保留 | s:scenario_world_access::set_be_furnace_progress_kept |
| 摆放并装回方块实体 | 模组附件一起带走 | s:scenario_world_access::set_be_attachments_carried |
| 摆放并装回方块实体 | 没给内容 | s:scenario_world_access::set_be_without_content |
| 摆放并装回方块实体 | 状态不带方块实体 | s:scenario_world_access::set_be_state_without_entity |
| 去掉效果 | 有就去掉 | s:scenario_world_access::remove_effect_present |
| 去掉效果 | 只去掉这一种 | s:scenario_world_access::remove_effect_only_that_one |
| 去掉效果 | 没有时什么都不发生 | s:scenario_world_access::remove_effect_absent |
| 放声音 | 放一次 | s:scenario_world_access::play_sound_once |
| 放声音 | 交两条放两次 | s:scenario_world_access::play_sound_twice |
| 挥手 | 原本不挥手的操作 | c:scenario_world_access::原本不挥手的操作 |
| 生物的拿走和放回 | 拿走不算死 | s:scenario_world_access::remove_mob_not_death |
| 生物的拿走和放回 | 放回带着原来的数据 | s:scenario_world_access::add_mob_keeps_data |
| 生物的拿走和放回 | 生物已经不在 | s:scenario_world_access::remove_missing_mob_noop |

合计 31 + 21 + 6 = 58 个场景，每个都有测试；没有砍组。

## 自查（10.2）

只做一次，不派审查子代理（docs/冲刺.md 例外 2）。逐行读了 `git diff change/mod-item-blockentity-be HEAD -- crates mods`，只看本变更自己的改动，合进来的 mod-item-blockentity 不在里面。对照上面的场景对照表，58 个场景每个都有测试。测试没有被削弱：两条喂食场景改的是规格里的 WHEN（56e35ed，写的是养熟了的成年羊），断言没动；三处 `Game` 字面量加 `life` 字段（e9229be），只是为了能编译。

| 查了什么 | 结论 |
|---|---|
| 没有模组订阅时，每条路径和原来是否逐行一样 | 一样。右键、攻击、捡起、丢出、挖掘速度都先判 `has`，没人订阅时直接走原来的分支。`destroy_progress` 在没人订阅时硬度 0 照旧返回 1。捡起延迟只在有人订阅 Pre 时跳过。丢弃键改走 `drop_held`，`take` 失败不挥手，和原来一样。`life_tick` 和 `payload_tick` 没有命令时不调 `apply`。`run_level_cmds` 在命令表空时直接返回。`lift` 只是抽出了 `take_out` 和 `take_block`，顺序和掉绳子的行为没变（`carry:*` 端到端会再看一遍）。 |
| 处理器里拿锁以后会不会再进同一把锁 | 不会。只有消息队列一把锁，`deliver_payloads` 先把队列 `drain` 出来、放掉锁，再调处理器。处理器里再 `send_to_server`，消息排到下一刻送达，不会卡死。锁中毒时 `into_inner` 照样能用。 |
| 取消以后有没有东西丢了或多了 | 取消右键实体：生物不反应，物品照常对空用，不丢东西。取消攻击：不结算伤害，冷却清零，挥手照常。取消丢出：物品没了，这是 NeoForge 的语义，规格里写明了。RemoveMob 掉它自己的绳子，以及拴在它身上的绳子，不会多掉也不会少掉（697c5b8）。RemoveBlock 走和 lift 一样的 `take_block`，什么都不掉。 |
| `Player` 的新字段进没进存档 | 没进。`hurts` 在 `Player` 上，存档在 save.rs 里逐字段写，这次没碰 save.rs。`Life` 和 `mob_cmds` 只在内存里。 |
| 退出世界时消息队列清没清 | 清了。`session::close` 的最后调 `clear_payloads`。变异检查：去掉这一行，「不带进下一个世界」就失败。 |
| 处理器拆掉了玩家正骑着的生物 | 不会崩。camera 的 `self.ride.and_then(get)` 找不到这只生物就把 `ride` 清掉。摞在它身上的生物由 `take_out` 把 `on` 清零。 |
| SetBlockEntity 摆到已经有方块实体的格子 | 状态一样时，新内容直接盖掉旧内容，旧箱子里的东西就没了。原版 `setBlock` 遇到同一个状态什么也不做，`loadStatic` 加 `setBlockEntity` 也是直接替换，两边一样。状态不同时走 `Edits::set`，照原来换方块的规则处理。不改。 |
| 挖掘速度事件把硬度 0 方块的速度改成 0 | 原版是 0/0 得 NaN，进度不涨，挖不掉；这边改成 0 以后照旧一下就挖掉。只在模组把速度改成恰好 0 时才不同，不会崩，也不会丢数据。记 debt。 |

改了的：没有新的。自查之前已经单独修过两处：697c5b8（RemoveMob 掉绳子的做法，引入 2d648dc）和 e9229be（mods 测试的 `Game` 字面量，引入 3012bb8）。记 debt 的：上表最后一行。

## 全量测试（10.5）

- CI 那一半：`9cc7fda`（合完 mod-client-ui、mod-entities 之后）运行 51474956607，success。合之前的 `e0a0cfe` 跑的 51468993079 也是 success。
- 本机那一半：`pwsh tools/ci/test.ps1 -Local`，全部通过。跑之前从 `rust-mc-wt\jars` 把合进来的模组要读的 jar 复制进本 worktree 的 `run\mods`，carryon 的 jar 没复制。

## 端到端（10.6，release，`--offscreen --preset 上次`，2026-12-24）

| 跑的 | 结果 |
|---|---|
| `--ui-test interaction-play:carry` | 退出码 0。潜行空手右键，把 (0,64,2) 的箱子搬起来，原地变成空气；转身右键，放在 (0,64,-2)，朝南。放下后箱子里第 0 格是圆石 ×3，第 5 格是铁剑 ×1，和搬起来之前一样。截图里箱子在面前。 |
| `--ui-test interaction-play:hit` | 退出码 0。生存模式空手打羊一下，血从 8 降到 7，羊被击退约 3.8 格。截图里羊在远处。 |
| `--ui-test interaction-play:toss` | 退出码 0。按一次丢弃键，主手剩 4 个，地上多 1 个掉落物；走过去捡回来，物品栏里 5 个圆石，地上没有掉落物。截图快捷栏第一格是圆石 ×5。 |
| `--ui-test carry:block` | 退出码 0，截图里抱着的箱子在镜头前。第一次跑时视距加载用了 5.9 秒，错过了第 60 刻的截图，超时后按 PID 结束（见 docs/lessons.md「截图自测超时」）；重跑一次加载 0.7 秒，通过。 |
| `--ui-test carry:beast` | 退出码 0，截图里抱着的羊在镜头前。 |
| `--ui-test shot` | 退出码 0，画面正常。 |

所有截图里都没有缺贴图，也没有个人信息。interaction-play 第一次跑时 carry 和 hit 报错，原因在试玩视图自己：箱子摆得比搬运能够着的距离远，打羊前羊已经走出了攻击距离。b42e1eb 改了这两处摆法，步骤和判断条件都没动；改完以后三个试玩视图和两个搬运视图都用 b42e1eb 编出来的 exe 重跑过。
