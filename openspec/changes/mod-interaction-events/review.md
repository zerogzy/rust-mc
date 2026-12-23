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
