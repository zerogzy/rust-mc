# 审查记录：vanilla-parity

## 场景对照表（任务 10.2、10.3）

三份规格增量的全部场景（64 个：mod-events 36、incontrol-rules 23、mod-resources 5）和对应的测试。测试按注释「能力 / 需求 / 场景」找出来，逐个核对过函数名。文件简写：sim = `crates/sim/tests/scenario_mod_events.rs`，cme = `crates/client/src/scenario_mod_events.rs`，cir = `crates/client/src/scenario_incontrol_rules.rs`，ir = `mods/incontrol/tests/scenario_incontrol_rules.rs`，ar = `crates/assets/tests/scenario_mod_resources.rs`。都在集成层，没有要真实 GPU 才看得到的。

**mod-events**

| 需求 | 场景 | 测试 |
|---|---|---|
| 处理器的调用顺序 | 不同优先级 | sim `order_by_priority` |
| | 同一优先级 | sim `order_same_priority` |
| 处理器通过命令改动世界 | 换方块 | sim `cmd_set_block` |
| | 给玩家物品，放不下的掉在脚下 | cme `give_overflow_drops_at_feet` |
| | 扔出物品 | sim `cmd_drop_item` |
| | 扣血、着火、药水效果、提示 | cme `damage_fire_potion_message` |
| | 改玩家的附件 | sim `改玩家的附件`；cme `改玩家的附件` |
| 破坏方块事件 | 取消挖掘 | cme `cancel_dig` |
| | 事件里的玩家信息 | sim `break_event_actor_info` |
| | 爆炸不触发 | sim `explosion_no_break_event` |
| | 同一格换上的方块也被挖掉 | sim `break_event_replaced_block_dug` |
| | 取消时换上的方块留下 | sim `break_event_cancel_keeps_replaced` |
| | 命令把这一格拆了就不再掉第二次 | sim `break_event_cmd_break_no_double_drop` |
| 放置事件 | 取消放置 | cme `cancel_place` |
| | 不挡方块自己的反应 | cme `place_cancel_keeps_block_reaction` |
| | 处理器看到放下的方块 | sim `place_event_sees_placed_block` |
| | 取消时命令换上的被盖掉 | sim、cme `place_cancel_overrides_cmd_block` |
| | 没取消时留着命令换上的 | sim、cme `place_keeps_cmd_block` |
| | 取消时方块自己的放下反应没有发生 | sim `place_cancel_no_on_place` |
| | 放行以后才做放下反应 | sim `place_on_place_after_event` |
| | 两格方块只触发一次，取消时两格都还原 | sim、cme `place_two_block_once_both_restored` |
| 右键方块事件 | 取消后箱子不开 | cme `use_on_cancel_chest_stays_closed` |
| | 一次右键只触发一次 | cme `use_on_fires_once_per_click` |
| | Carry On 搬起时不触发 | cme `use_on_not_fired_when_carry_on_lifts` |
| 玩家每刻事件（含死着、睡着） | 每刻一次 | cme `player_tick_every_tick` |
| | 死着和睡着时照常触发 | cme `player_tick_while_dead`、`player_tick_while_asleep` |
| 往玩家物品栏里加物品的命令 | 超过一组的拆开放 | cme `inventory_add_splits_over_a_stack` |
| | 没全放进去时执行后续命令 | cme `inventory_add_partial_runs_or_else` |
| | 数量是 0 时不成功 | cme `inventory_add_zero_fails` |
| | 创造模式放不下也算成功 | cme `inventory_add_creative_full_succeeds` |
| 在玩家身上生成掉落物的命令 | 在玩家身上生成掉落物 | cme `spawn_at_player_drops` |
| | 数量是 0 时不生成 | cme `spawn_at_player_zero_nothing` |
| 处理器出错 | 出错的模组和事件写进日志 | sim `handler_panic_logged` |
| 死着的玩家照常收到命令 | 物品栏在死的那一刻掉出去 | cme `death_drops_inventory_at_once` |
| | 死着时给的物品重生后没有了 | cme `death_given_items_gone_after_respawn` |
| | 死着时加的效果重生后没有了 | cme `death_effects_gone_after_respawn` |

**incontrol-rules**

