# 审查记录

## 规格场景对照

勾选表示已有对应断言，或已核实删除、迁移。

### `level-set`（新增）

`crates/server/tests/scenario/level_set.rs`

- [x] 数据包加一个维度 → `数据包加一个维度`、`数据包维度的方块`
- [x] 次序 → `次序`
- [x] 旧世界后来加了数据包 → `旧世界后来加了数据包`
- [x] 数据包拿掉了 → `数据包拿掉了`、`数据包放回来还有改过的方块`
- [x] 盖掉主世界的数据包拿掉了 → `盖掉主世界的数据包拿掉了`
- [x] 存档里的维度建不出来 → `存档里的维度建不出来`
- [x] 数据包里写错了 → `数据包里写错了`
- [x] 引擎还生成不了的维度 → `引擎还生成不了的维度`
- [x] 两个世界的地形 → `两个世界的地形`
- [x] 开和关 → `开和关`
- [x] 主世界是超平坦 → `主世界是超平坦` 断言两个维度的 `flat`。噪声维度玩家收到的 `is_flat` 尚无直接断言。

`crates/game/tests/scenario/level_set.rs`

- [x] 同一个位置互不相干 → `same_position_in_two_levels`
- [x] 生物和掉落物 → `mobs_and_items_stay_in_their_level`
- [x] 计划刻 → `button_pops_on_the_same_tick`
- [x] 冻结 → `freeze_stops_every_level`
- [x] 时间只走一遍 → `time_passes_once_for_three_levels`
- [x] 规则在别的世界里改 → `difficulty_set_in_another_level`
- [x] 边界各是各的 → `each_level_has_its_own_border`
- [x] 没有天空的维度 → `no_rain_without_a_sky`
- [x] 两个露天的维度 → `two_open_levels_count_down_twice`
- [x] 停下和接着走 → `empty_level_stops_and_goes_on`
- [x] 主世界有人时不停 → `level_with_a_player_never_stops`
- [x] 每刻 → `moments_of_one_tick`
- [x] 处理器改方块 → `handler_writes_to_its_own_level`

`mods/cc_system_devices/tests/scenario/mod_server_data.rs`

- [x] 世界停下来 → `computer_expires_when_its_level_stops` 断言洞穴电脑从运行名单移除、主世界电脑继续运行。`src/host.rs` 的 `closing_discards_waiting_work_in_just_one_level` 核对等待的任务和声音。

### `level-storage`（新增）

`crates/server/tests/scenario/level_storage.rs`

- [x] 存在哪 → `两个维度存在哪`、`存在哪`（仅主世界）
- [x] 存了再开 → `两个维度存了再开`
- [x] 命令数据认得别的世界的生物 → `命令数据认得别的世界的生物`
- [x] 一个维度的文件写不了 → `洞穴的区域文件写不了`、`一个维度的文件写不了`（仅主世界）
- [x] 一个维度的 `level.json` 坏了 → `洞穴的level_json坏了`、`一个维度的level_json坏了`（仅主世界）
- [x] 只写了维度的文件 → `只写了维度的文件`
- [x] 备份也对不上 → `备份也对不上`
- [x] 单人 → `单人不打开旧格式`
- [x] 没写版本号 → `没写版本号`
- [x] 专用服务器 → `专用服务器不打开旧格式`
- [x] 不拿备份充数 → `不拿备份充数`

### `reserved-chunks`（新增）

`crates/world/tests/scenario/reserved_chunks.rs`

- [x] 是空的 → `forced_reserved_chunk_is_all_air`
- [x] 没点名的不加载 → `player_view_does_not_load_reserved_chunks`、`removing_ticket_unloads_even_in_view`
- [x] 没有生成记录 → `generated_save_omits_reserved_chunks`

- [x] 改动存得下 → `crates/server/tests/scenario/level_storage.rs` 的 `保留区块的改动存得下`。

### `world-generator`（修改「存档记生成器」）

