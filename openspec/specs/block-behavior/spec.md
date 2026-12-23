# block-behavior Specification

## Purpose

让模组注册的方块有自己的行为：右键、放置、邻居变化、放下和移除、随机刻、计划刻时游戏调用它的方法，方法名和调用时机照原版 26.3 的 `BlockBehaviour` / `Block`；碰撞箱、轮廓、面剔除、挡光、要不要随机刻在注册时就定下来。

## Requirements

### Requirement: 右键模组方块

玩家右键模组方块时，右键方块事件没被取消，而且玩家没潜行或者两只手都空着，SHALL 先调方块的 `use_item_on`（带上手里的物品）；它返回"交给空手处理"、而且是主手时，SHALL 再调 `use_without_item`。两者之一返回"已处理"时，手里的物品 SHALL NOT 再被使用（比如不会放下方块）；都没处理时，物品照常使用。顺序照 26.3 `ServerPlayerGameMode#useItemOn`。

#### Scenario: 空手右键

- **WHEN** 测试模组的方块 `rmc_test_a:toggle`（属性 `on`，`use_without_item` 把 `on` 取反并返回"已处理"，`use_item_on` 用默认的"交给空手处理"）在 (0,64,0)，`on` 为假；玩家空手右键它
- **THEN** (0,64,0) 的 `on` 变成真

#### Scenario: 拿着方块右键，方块的反应优先

- **WHEN** 同上，玩家主手拿 64 个泥土，不潜行，右键它的顶面
- **THEN** `on` 变成真，(0,65,0) 还是空气，手里还是 64 个泥土

#### Scenario: 潜行时拿着东西跳过方块的反应

- **WHEN** 同上，玩家主手拿 64 个泥土，潜行着右键它的顶面
- **THEN** `on` 还是假，(0,65,0) 是泥土，手里剩 63 个

#### Scenario: 事件取消在前

- **WHEN** 同上，处理器取消了所有右键方块事件，玩家空手右键它
- **THEN** `on` 还是假

#### Scenario: use_item_on 自己处理

- **WHEN** 测试模组的方块 `rmc_test_a:keyhole` 的 `use_item_on` 在手里是钻石时把属性 `locked` 取反并返回"已处理"，否则返回"交给空手处理"；它的 `use_without_item` 返回"没处理"；玩家主手拿钻石右键它
- **THEN** `locked` 取反了，手里还是原来那么多钻石

### Requirement: 放置模组方块

玩家用模组方块的方块物品放方块时，SHALL 调方块的 `get_state_for_placement` 决定放成什么状态（带上点到的面、点到的位置、玩家的朝向、是否潜行）；返回"放不了"时那一格 SHALL 不变，物品 SHALL 不减。放置事件里的方块状态 SHALL 是它返回的状态。方块写进世界以后 SHALL 调 `set_placed_by`。

#### Scenario: 按点到的面定状态

- **WHEN** 测试模组的方块 `rmc_test_a:facing`（属性 `facing`，`get_state_for_placement` 取点到的面）；玩家对着 (0,63,0) 石头的顶面放它
- **THEN** (0,64,0) 是 `rmc_test_a:facing[facing=up]`

#### Scenario: 放不了

- **WHEN** 测试模组的方块 `rmc_test_a:picky` 的 `get_state_for_placement` 总是返回"放不了"；玩家手拿 5 个它，对着石头顶面右键
- **THEN** (0,64,0) 还是空气，手里还是 5 个

#### Scenario: 放置事件看到的状态

- **WHEN** 有一个处理器记下放置事件里的方块状态，玩家对着石头的顶面放 `rmc_test_a:facing`
- **THEN** 处理器记下的是 `rmc_test_a:facing[facing=up]`

#### Scenario: 放好以后调 set_placed_by

- **WHEN** 测试模组的方块 `rmc_test_a:facing` 的 `set_placed_by` 记下被调用时这一格的方块；玩家放下它
- **THEN** `set_placed_by` 被调用了 1 次，记下的是 `rmc_test_a:facing[facing=up]`

### Requirement: 邻居变化

模组方块的邻居变了以后（照原版带邻居更新的 `setBlock`），SHALL 调它的 `update_shape`（带上邻居的方向和新状态），用返回的状态替换这一格；返回空气时这一格 SHALL 被拆掉。另外 SHALL 调它的 `neighbor_changed`（带上变化那一格的位置）。

#### Scenario: 按邻居改状态

- **WHEN** 测试模组的方块 `rmc_test_a:watcher`（属性 `covered`，`update_shape` 在上面一格不是空气时设为真、是空气时设为假）在 (0,64,0)；玩家在 (0,65,0) 放一块泥土，再挖掉它
- **THEN** 放下泥土后 `covered` 是真，挖掉后是假

#### Scenario: 返回空气就拆掉

- **WHEN** 测试模组的方块 `rmc_test_a:needs_floor` 的 `update_shape` 在下面一格是空气时返回空气；它在 (0,65,0)，下面 (0,64,0) 是泥土；玩家挖掉 (0,64,0)
- **THEN** (0,65,0) 变成空气

#### Scenario: neighbor_changed 带位置

- **WHEN** 测试模组的方块 `rmc_test_a:watcher` 的 `neighbor_changed` 记下传进来的位置；它在 (0,64,0)，玩家在 (1,64,0) 放一块泥土
- **THEN** 记录里有 (1,64,0)

### Requirement: 放下和移除