| 需求 | 场景 | 测试 |
|---|---|---|
| 玩家操作类规则只取第一条对上的 | 拒绝并提示 | ir `deny_with_message` |
| | 条件不满足照常 | ir `condition_not_met_normal` |
| | 只用第一条 | ir `only_first_rule` |
| | 拒绝时动作照样执行 | ir `deny_still_runs_actions` |
| | 同一格换上的方块被挖掉 | ir `replaced_block_dug` |
| | 放置规则 | ir `place_rule` |
| | 放置被拒绝时换上的方块被盖掉 | ir `place_deny_overrides_setblock` |
| | 左键规则 | ir `left_click_rule` |
| | 右键规则 | ir `right_click_rule` |
| 玩家效果规则按每个玩家的刻数看 | 每 20 刻给一次 | ir `effects_every_20_ticks` |
| | 进世界第一刻不给 | ir `effects_not_on_first_ticks` |
| | 睡着时照常给 | cir `effects_while_asleep` |
| | 死着时给的重生后没有了 | cir `effects_while_dead_gone_after_respawn` |
| | 重生后接着数 | cir `effects_count_continues_after_respawn` |
| | 重新进世界从 1 数起 | cir `effects_count_restarts_on_reopen` |
| give 和 drop 的物品写法 | 前面带数量的旧写法不认 | ir `count_prefix_string_rejected` |
| | drop 的数量没有上限 | ir `drop_count_unbounded` |
| give 和 drop 有几项时只挑一项 | 几项时只给一项 | ir `several_items_give_one` |
| | 权重 | ir `weighted_pick` |
| give 给物品的做法 | 超过 64 个的拆开放 | cir `give_splits_over_64` |
| | 放不全时再掉出一整份 | cir `give_partial_drops_whole_amount` |
| | 一点也放不下 | cir `give_none_fits` |
| | 数量是 0 时什么也不发生 | ir `give_zero_nothing` |

**mod-resources**

| 需求 | 场景 | 测试 |
|---|---|---|
| 方块状态和模型的写法 | 半透明的模型画在半透明层 | ar `translucent_model_goes_to_translucent_layer` |
| | 写了 render_type 也按贴图分层 | ar `render_type_is_ignored` |
| | 一个模型里的面各算各的 | ar `faces_layered_independently` |
| | force_translucent | ar `force_translucent_goes_to_translucent_layer` |
| | 变体旋转 | ar `variant_x_rotation` |

## 各组的源码对照

每个移植的组提交后，派一个只读子代理只拿这一组的改动和 design.md 这一条「对照」里列的源文件逐个方法、逐个分支对照（tasks.md 开头的「源码对照」）。下面每组记意见、采纳与否、理由、对应的提交。

### 第 3 组（D2、D3；改动 `62022fc..774f4fc`）

1. 旁观者重生后物品栏被清空，原版 `restoreFrom` 在旧玩家是旁观者时 `transferInventoryXpAndScore` 整份带过。采纳：design D3 改正（`2527ad2`），`respawn` 看旧玩家的模式。
2. 重生后选中格应回到 0：不保留物品栏时新玩家是新的 `Inventory`，`PlayerList.respawn` 不发 `ClientboundSetHeldSlotPacket`（只在 `placeNewPlayer` 188 行、`sendAllPlayerInfo` 677 行发）。采纳：design 原来写"选中的格子不动"和源码对不上，同上改正；单元测试 `respawn_clears_inventory` 原来断言选中格是 4，是照错的 design 写的，按改正后的 design 改成 0。
3. 鼠标上拿着的东西原版不在 `dropAll` 里，要等重生移除旧玩家时 `AbstractContainerMenu.removed` 往前扔。不改实现：和合成格一样是原来 `check_death` 就有的做法，记进 design「有意不照搬」（`2527ad2`）。
4. 掉落顺序：原版主栏、副手、盔甲（脚到头）。采纳，只换迭代顺序，不加分支。
5. 在 `fx` 里死的要到这一刻末尾才掉。不改：design 定的三个调用点；这一刻里不会重生，东西不会丢。记进 design「有意不照搬」（`2527ad2`）。

对上了的：起点高度、速度、拾取延迟；只掉一次；旁观者死时不掉；玩家每刻事件死着、睡着照常触发。没照搬的"旁观者碰到未加载区块时跳过 `doTick`"、Pre 和 Post 两次触发是原有设计，不在本组范围。

### 第 4 组（D4；改动 `a6be0a3..db23b4e`）