`crates/client/src/scenario_world_generator.rs`

- [x] 存了再开 → `jar_normal_world_survives_reopen`
- [x] 旧存档（当前格式，缺生成器字段）→ `old_saves_open_as_before`
- [x] 缺生成器 → `missing_generator_refuses_to_open`
- [x] 新的超平坦 → `flat_saves_keep_their_layers`

### `content-registry`

`crates/client/src/scenario_content_registry.rs`

- [x] **修改**「存档写全名」／方块名表写全名 → `方块名表写全名`
- [x] **修改**「存档写全名」／物品写全名 → `物品写全名`
- [x] **修改**「存档写全名」／写进去读回来一样 → `写进去读回来一样`、`游戏里开了再存一样`
- [x] **修改**「存档写全名」／拒绝更新的存档 → `拒绝更新的存档`
- [x] **新增**「旧设置里的名字」／旧设置里的物品名 → `旧设置里的物品名`，从已删除的「旧存档能读」迁入。
- [x] **删除**「旧存档能读」／读版本 2 的样本存档 → 原 `读版本2的样本存档` 已删除。
- [x] **删除**「旧存档能读」／旧存档再保存 → 原 `旧存档再保存` 已删除，当前格式的往返由 `游戏里开了再存一样` 覆盖。

### `block-entity`

`crates/client/src/scenario_block_entity.rs`

- [x] **新增**「格子里的东西跟着世界存」／存下再读回来一样 → `存下再读回来一样`，从已删除的「格子里的东西随存档」迁入。
- [x] **删除**「格子里的东西随存档」／存档版本号不变 → 原 `存档版本号不变` 已删除。
- [x] **删除**「格子里的东西随存档」／旧存档读得出来 → 原 `旧存档读得出来` 已删除。

### `mod-menus`、`mod-worldgen`（修改兼容范围）

- [x] 方块实体自己的数据随存档 → `crates/client/src/scenario_mod_block_entity.rs` 的 `存下再读回来`、`旧存档没有数据`，`crates/sim/tests/scenario/mod_block_entity.rs` 的 `换方块就没了`。
- [x] 已生成的区块不动 → `crates/client/src/scenario_mod_worldgen_save.rs` 的 `后装的地物不进去过的区块`、`再存再开还是一样`、`旧存档`、`记录坏了`。

### `game-authority`（删除「存档不变」）

`crates/client/src/scenario_game_authority_save.rs`

- [x] **删除**旧存档 → 原 `旧存档读进来再存不变` 已删除。当前格式的掉落物往返由 `存档里的掉落物` 覆盖，归属「掉落物归权威一侧」。

## 第 1 组

- 实现写在场景测试前面（没有先看到测试失败）。补救：提交前做变异检查，逐处去掉「旧格式拒绝」「对得上的备份」「`level.json` 没写成就不写 `world.json`」「没写成的下次再写」，看守着它的测试各自失败，结果记在下面。
- 场景测试 `crates/server/tests/scenario/level_storage.rs` 由子代理照规格写，写的时候看过实现的函数体，不算完全不知道实现。
- 删掉的测试都对得上 REMOVED 的场景：`存档版本号不变`、`旧存档读得出来`（block-entity）、`读版本2的样本存档`、`旧存档再保存`（content-registry）、`旧存档读进来再存不变`（game-authority）。后两个里还要的部分留成了 `游戏里开了再存一样`、`存档里的掉落物`。

### 变异检查和自查

- 旧版本照样放行（`fe99c7a59`）：`单人不打开旧格式`、`专用服务器不打开旧格式`、`没写版本号`、`不拿备份充数` 失败。
- 没写成的下次不再写（`b9bfa661c`）：`一个维度的文件写不了` 失败。
- 只剩一半的存档不拿对得上的备份（`69a8852bd`）：`只写了维度的文件`、`half_saved_level_keeps_matching_backup` 失败。
- `level.json` 没写成照样写 `world.json`（`d6d39473f`）：`world_json_waits_for_level_json` 失败。
- 每一处都只有守着它的测试失败，别的都过；没去掉东西的那一份（`1b10adb93`）CI 两个任务全绿。
- 自查（1.5）发现：主世界的 `level.json` 整个不见时，世界照样打开，生物和箱子里的东西没了却没有提示。照旧打开，加一条警告，单元测试 `missing_level_json_warns`。

