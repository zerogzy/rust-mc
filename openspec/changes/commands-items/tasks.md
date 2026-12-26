## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate commands-items --strict` 通过，提交。

## 2. 物品组件（sim、client）

- [ ] 2.1 `tools/命令导出/`：导出默认组件、组件名、附魔名，生成 `vanilla_components.txt`。
- [ ] 2.2 `Stack::comps` 和内部化表；`max`、`durability`、`same`、不可破坏、物品名看组件；`item_nbt.rs` 读写全部组件；`jvmbridge` 过桥。
- [ ] 2.3 `args.rs` 的物品参数、物品条件（`components.rs`、`item_test.rs`）；`give`、`clear` 用上。
- [ ] 2.4 客户端：存档多 `components`；物品提示显示 `lore`、`item_name`。
- [ ] 2.5 场景测试（子代理）：「物品组件」「物品条件」。验证：`cargo test -p sim --test scenario_commands_items`。

## 3. 战利品引擎（sim）

- [ ] 3.1 `commands/loot/`：数、条件、函数、条目、表；从官方 jar、模组 jar、数据包读；随机序列。
- [ ] 3.2 从原版导出固定种子的掷法作对照；`jar_` 测试：官方 jar 的表和谓词全部解析、各掷几次，和对照一样。加进 `tools/ci/test.ps1` 本机清单。
- [ ] 3.3 场景测试（子代理）：「战利品表、谓词、修饰器从哪里读」「战利品表怎么掷」。

## 4. 命令（sim）

- [ ] 4.1 `slots.rs`；`cmd/item.rs`；`execute if items`、`if slots`、`if predicate`。
- [ ] 4.2 `cmd/loot.rs`；方块的 `LootTable`，打开容器时装东西。
- [ ] 4.3 `cmd/enchant.rs`、`cmd/recipe.rs`；导出 `vanilla_recipes.txt`；已学会的配方存档；`limited_crafting`。
- [ ] 4.4 `particle` 的参数。
- [ ] 4.5 场景测试（子代理）：其余需求；改断言了旧行为的测试（`commands-core`「引擎没有的内容」、`UNDONE` 的清单、Factory Mechanics 的缺口数）。验证：`cargo test -p sim -p game -p modtest`。

## 5. 客户端和视图

- [ ] 5.1 打开世界时把官方 jar 交给命令引擎；测试数据包 `rmc_demo` 加 `item`、`loot` 的用法，`commands:show` 跑一次看截图。
- [ ] 5.2 场景测试（子代理）：组件随存档、打开箱子装东西。验证：`cargo test -p client scenario_vanilla_commands`。

## 6. 收尾

- [ ] 6.1 自查一次，写 `review.md`、`debt.md`；Factory Mechanics 的缺口清单重新生成。
- [ ] 6.2 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 6.3 拿 `merge.lock`，归档，合回 main，推送，删分支；留言板和收尾说明。