1. 叠进副手时原版 `setPopTime(5)`，我们只有主栏 36 格有弹跳计时。不改：只是画面，现有的 `Inventory::add` 也这样；记进 design D4「有意不照搬」（`c15deeb`）。
2. 掉落物初速度原版用掉落物自己的 `nextDouble`，我们取 `lv` 的 24 位 `float`，挪动世界随机序列。不改：`Throw` 的初速度在 sim 这边算，手里只有 `lv` 的随机数；记进 design D4「有意不照搬」（`c15deeb`）。
3. 每格上限原版是 `min(99, 物品上限)`（`Container.getMaxStackSize`），我们没封顶。采纳：`has_space` 和 `add_resource` 用 `slot_max`。现在注册表里没有上限超过 99 的物品，没有加测试。
4. `free_slot` 在抱着东西时跳过选中格：Carry On 的 mixin，原有的，不算问题。

对上了的：查找顺序、`has_space` 的条件、`add_resource` 放进 0 个时不弹跳、do-while 的结束条件和返回值、创造模式、空物品、`spawn_at` 的位置、y 初速度、拾取延迟。

另：实施第 5 组前发现 design D5 要的"玩家附件标 `copy_on_death`、不带存档写法"注册时就会报错（框架照 NeoForge），改成挂世界附件（`c15deeb`）。

### 第 5 组（D5、D6；改动 `c83ac78..f350740`）

1. 有效 id 后面带 `/`、`{` 的写法原模组还能认出物品（带 `{}` 套空组件），我们报错。不改：design D6「有意不照搬」已写带 `{` 按写错处理；带 `/` 的两边都认不出物品，原模组跳过这一项，我们整条不生效，属于同一节"认不得的物品 id"那一条。
2. 权重前缀原模组用 `Character.isDigit`（认全角、阿拉伯数字），我们只认 ASCII 数字。不改：只有手写非 ASCII 数字才碰到，影响极小。
3. 数字写法和精度（`2.9999999999999999`、`2f`、`inf`）：不改，影响极小；超出 32 位已在「有意不照搬」。
4. 动作顺序原模组是效果、着火、扣血、提示、给、掉、换方块（`RuleBase.addActions`），我们是提示在前、扣血在给之后。原来就有的问题，能机械地改：采纳，单独提交，加单元测试 `commands_order`。
5. `timeout` 原模组按 `getAsInt` 回绕再 `>0 ? t : 1`，`"20.5"` 抛异常；我们截在 1 到 u32 上限、`"20.5"` 读成 20。原来就有的，不在本变更范围：不改，10.1 记进 `docs/待办.md`。

对上了的：权重字符串、对象写法各键、挑选（只有一项不抽随机数、`<=`、全没挑中）、空的和数量 ≤0、give 的命令和 dy、drop 拆分、刻数（先加 1 再判断、`wrapping_add`、第一条对上就停、死着睡着照常、重生不清零）。

### 第 6 组（D7；改动 `664739b..40f4bb8`）

1. 原版事件之后照样调记下的方块的 `playerWillDestroy`（TNT、火、潜影盒、蜂箱的副作用），`dig_replaced` 不调。不改：design 本来就定了"`dig_as` 的按种类处理在 `dig_replaced` 里都不做"，补进 D7「有意不照搬」。
2. 采集不了时也发掉落事件，NeoForge 只在 `changed && canDestroy` 时发。不改：现行规格 mod-events「掉落事件」要求这样，和 `destroy_by` 一致。
3. 掉落列表在移除之前算，原版移除后才算（箱子内容在移除时已经撒出）。不改：design D7 第 3 步定的；只在潜影盒这类少数情况下去向不同，补进「有意不照搬」。
4. 疲劳原版只在移除成功且能采集时加，client 只看能不能采集。不改：要让 `dig` 多报一个结果，影响极小；补进「有意不照搬」。
5. 创造模式挖树也掉是本项目的规则，`dig_replaced` 创造模式一律不掉。不改，补进「有意不照搬」。

对上了的：取消、没变、变了三条路；这一格已经是空的（含液体）；创造模式移除不掉；返回值和扣耐久；方块实体移除。

### 第 7 组（D8；改动 `a43dc75..c3c6711`）