### 直接读写存档文件的测试（1.1 的清单）

- `crates/client/src/scenario_block_behavior.rs`
- `crates/client/src/scenario_block_entity.rs`
- `crates/client/src/scenario_commands_terrain_save.rs`
- `crates/client/src/scenario_content_registry.rs`
- `crates/client/src/scenario_earth_mod.rs`
- `crates/client/src/scenario_entity_types.rs`
- `crates/client/src/scenario_game_authority.rs`
- `crates/client/src/scenario_game_authority_save.rs`
- `crates/client/src/scenario_mcwfurnitures.rs`
- `crates/client/src/scenario_mod_attachments.rs`
- `crates/client/src/scenario_mod_block_entity.rs`
- `crates/client/src/scenario_mod_effects.rs`
- `crates/client/src/scenario_mod_entity_ai.rs`
- `crates/client/src/scenario_mod_entity_brain.rs`
- `crates/client/src/scenario_mod_events.rs`
- `crates/client/src/scenario_mod_fluids.rs`
- `crates/client/src/scenario_mod_poi.rs`
- `crates/client/src/scenario_mod_worldgen_save.rs`
- `crates/client/src/scenario_net_maps.rs`
- `crates/client/src/scenario_player_data.rs`
- `crates/client/src/scenario_vanilla_extra.rs`
- `crates/client/src/scenario_vanilla_features.rs`
- `crates/client/src/scenario_vanilla_spawn.rs`
- `crates/client/src/scenario_world_generator.rs`
- `crates/client/src/scenario_world_rules.rs`
- `crates/server/tests/scenario/dedicated_world.rs`
- `crates/server/tests/scenario/integrated_server/village_paused.rs`
- `crates/server/tests/scenario/main.rs`
- `mods/vanilla_extra/tests/scenario/banner_maps.rs`
- `mods/vanilla_extra/tests/scenario/banners.rs`
- `tools/模组接口/新世界存档检查.py`
- `crates/server/tests/scenario/level_storage.rs`

## 第 2 组

### 场景先失败

- 第一版场景 14 个，对着空的 `stems` 全部失败，原因都是没有实现。
- 源码对照以后设计改成存没合过的名单（`53828c80a`），场景跟着改成 18 个，对着照旧设计写的实现跑：11 个通过，7 个失败，都是因为旧的行为（`预设带的维度`、`数据包拿掉了`、`盖掉主世界的数据包拿掉了`、`这次建不出来的还记着`、`噪声设置不对的维度`、`带条件的维度文件`、`盖掉过的超平坦层还在`）。
- 换掉的断言是照旧设计写的：「数据包拿掉以后维度还在」「旧世界被数据包盖掉以后高度不变」。这几条没进过 main。`同一个id以数据包的为准` 当时漏改，实现写完才失败：前提靠的是"数据包加的维度会记进存档"，改成由预设带进存档，末尾的断言从"存档换成数据包的"改成"存档记的还是自己的"，和改过的规格一致。没有数据包盖掉时存档的高度优先，仍有 `旧世界的主世界高度不变` 守着。

### 源码对照（只读子代理，26.3 和 NeoForge）

采纳：

