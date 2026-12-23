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