模组方块写进世界以后（不管是玩家放的、行为方法放的，还是命令放的）SHALL 调它的 `on_place`（带上这一格原来的状态）。一格从模组方块换成不同的方块（包括空气）以后，SHALL 调原来那个方块的 `affect_neighbors_after_removal`；只是同一个方块换了状态时 SHALL NOT 调。

#### Scenario: 命令放的也调 on_place

- **WHEN** 处理器交出"把 (0,64,0) 换成 `rmc_test_a:watcher`"，测试方块的 `on_place` 记下原来的状态
- **THEN** `on_place` 被调用了 1 次，记下的原来的状态是空气

#### Scenario: 拆掉调 affect_neighbors_after_removal

- **WHEN** 测试模组的方块 `rmc_test_a:toggle` 的 `affect_neighbors_after_removal` 记下调用次数；玩家右键它两次，再挖掉它
- **THEN** 只记下 1 次（右键只改了状态，不算）

### Requirement: 行为方法直接改世界

行为方法 SHALL 能直接读写世界：改方块（和原版带邻居更新的 `setBlock` 一样，邻居照样收到形状更新）、排计划刻、播放声音、扔出物品。改完立刻生效，同一个方法里后面读到的是改过的状态。

#### Scenario: 改的方块邻居收到更新

- **WHEN** 测试模组的方块 `rmc_test_a:toggle` 的 `use_without_item` 还把 (0,65,0) 换成石头；(1,65,0) 是 `rmc_test_a:watcher`；玩家空手右键 (0,64,0) 的 toggle
- **THEN** (0,65,0) 是石头，(1,65,0) 的 watcher 的 `update_shape` 被调用过，方向是西（-x）

#### Scenario: 播放声音

- **WHEN** 测试模组的方块 `rmc_test_a:toggle` 的 `use_without_item` 在 (0,64,0) 播放声音 `minecraft:block.wooden_door.open`；玩家空手右键它
- **THEN** 这一刻世界发出的声音里有一条 `minecraft:block.wooden_door.open`，位置 (0.5,64.5,0.5)

### Requirement: 随机刻

注册时标明要随机刻的模组方块 SHALL 按原版的随机刻规则（`randomTickSpeed` 为 3：每个区段每刻随机抽 3 格）被调 `random_tick`；没标明的 SHALL NOT 被调。

#### Scenario: 整个区段都是随机刻方块

- **WHEN** 一个区段（16×16×16）全部填满注册时标明要随机刻的测试方块 `rmc_test_a:ticker`，推进 10 刻
- **THEN** `random_tick` 一共被调用了 30 次

#### Scenario: 没标明的不调

- **WHEN** 同一个区段全部填满没有标明随机刻的测试方块 `rmc_test_a:watcher`，推进 10 刻
- **THEN** `random_tick` 一次也没有被调用

### Requirement: 计划刻

行为方法排下计划刻以后，到点时 SHALL 调这一格方块的 `tick`；到点时这一格已经不是这个方块，SHALL NOT 调。计划刻 SHALL 随存档保存。

#### Scenario: 5 刻以后

- **WHEN** 测试模组的方块 `rmc_test_a:delay` 的 `on_place` 排下 5 刻后的计划刻，`tick` 记下当时的世界刻；在第 100 刻放下它
- **THEN** `tick` 只被调用 1 次，记下的是第 105 刻

#### Scenario: 方块没了不调

- **WHEN** 同上，放下后第 2 刻把它挖掉
- **THEN** `tick` 一次也没有被调用

#### Scenario: 计划刻随存档

- **WHEN** 同上，放下后第 2 刻保存，重新读档后再推进 3 刻
- **THEN** `tick` 被调用 1 次

### Requirement: 外形、遮挡和挡光在注册时定下

模组方块注册时 SHALL 给出每个状态的轮廓形状和碰撞形状（两者可以不同，碰撞形状可以为空，可以高出这一格，最高 1.5 格），是否遮挡相邻的面，以及挡光多少；这些 SHALL 在注册表冻结时算好，游戏运行中不再调模组的代码。没给挡光的，SHALL 照 26.3 `BlockBehaviour` 的默认算法按形状和遮挡算。

#### Scenario: 碰撞形状为空的状态能穿过

- **WHEN** 测试模组的方块 `rmc_test_a:toggle` 在 `on` 为真时碰撞形状为空、轮廓是整格；(1,64,0) 是 `on` 为真的它，玩家站在 (0.5,64,0.5) 朝 +x 走 40 刻
- **THEN** 玩家走过了 x=2；准星对着 (1,64,0) 时选中的是这一格

#### Scenario: 碰撞形状挡住

- **WHEN** 同上，但 `on` 为假（碰撞形状是整格）
- **THEN** 玩家的 x 一直小于 1

#### Scenario: 不遮挡的方块不剔除邻居的面

- **WHEN** 测试模组的方块 `rmc_test_a:watcher` 注册为不遮挡相邻的面，它在 (1,64,0)，(0,64,0) 是石头
- **THEN** 网格化 (0,64,0) 时，石头朝 +x 的面画出来了

#### Scenario: 高出一格的碰撞

- **WHEN** 测试模组的方块 `rmc_test_a:tall` 的碰撞形状高 1.5 格，它在 (1,64,0)，玩家站在 (0.5,64,0.5) 朝 +x 一边走一边跳 40 刻
- **THEN** 玩家的 x 一直小于 1