1. 存档的维度名单是和数据包合起来以前的（`WorldGenSettings.of` 在 26.3 没有人调用，前提写错了）。设计、规格先改，再改代码。
2. 数据包盖掉的主世界整个照数据包的，旧世界也是；维度类型的天空光、顶、坐标比例以前丢了。
3. 噪声设置直接写在里面、生物群系来源不是主世界的，以前悄悄换成主世界的地形，现在算建不出来。
4. `minecraft:noise` 缺 `settings`、`biome_source`，`minecraft:flat` 缺 `settings.layers`，算写错。
5. 带 `neoforge:conditions` 的维度文件跳过，写日志。
6. 同一个维度写了两次：预设里的报错，存档里的跳过后一个。
7. Windows 的设备名不能当目录名。
8. 没有官方 jar 时开一次，不把读不出来的维度从名单里丢掉。

不改，记在 `debt.md`：数据包的 `filter` 和 overlays；没用到的坏 `dimension_type` 文件不报错；数据包总是盖掉官方 jar；`check_new` 不看数据包；存档里主世界的生成器没装时，就算数据包盖掉了主世界也打不开；超平坦的层比世界高时算建不出来；层里有不认识的方块时跳过这个维度，不拒绝打开世界；改矮了的世界里，高度以外的方块实体照样放回去。

## 第 3 组

自查范围 `fdf99eba9..31b7c268b`、合并和修正。场景在 game、sim 的 `tests/scenario/level_set.rs`，注释逐条标明，没有删除旧断言。共用字段对换、嵌套、恐慌恢复、蜂巢和怪物的强制加载也有测试。无新增 unsafe、图形资源和外部输入解析。世界按登记次序走，不靠散列表次序；空列表不分配。多世界换座有临时替身和线性查找，天气判断改用驻留名，不每刻分配。合村民时先填地面物品，再选择无人或有人走刻；两处新地图测试换存档路径。

只读源码对照（26.3 MinecraftServer.tickChildren、ServerLevel.tick / tickTime / advanceWeatherCycle、Level.canHaveWeather）：

- F1 采纳，已登记的世界走刻或换回找不到仓库时报告维度名，展开时不二次恐慌。主动查询不存在的维度仍返回 None。
- F2 采纳冻结时有票清零。原有生物先于计划刻的顺序不在本组改，票在计划刻中途变化下一刻才反映；不照搬有符号计数溢出。
- F3 保留 D3 约定：方块加载器使世界保持活动，只有 /forceload 让没人的区块走生物和蜂巢。现有模拟距离、旁观者计数和加载票分类不在本组重做。
- F4 采纳，无人时限制抛射物、虚空伤害和和平难度清除的范围。
- F5 不改，原有天气模型没有独立的强制晴天计时器。时钟、睡觉、实体和计划刻的先后、方块与流体共用限额、天气广播等原有差异留后续。
- F6 采纳，读档和开新维度按天气资格和共享标志初始化本地强度。旧的浮点阈值不改。
- 修正 `7ecd47330`。四个走刻复现先失败，修好后通过；两个天气复现先失败，修好后同树 CI 53130289498 两项通过。性能见 bench.md。

## 第四组：开关、读写和电脑

- 4.1 先跑场景，服务端 27 通过、10 失败，失败点是没有把次世界开起来（target/levels-red4.log）。电脑过时的场景先通过，原实现已经在空世界检查过时；等待队列和卸载另补单元测试。

- 接通以后同一批服务端 37 个和电脑场景都通过。server、jvmbridge、cc_system_devices 合计 918 个通过，原有 3 个忽略不动（target/levels-crates4.log）。
- 自查：各维度沿用第 1 组的代数、备份和失败重写。只对开着的世界取快照，先交写线程再发保存事件，收尾等线程退出再逐个卸载。移除数据包不会动那个目录；命令按存档里的名字、区间找实体，数量不符或代数不符不恢复标签，不按盘上给的长度分配，见 missing_dimension_leaves_a_gap_in_entity_indices。断电、区域写失败、文件损坏和重新放回数据包的场景通过。没新增 unsafe 或绘制资源；次世界光照中心排序，区块变化不送画面，生成仍在后台。没有放宽测试。

## 第五组：划出来的区块