1. 取消放门、床、双格植物时，还原主格引起的形状更新把另一半拆掉并掉出一件，多出物品；NeoForge 还原期间 `restoringBlockSnapshots` 压住掉落。采纳：还原期间 `quiet` 压住放置的那种方块，加单元测试 `place_cancel_two_block_no_drops`（改前门那一项失败，掉出 1 件）。design D8 先改（`c7721cc`）。
2. 主格还是同一种方块、只是状态被命令引起的形状更新改了（箱子连上命令放在旁边的箱子），代码按"不是 `state`"走了被换掉那条路，跳过写入后果，没有方块实体；NeoForge 放行后对快照格照样 `onPlace`。采纳：改按 `same_block` 判断、按现在的状态 `put_placed`，加单元测试 `place_main_state_changed_still_placed`（改前失败，没有方块实体）。
3. 主格被换成别的方块时，原版出声和 `setPlacedBy` 按现在的方块算，我们按放的方块出声。不改，补进 D8「有意不照搬」。
4. 放行时另一半只看是不是悄悄写的状态就写回再 `set`。不改：结果和原版逐格比较相同，补进「有意不照搬」。
5. `PlaceBlock` 的文档注释还写着"还没写进世界"。采纳，改成发事件时已经悄悄写上。

对上了的：快照的格子和顺序、取消时倒着还原用 UPDATE_ALL、命令马上执行、主格没动时撤掉悄悄写的再正式放、调用方取消不扣物品不出声、没有处理器时不变。

### 第 9 组换层对照（9.4）

窗户 jar 每个方块状态用到的模型、每个面，改前改后各导出 163370 行，逐行一一对应（键是模型、x、y、uvlock、朝向、贴图、四个角）。换了层的 138706 个面：

