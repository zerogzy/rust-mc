# Proposal

## Why

模组物品现在只有一种行为：吃完以后调一次 `finish_using_item`。右键方块、右键生物、对空使用、掉耐久、当燃料、提示文字都定义不了；模组方块也不能说自己转过来、翻过来是什么样，事件处理器里查不到"这样放会放成什么"。移植任何带工具的模组、以及兼容桥把 jar 里的 `Item` 子类接进来，都要这些。这是三天冲刺第二波的一块，范围照 `docs/冲刺.md`「第二波」的 `mod-item-actions` 小节。

## What Changes

- 物品行为（`ItemBehaviour`）补上，名字和语义照 26.3 `Item`：
  - `use_on`（`Item.useOn`）、`use_item`（`Item.use`，`use` 是 Rust 关键字）、`interact_living_entity`（`Item.interactLivingEntity`），返回值照 `InteractionResult`，能换掉手上的物品（`heldItemTransformedTo`）。
  - 耐久：行为里能调 `hurt_and_break`、`hurt_without_breaking`（`ItemStack` 的同名方法）。
  - `finish_using`：完整的 `Item.finishUsingItem`，由行为决定做不做默认结算、返回什么物品。原来的 `finish_using_item` 照旧，不改它的规格。
  - `append_hover_text`（`Item.appendHoverText`）：提示框里物品名字下面的几行。
- 方块物品也能带行为（`Registrar::block_item_with`）。
- 燃料：`ItemProps::cooking_fuel(刻数)`。原版和 NeoForge 26.3 都没有 `getBurnTime` 了，当不当燃料看数据组件 `COOKING_FUEL`（`Item.Properties.cookingFuel`），所以照它做。
- 方块行为补上 `rotate`、`mirror`（`BlockBehaviour` 的同名方法，默认返回原状态）。轻松建造和多方块里转方块的地方，对模组方块改成问它的行为。
- 事件处理器的上下文能查放置状态：`Ctx::placement`、`Ctx::survives`；右键方块事件带上点到的点。
- 试点：
  - 窗户 jar 的 `Hammer`、`Key`、`ToolTip` 三个物品类照 jar 给提示文字。
  - 窗户、柜台的 `rotate`、`mirror` 照 jar。
  - 窗户的 `FuelItemBlock`、家具的 `ItemBlock` 照 jar 在 26.3 的实际行为：它们的 `getBurnTime` 没有东西调，所以**不当燃料**。`docs/冲刺.md` 写的"家具物品的燃烧时间"按这个结论落实，收尾说明里报告。
- 没做的逐条写进 `debt.md`（底稿在 design.md 的 Non-Goals）。

## Capabilities

### New Capabilities

- `mod-item-actions`：模组物品的右键方块、对空使用、右键生物、耐久、吃完的完整语义、燃料、提示文字；模组方块的旋转和镜像；处理器里查放置状态；窗户和家具试点。

### Modified Capabilities

（没有。照 `docs/冲刺.md` 的例外 6，不改已有能力的规格。）

## Impact

- `crates/world/src/blocks/builder.rs`、`blocks.rs`：`ItemProps`、`Item` 加燃烧刻数。
- `crates/sim`：新文件 `item_use.rs`（使用时的上下文、派发）、`turn.rs`（旋转、镜像）、`hooks/placement.rs`（只读的放置查询）；`item_behavior.rs`、`behavior.rs` 加方法；`rules.rs` 把物品自带的燃烧刻数并进燃料表；`hooks/mod.rs` 加 `block_item_with`、`UseItemOn` 加两个字段；`tech/{ie,batcher,multiblock}.rs` 换旋转的调用。
- `crates/client`：`interact.rs`（右键、右键生物、吃完三处接上）、`gui/screen.rs`（提示文字）、`effortless/{mod,pattern}.rs`（换旋转的调用）、新的试玩视图。
- `crates/modapi` 导出新类型；`crates/modtest` 加测试物品；`mods/mcwwindows`、`mods/mcwfurnitures` 试点。
- 玩家看得出来的变化：窗户的锤子、钥匙、三种材料多一行灰色说明；轻松建造镜像柜台、窗帘这些 jar 里没写 `mirror` 的方块时，朝向不再跟着翻（和 jar 一样）。
- 存档格式不变。
- 性能：没带行为的物品和方块只多一次判空。验收照例外 3 欠着，收尾对照一次。