- 空接口先跑，服务端在 −64 层读到基岩，世界测试先发现对照组用了厚平地。换成原版超平坦预设（没有改断言），区外草方块通过，区内读到基岩、视野加载、生成记录三条各自失败。见 target/levels-red5.log 和 levels-red5-flat.log。
- 自查：划区随仓库，不写盘。强制加载只套用改动，预览同样跳过生成；拿掉加载票立即卸，按空气做底可以改回去。客户端不知道划区，不能按种子补地形，沿用发整列的路径。矩形比较用整数，不枚举整片，不加线程、锁、unsafe 或绘制资源。服务端存了再开逐格对照，world 和 server 共 815 个通过（target/levels-crates5.log），未改弱断言。

## 第一次统一审查（1764d7c3e 到 5693771ad）

功能、稳定性能各一位独立审查。两份意见共 18 条。合入 b26b71f83（d971d2ad1，保留骑乘、酿造附魔、熔岩锅和世界休眠判断，两边场景都留）；工作区检查和 CI 53144884646 两项通过。324149207 增补复现，修复前实测九项失败。以下均采纳，S2 依规划决定分期。

- F1、F3、S11：真实仓库恢复强制加载晚两刻、首次事件改方块丢失、按哈希顺序派发。83b8ada14 在模拟前按坐标收齐后台生成结果，未加载列的改动也存进区域。以掉落物年龄、重进后金块复现。
- F2、S3、S8：83ee77694 拒绝与主世界及其他维度元数据、备份、临时文件、区域目录冲突的路径；准备期间复用原版包，避免反复索引。
- F4：6e7b553a7 超平坦世界不补旧生成标记，划区同时清掉范围内已有标记。第二次关闭后也查生成文件；83b8ada14 加负坐标跨区测试。
- F5、S5：83b8ada14 仅算光时补邻列，强制列只算自身，邻列换入换出使旧任务作废。孤列和区外紧邻列都核对火把亮度和加载数。
- F6、F7：324149207 恢复独立版本断言，补 mod-menus、mod-worldgen 规格差异；通过 mod_data 加载真正的压缩包。
- S1：d60ccd623 保留高度外的方块实体，不注册到当前高度的计时器；移除包后检查炉内物品。
- S2：c8221c858 全部维度元数据先暂存，次维度暂存失败时不发布玩家数据，复现转存钻石。依规划会话 01-01 22:37 决定 A 保留 D7 单文件备份和区域写入约定，跨文件崩溃事务见 debt.md，合并交接需注明。
- S4、S6、S7：cfefd6ccd 核实前段实体计数，歧义时不套用命令状态；拒绝耗尽的存档序号，过滤越界强制加载坐标。
- S9：dd95b7cd7 次维度不重复压缩共享地图。S10：5ef638312 清理命令状态时一次遍历暂存世界实体，避免逐个查掉落物。
- 范围外：原有存档骑乘索引 on 为 4294967295 时 i + 1 可能溢出，1764d7c3e 已有，另报。

## 第二次统一审查（b26b71f83 到 883a6379e）

两份独立审查。第一轮修正代码 83b8ada14 的 CI 53151169155 两项通过。第二轮复现 3d7514cf0，以下意见均采纳。