| 模型 | 面数 | 从 → 到 | 原因 |
|---|---|---|---|
| `mcwwindows:block/window/*` | 42728 | 镂空 → 实心 | jar 写了 `render_type: cutout`，贴图本身不透明（木头、原木、石头、砖、模组的百叶窗和窗帘贴图，共 133 张） |
| `mcwwindows:block/window_barred/*` | 33516 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/curtain/*` | 26880 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/resizeable/*` | 17248 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/blinds/*` | 13920 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/shutter/*` | 2432 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/gothic/*` | 1974 | 镂空 → 实心 | 同上 |
| `mcwwindows:block/window/one_way_glass`、`one_way_glass_pane`（x=0，y=0/90/180/270 各 1 面） | 8 | 半透明 → 实心 | jar 写了 `render_type: translucent`，贴图 `mcwwindows:block/one_way_glass` 这几个面 uv 盖住的是不透明的部分 |

没有面换进镂空层或半透明层。没换层的：实心 5688、镂空 18136、半透明 840 个面（贴图确实有透明像素的照旧）。

### 第 9 组（D9；改动 `88a07b1`）

`NativeImage` 不在 reference 里，子代理按本机 26.3 jar 用 `javap -c -p` 读了字节码：区间越界抛 `IllegalArgumentException`（界是整张图，不是一帧），循环上界不含，区间为空不进循环、返回 NONE。

1. 区间为空（uv 宽或高为 0、落在像素边界上）时原版不看像素、算不透明，我们至少看一个像素。窗户 jar 里这样的面有 16 个，12 个在厚度为 0 的边上本来就跳过，4 个是 `blinds_top*.json` 的 `[0,0,0,0]` 上面，贴图是全不透明的原木，现在画面不变。采纳：design D9 先改（`4e59d91`），去掉三处"至少一个像素"，加单元测试 `transparency_empty_range`。OBJ 四边形共用这个函数，一起改，D9 已写明。
2. uv 超出 0～16、贴图不是全不透明时，原版抛异常、`ModelBakery` 记 `Unable to bake model`、这个方块状态烘焙失败；动画贴图 v 越过一帧时读到下一帧。我们截在当前帧里照常画。窗户 jar 里 1944 个面没有越界的。照搬要加"烘焙失败回落到缺失模型"，是玩家看得到的行为、超出本组任务：不改，D9 记为待用户定，收尾报告里交用户。
3. 对象写法的贴图引用：原版 `{"sprite":"#foo"}`、缺 `sprite`、`force_translucent` 不是布尔都让模型读不出来；我们都接受（`#foo` 跟着引用走，对象自己的 force 丢了）。原来就有的，没有 jar 这样写：不改，记进 `debt.md`。
4. uv 数字先读成 f64 再转 f32，原版直接读 f32，极少数情况下差最后一位；uv 不是 4 个数、写成字符串时的处理也不同。原来就有的，影响极小：不改。
5. 原版命名空间的贴图 `pack_texture` 只按竖排切帧，mcmeta 横排帧时部分 uv 的区域按整条算。原来就有的：不改，记进 `debt.md`（冲刺规矩：欠的记 `debt.md`，冲刺后并进 `docs/待办.md`；意见 3、4 和第 5 组意见 5 同样）。

对上了的：floor、ceil 取整和运算次序（同样的 f32 运算，界内结果逐位相同）；uv 颠倒取最小最大；uvlock、旋转之前算；`default_uv` 六个方向；全 uv 和全不透明两条快捷路径的结果；透明度到层的对应（半透明优先，只有全透明进镂空）；0 和 255 以外算半透明；`force_translucent` 及它跟着引用走、缺失贴图时保留；一个面一个面地定；没有别的地方再读 `render_type`。

## 收尾自查（任务 10.3，冲刺规矩代替统一审查）

2026-12-24 起本变更照 `docs/冲刺.md` 做：不派审查子代理，主代理自查一次，只返工三类问题：会崩或卡死的、会坏存档或丢数据的、展示时看得出来的。其余记进 `debt.md`。

查了什么：
1. 场景对照表（本文件开头）：64 个场景都有测试，都在集成层。
2. 测试有没有被削弱：列出 `git diff 6a2b8d3..HEAD` 里测试代码删掉的断言，一共 6 处：
   - `scenario_mod_resources.rs` 里按 `render_type` 分层的断言；
   - client `scenario_mod_events.rs` 里死着、睡着时不触发的两条；
   - sim `hooks/mod.rs` 里破坏命令在挖之后、金块留下的一条；
   - incontrol `rules.rs` 里 give 按 64 拆三项的一条；
   - incontrol 场景里死着不给钻石、40 刻给 2 个的几条。

   这 6 处都是规格改了的行为，都换成了新行为的断言。没有加 `#[ignore]`，没有删测试，没有放宽容差。
3. 通读非测试代码的 diff（`crates/sim` 的派发、挖、放，`crates/client` 的死亡、重生、命令执行，`world::log`，`mods/incontrol`，`crates/assets/src/model.rs`）：
   - 会崩或卡死的：没有。
     - `add_count` 每轮至少放进一个，放不进就停；`spawn_at`、drop 拆分都有 64 份的上限；
     - `InventoryAdd` 的 `or_else` 只嵌套 InControl 给的一层；
     - 透明度的下标截在贴图里，空区间不进循环；
     - 处理器 panic 照设计照常往外传，崩之前写日志。
   - 会坏存档或丢数据的：没有。
     - effects 的计数是不存档的世界附件，存档格式不变；
     - 死的那一刻掉出的物品走 `Event::Scatter`，位置在死时就定了；
     - `death_dropped` 不进存档，重新读档后物品栏已经是空的，不会再掉一次。
   - 展示时看得出来的：窗户的不透明面从镂空层回到实心层，单向玻璃 8 个面从半透明层回到实心层（第 9 组换层对照表）。这是规格要的变化，端到端截图时核对。
4. 移植的数值抽查：InControl 原源码 `RuleBase.java` 409、420 行 `spawnAtLocation(item.copy(), 1.05f)` 和我们 give 放不下时的 `dy` 1.05 对上；第 5 组的源码对照已逐条对过权重、挑选、刻数。

查出的问题：没有要返工的。

## 全量测试和端到端（任务 10.4、10.5，`40f8dff`）

- CI：运行 51425191238（release 编译和 `tools/ci/test.ps1 -Ci`）通过。本机 `pwsh tools/ci/test.ps1 -Local` 通过，101 个测试，最慢的一个测试程序 1.75 s。
- `tools/模组接口/窗户截图检查.py`：通过，品红色像素 0，窗户那一带和对照不一样的像素 35.1%。
- `--ui-test windows-play:place`、`use`、`dig` 三步退出码都是 0，截图和日志对得上：放下、打开以后，挖掉的那格物品回到了物品栏。
- main 和本分支各拍一张 `--ui-test windows`：差别大于 8 的像素有 6552 个（0.45%），分散在整个画面（云和后期），窗户一带看不出不同。这和 9.4 的表对得上：换了层的都是贴图不透明的面，放在实心层和放在镂空层画出来一样。
