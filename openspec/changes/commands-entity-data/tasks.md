## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate commands-entity-data --strict` 通过，提交。

## 2. 实体模型（sim）

- [ ] 2.1 `EntityId` 加 `Item`、`Thing`；`entities.rs`：命令实体的表、UUID 表、多出来的 NBT；`Host` 加掉落物和骑乘的方法（带默认实现），`modtest` 的宿主实现。
- [ ] 2.2 选择器、`summon`、`kill`、`tp`、`tag`、记分板的名字认新的实体和 UUID；存档格式照 design.md「Migration Plan」。
- [ ] 2.3 场景测试（子代理）：`crates/sim/tests/scenario_commands_entities.rs` 里「实体的 UUID」「掉落物和命令实体」两条需求。验证：`cargo test -p sim --test scenario_commands_entities`。

## 3. 实体和方块的 NBT（sim）

- [ ] 3.1 `entity_nbt.rs`、`item_nbt.rs`：各类实体的读写；`data … entity`、`execute if data entity`、`execute store … entity`、`nbt=`、`summon` 的 NBT。
- [ ] 3.2 `block_nbt.rs`：`data … block`、`execute if data block`、`execute store … block`、`setblock`/`fill` 的 NBT、方块条件里的 NBT。
- [ ] 3.3 场景测试（子代理）：「实体的 NBT」「方块的 NBT」。验证：同上。

## 4. `execute on` 和实体类型标签（sim）

- [ ] 4.1 `cmd/on.rs`；`tools/命令导出/entity_tags.py` 和导出的数据；`type=#minecraft:…`。
- [ ] 4.2 场景测试（子代理）：「execute on」「原版的实体类型标签」；改 `commands-core`、`commands-functions` 里跟着变的场景的测试。验证：`cargo test -p sim`。

## 5. 客户端

- [ ] 5.1 `vanilla_commands.rs` 实现新的宿主方法；存档带上新的命令数据。
- [ ] 5.2 `display_entities.rs`：画展示实体；`interaction` 的点击。测试数据包 `rmc_demo` 加一个 `block_display`、一个 `text_display`、一个掉落物的用法，视图 `commands:show` 跑一次看截图。
- [ ] 5.3 场景测试（子代理）：「展示实体的画面」里能在 client 测的部分、存档。验证：`cargo test -p client scenario_vanilla_commands`。

## 6. 收尾

- [ ] 6.1 自查一次，写 `review.md`、`debt.md`；Factory Mechanics 的缺口清单重新生成。
- [ ] 6.2 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 6.3 拿 `merge.lock`，归档，合回 main，推送，删分支；留言板和收尾说明。