- F1、F2：21047657c 只交换进度监听掩码，出生事件等留在原维度；Java 世界对象分开前，主世界以外不派 Java 的世界刻，Rust 事件照发。
- F3、F6、S1、S3、S9：0d80e7e58 未加载列可读回已经写过的格子，写入和清除都使相邻强制列重算光照；追踪地物的维度即使尚未生成也写空记录。跨刻替换、清除和边界荧石增删分别验证。
- F4、F5：bc3e99f01 主世界在确定覆盖后的生成器以后再决定是否补旧生成记录。超平坦层列表按工厂同一份解析逻辑先检查结构，超高、方块不认识仍在生成阶段处理。
- F7：3d7514cf0 在同一个模组归档里同时写能生成的超平坦维度和不支持的下界噪声维度，核对警告。
- S2、S10：21047657c 临时高度外蜂巢和到期计划刻保留，未加载掉落物不参与合并双方。扩展炉子回归，核对蜂巢住客和按钮恢复。
- S4、S5、S6：bc3e99f01 按保留下来的生物重排维度内的骑乘、拴绳索引，越界丢弃；此处也消除了上轮范围外的加一溢出。先查整张分段表主世界在首位且不重名；取走脏记录前拒绝写出读不回的最大序号。0d80e7e58、d9ed997ee 补边界和模组生物缺失测试。
- S7、S8、S11：0d80e7e58 在加载事件划区后预备强制列，地形、光照按各自上限分批，完成后才进模拟；未加载邻列不建光照记录，离开就移除。新票需要当刻等待对应批次，稳定后不重算。
- 合入 f264ac1e7（1293ccd56）：冻结时既重置休眠计数又同步蜂巢；次维度存盘前也同步，沿用主线五只蜜蜂的断言，按维度数据往返。单人预检发现列表长提示裁掉了新建建议，d9ed997ee 缩短文字。

## 第三次统一审查（f264ac1e7 到 31b56322e）

功能和稳定性能独立核对。上轮修复前 CI 53155144171 复现分段串号、未加载编辑、坏层列表和蜂巢丢失，繁殖测试因另装测试模组撞到冻结注册表，379514ff0 改用本文件的临时包。53156894273 编译附魔场景时发现两处旧入口，5aac95b2c 从主世界维度恢复，断言不变。回归见 379514ff0、cb5c8c4d7。

- F1、S1 采纳：d23619466 主世界有临时生成器覆盖时不按临时底图删除编辑；51ba9ba2c 暂停高度外的移动活塞和展示框支撑检查。覆盖仍然生效和移除后两次读回熔炉，并检查钻石块继续推出、展示框物品保留。
- F2、S2、F3 采纳：51ba9ba2c 只把已加载的物品交给生物，未加载物品不判烧毁；未加载的次维度写空气不能因未知格子被当作空气而略过。实测用例含跨列拾取、岩浆、原生石头清除后重开。
- F4、F6 采纳：d23619466、df2ad4559 按维度决定是否播天空光、处理回退亮度和阳光探测器。远处划区的强制列在没有玩家窗口时也独立派发，边界外普通邻列没到时先补空，到达后作废旧结果。分别断言天空光为零、方块光保留、无玩家中心时边界火把邻格亮度 13。
- F5、S3、S4 采纳：cb5c8c4d7 在决定能否生成之前检查噪声声明结构；先确定最高优先级的类型文件，读失败不能用低优先级代替；丢弃加上共用时间会溢出的计划刻并警告。
- O1、P1 记进 debt.md。划区事件接口留给消费模组，排序复用暂无性能退步证据，第三轮不另加分支。
- 范围外：f264ac1e7 已有损坏区域文件中极端列坐标乘 16 溢出的风险（已报留言板）。833cffb8c 合入主线 14922aa8a 无冲突。

## 第四次统一审查（14922aa8a 到 320747a55，暂停）

第三轮后 CI 53160670478：release 通过，测试有四处准备错误。320747a55 改在存盘数据设共用时间、用已注册的岩浆代替未注册的荧石作十五级光源（邻格仍要求 14）、改查主世界 level.json 里的附魔名。全量结果另记。第三轮记录所说的边界荧石指该光源。

两份独立静态审查都要求再改实现。核对实现后，以下风险足以阻止合并。按 docs/review-and-testing.md 第 186 行停止返工，已向规划会话报请决定。下面不是已运行的复现。

- F2、S1 采纳：客户端光照窗口 256 格。最低 −64、高度 128、玩家 −60 时窗口范围上下限颠倒，可能直接触发 clamp 恐慌。核对 client/src/main.rs 的 move_light_window。
- F1、S2 采纳：keep_base_edits 只在主世界设置，次维度临时覆盖地形也有熔炉熄火后丢失容器或内容的风险。
- F3、S3 采纳：最低高度升到 16 后虚空线是 −48，原来在 −60 的展示架和掉落物会被移除，玩家也受伤。待决定保留受影响实体并安置玩家，或拒绝这类切换。
- F4、F5、S4、S5 采纳：未加载的次维度碰撞和漏斗仍有入口。利刃铁丝、机器输入和同批收取、漏斗碰到邻列掉落物都要核对；写回须保留索引。
- F6、S6、S7 采纳：固定生物群系源还缺 biome 校验，多噪声缺 preset 或 biomes 校验；展示框极端坐标减方向向量和蜂巢住客计时器加一都可能溢出。
- 可选项留后续：无天空光维度原始光照列在已算区段以上仍给 OPEN；次维度每刻构造临时座位的分配没有实测退步。范围外旧问题：commands/mod.rs 恢复定时命令的 now + left 溢出。前述跨文件事务边界不变。
- 场景映射 57 个，移除 5 个旧场景，未见削弱断言。审查报告在本工作树 target/cx-unified4-functional.md 和 target/cx-unified4-stability-performance.md。

### 暂停时已启动的验证结果（2027-01-02）

- 320747a55 的 CI 53165161107：test、release 都通过。此后只改审查记录。
- 本机 02:11 结束的定向回归，game 场景 28、server 单元 5 和场景 52、world 单元 1 和场景 8，合计 94 通过、0 失败。不是本机文件全量测试。日志 target/levels-r3-green.log。
- 83b8ada14 的预检：单人 13+5 张，专服 13+3 张。重开箱子仍有 5 个圆石，存档两维度分开；旧档未动，列表提示被截断，后续已改短。正式验收仍要用最终版本重拍，补夜间开箱并让聊天淡出再看走路。
- 规划会话 01:38 确认暂停，待用户决定是否允许第五轮、F3/S3 是否照 26.3 处理，未继续改实现。

### 第四轮处理（2027-01-02，规划会话代用户决定 A）

- 允许限定范围返工一次。回归测试 8b76fa3f9，合入主分支 ebe5f2bb3 的提交为 79e10783e，无冲突。
- F1、S2 采纳（bbcc43f2a）。次维度的定义可能来自随时更换的数据包，存档保留与当次地形相同的显式改动。洞穴熔炉在覆盖期间重开和撤包后重开都要有原来三个铁锭。
- F2、S1 采纳（5618e5338）。高度不超过光照窗口时直接从世界底部开始，覆盖最低高度 −64、0 和 16。
- F3、S3 采纳复现，按决定不改模拟。26.3 的 Entity.checkBelowWorld 在最低高度减 64 以下丢弃实体，玩家受虚空伤害。场景检查抬高底部后盔甲架及装备、掉落物消失，生存玩家原地受 4 点伤害，撤包后也不复原。
- F4、F5、S4、S5 采纳（657238a18）。碰撞看生物和掉落物中心所在列，也看机器与刺网所在格；机器同批收取排除未加载列。漏斗快照保留下标，写回跳过未加载掉落物。对照检查有票的牛和漏斗，重加票后检查钻石和铁锭。
- S6、S7 采纳（af7c8df0b、a9963d28a）。展示框支撑点用检查减法，读取蜂巢住客计时时按原版整数上限截断，递增防溢出。
- F6 采纳（45bf6adba）。检查 fixed 的 biome 和 multi_noise 的 preset 或 biomes；对写对但不支持的来源仍警告并跳过。
- O1 按决定采纳（076a33f9f）。原始光照列保存有无天空光。对照读取熔岩旁的方块光和计算范围以上的空气；改动前固定返回 OPEN 是这条分支的反例。临时玩家分配记入 debt.md。

### 第五轮（c09ab5572，2027-01-02）

- 从提案到 c09ab5572，排除已合入的 ebe5f2bb3。功能、稳定性能各一份独立只读审查，见本工作树 target/cx-unified5-functional.md 和 target/cx-unified5-stability-performance.md。57 个现行场景均有测试，5 个旧场景按批准的兼容性决定移除，is_flat 的发包仍是间接覆盖。
- 改动前的 CI 53205190579 在 8b76fa3f9 报出预期的十处失败，抬高底部的虚空场景直接通过。79e10783e 的 CI 53205958370 报合入的铁傀儡测试还用旧 WorldData 接口，7a5f252dc 改为从 overworld 读回生物，保留断言。
- 规划会话转达 07:2x 决定：只改会丢数据或影响正常游戏的问题，然后一次只核对修复。若仍需改实现就暂停。
- F1、稳定性 1 采纳（6a4bb2b77）。漏斗给原生熔炉放原料时熔炉可以始终不点燃。给要保存的方块实体补齐区域里的方块状态，首次取用时记住原生方块以备卸载。主世界、洞穴都验证带包重开和撤包重开。
- 稳定性 2 采纳（0a74cd2bf）。水流寻路和扩散不穿过未加载列，保留世界处理器的显式写入。两种加载状态都核对重开后的原生石头和已加载列里的流水。
- F2、稳定性 3 采纳（79a2dad0d）。爆炸跳过未加载的牛、展示框和盔甲架，保留身体下标，跨列用 TNT 和两组实体对照。
- F3 采纳（4979888b5）。配置阶段在已有 dimension_type 注册表按实际类型名带 has_skylight，专服、局域网都给，接收列按登录包的类型查找。缺整条记录时沿用默认主世界，存在的类型要求布尔值。规划会话更正为合并时取下一个协议次版本，54.0 留给 level-switch。
- F4 留后续（debt.md）。多噪声来源缺少气候参数分量属于坏数据加固。命令计划刻溢出、已加载冲压机缺模具时吞物品是既有问题，不在此次范围。

- 4979888b5 本机文件全量通过。CI 53211191477 新增回归全过，只有铁傀儡存盘场景失败。7a5f252dc 只改了恢复入口，world.json 序列化不含生物。1b497df50 改为和其余生物测试一致往返实际写出的 DimensionData，两个铁傀儡和所有预期字段不变。

## 第五轮核对和水流复核

9d883c6d1 的 CI 53216349151 两项通过。只读核对确认库存、爆炸、天光和铁傀儡的修复，发现唯一出口还没加载时水源会停流。08:32 暂停，用户批准单修这一处。7e208d5c2 本机石头场景通过，空气出口仍是空气。abfcc5159 按未加载的相邻列记下水源，加载时重新安排流体刻，保存时并入待执行刻。本机两个洞穴水流场景通过，包括连续运行和关服重开的空气出口。只读复核（gpt-6.2-sol，medium，9d883c6d1..abfcc5159）通过，无需再改实现。

## 客户端验收

4979888b5 发布版，默认独立线程单人和本地专服，超平坦加 rmc_test:cave。按 demo/levels-shots/level-set-check.md 逐张检查，共 36 张。

- set-sp、set-ds 各 01 至 08，每组间隔约 190 毫秒，草地上向前走，四肢交替、躯干朝前、头随身体，手中箱子有时被身体遮住，未见滑步、跳动或穿插。各 09 看手持箱子和快捷栏五个圆石，10 看草地上近处箱子的朝向和锁扣，11 看菜单首格五个圆石和空背包，12 看正常距离的箱子，13 退出前再开仍有五个。
- set-sp-again 01 至 04 重开后白天、夜里近看和开箱，首格均为五个。05、06 选中旧格式世界，原因完整，进入、编辑、重建不可用，原文件哈希不变，目录无新增文件。
- set-ds-again 01 至 04 重启后白天、夜里镜头偏向草地，未拍到打开的菜单。此前 83b8ada14 的预检拍到了重开菜单。本次核对重开后主世界存档，专服 (0,-60,2)、单人 (0,64,2) 的箱子各有五个圆石，洞穴均无箱子。
