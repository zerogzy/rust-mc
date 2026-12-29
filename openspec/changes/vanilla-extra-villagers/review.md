# 审查记录

## 场景对照

规格的 64 个场景各有一个同名的测试，函数上的注释写着「能力 / 需求 / 场景名」。

| 能力 / 需求 | 场景 | 测试文件 |
|---|---|---|
| mod-poi / 登记兴趣点类型 | 同名登记两次、没有的方块、一个状态两种类型、位数太多 | `sim` 的 `mod_poi.rs` |
| mod-poi / 记录跟着方块走 | 放下和挖掉、换状态不丢占位、世界里本来就有的、被活塞推走 | `sim` 的 `mod_poi.rs` |
| mod-poi / 占位和放开 | 只有一个位的、多放开一次 | `sim` 的 `mod_poi.rs` |
| mod-poi / 按范围查 | 范围的边上、由近到远 | `sim` 的 `mod_poi.rs` |
| mod-poi / 离村庄多远 | 占了才算、放开就不算了 | `sim` 的 `mod_poi.rs` |
| mod-poi / 随世界存档 | 占位存了再读、存档时方块已经不在、旧存档、认不得的类型 | `client` 的 `scenario_mod_poi.rs` |
| mod-poi / 随世界存档 | 位置坏了 | `sim` 的 `mod_poi.rs` |
| mod-entity-ai / 会开门的寻路 | 穿过关着的木门、铁门过不去、不会开门的、后面还有同伴、找得够远 | `sim` 的 `mod_entity_ai_doors.rs` |
| mod-entity-ai / 有 Brain 的生物哪里走得 | 不走上铁轨、绕开仙人掌、小的钻矮洞 | `sim` 的 `mod_entity_ai_doors.rs` |
| mod-entity-brain / 记忆 | 到时间忘掉、没登记的类型、空的列表、记着的生物没了、编号给了别人 | `sim` 的 `mod_entity_brain.rs` |
| mod-entity-brain / 感应器 | 按间隔更新、隐身的玩家、先挨打后摔伤 | `sim` 的 `mod_entity_brain.rs` |
| mod-entity-brain / 行为 | 记忆条件不满足、时长到了、前面的先改了记忆、跑到一半重新建 | `sim` 的 `mod_entity_brain.rs` |
| mod-entity-brain / 一组行为 | 只跑一个、全部试一遍、按权重、停下时清记忆 | `sim` 的 `mod_entity_brain.rs` |
| mod-entity-brain / 活动和作息 | 作息表、要求不满足 | `sim` 的 `mod_entity_brain_jar.rs`（读官方 jar，在本机那一半） |
| mod-entity-brain / 走向目标和看着目标 | 走到了、够不着、头转过去、走不动了、路上放了方块 | `sim` 的 `mod_entity_brain.rs` |
| mod-entity-brain / 随生物存档 | 存了再读、认不得的记忆、旧存档的生物 | `client` 的 `scenario_mod_entity_brain.rs` |
| mod-entity-brain / 随生物存档 | 第一刻之前写记忆、记着的位置坏了 | `sim` 的 `mod_entity_brain.rs` |
| mod-menus / 对着生物的菜单 | 右键打开、放原料出结果、专用服务器上的玩家、菜单的标题 | `client` 的 `scenario_entity_menu.rs` |
| mod-menus / 对着生物的菜单什么时候关 | 生物死了、走远了、换成别的界面 | `client` 的 `scenario_entity_menu.rs` |
| mod-menus / 菜单多发的数据和按钮 | 数据变了、没开着就按 | `client` 的 `scenario_entity_menu.rs` |

跑过的：CI 52618204296（`b75411fb1`，内容和 `485f2ea55` 只差 `brain_ai/mod.rs` 多导出的几个名字）release 编译和测试都过；读 jar 的两个在本机过。

## 第 1 组：兴趣点

### 必查项（开工前列）

- 存档兼容：`poi` 是新加的可省字段，旧存档没有它时按空读，区块进入生物范围时照方块补上。测试「旧存档」。
- 会不会崩：认不得的类型、没有注册的方块跳过并写日志，不 `unwrap` 存档里的内容。测试「认不得的类型」。
- 热路径：写方块多一次「旧状态、新状态各是哪种兴趣点」的查表，没有模组登记兴趣点时只多一次空判断；不分配、不加锁。提交后量 `bench_hooks`。
- 确定性：区块用哈希表存，对外的查询按位置或距离排好再给，不带出遍历顺序。
- `unsafe`、Vulkan：没有动。

### 提交前自查

- 规格的 16 个场景都有测试：`sim` 的 `mod_poi.rs` 12 个，`client` 的 `scenario_mod_poi.rs` 4 个（存档）。
- 已有测试只改了一行：`world_rules_table.rs` 的 `let lv` 改成 `let mut lv`（`brief_mobs` 现在要 `&mut`），断言没有动。

### 源码对照

只读子代理对照 `village/poi/` 五个类、`SectionTracker`、`SectionStorage`、`ServerLevel.updatePOIOnBlockStateChange`，看的是 `44b624e2d`。占位、范围、先后、换方块、距离 0 到 5、登记都一样；哈希表的遍历次序没有带出来。

采纳：

| 意见 | 处理 |
|---|---|
| `Edits::put` 不更新兴趣点：活塞、`/clone`、严格模式的命令、`/place` 都走它，村民会去找已经不在的工作站 | 比较搬进 `Edits::put`；加场景「被活塞推走」 |
| 隔 6 个区段的原版是 7，我们给 6；中心没了以后原版留下 6，我们回到 7。规格写错了 | 照原版改规格、设计、实现和两个测试的期望值 |
| 存档里的 y 坏了会在读档时崩 | 位置在世界外面的跳过；加场景「位置坏了」 |
| 没有 `getRandom`（村民躲藏要用） | 加 `PoiManager::random` |
| D1 说原版也推迟到这一刻以后，不对 | 改 D1 |

不改，和原版的差别没有影响或者设计里写明了：每次进范围都重对一遍；`release` 没有记录时返回 false（调用的地方都先问）；去掉不存在的记录不写日志；存档里的占位数收回到范围里；一条记录的格式坏了整份存档退回备份，和这个文件里别的字段一样；读档以后中心马上算数。

记进 `debt.md`：`/locate poi` 找不到模组登记的类型；`getInSquare`、`ensureLoadedAndValid` 只有下界传送门用；兴趣点只在进过生物范围的区块里有。

## 第 2、3 组：Brain、会开门的寻路

### 源码对照

只读子代理对照 `Brain`、`Behavior`、`GateBehavior`、`ShufflingList`、`Sensor` 和三个感应器、`MoveToTargetSink`、`LookAtTargetSink`、`InteractWithDoor`、`PathNavigation`、`WalkNodeEvaluator`、`Timeline`，看的是工作区里提交前的样子。没列出来的都一样。

采纳：

| 意见 | 处理 |
|---|---|
| 第一刻之前 `brain_mut()` 建出一个空的 `Brain`，存档里的记忆丢了 | `ensure_brain`：当场照登记的建；加场景「第一刻之前写记忆」 |
| 行为里重新建 `Brain`、全部停下时，正在跑的停不下来 | `Brain` 带编号，换了就停掉旧的；加场景「跑到一半重新建」 |
| 看不看得见只算了潜行，没有隐身、盔甲、戴着头 | `GoalCtx::visibility` 照 `getVisibilityPercent`；加场景「隐身的玩家」。原有生物用的 `targeting` 是同一个函数，一起变对 |
| 走不动的判断不是原版的 | `Nav::detect_stuck`；加场景「走不动了」 |
| 路上的方块变了不重新找路 | `recompute_path`；加场景「路上放了方块」 |
| 找路的代价：铁轨、火、岩浆块、水边、仙人掌旁边、蜂蜜，斜着往低处走 | `walk_cell`、`malus`；加需求「有 Brain 的生物哪里走得」和三个场景 |
| 小的按成体的身高找路 | `Search::tall` 按现在的碰撞箱；加场景「小的钻矮洞」 |
| 到没到、实体在哪一格多抬了 0.1 | 用向下取整的位置 |
| 先挨打后摔伤，`hurt_by_entity` 记成打他的 | 记下每次伤害是谁打的；加场景「先挨打后摔伤」 |
| 正在死的生物，看它、走向它的位置就查不到了 | `GoalCtx::present` |
| 找路的份额用完时，已经到了的也不清目标 | 先看到没到 |
| 认不得的记忆没有警告 | 每种写一条 |
| 目标的区块没加载时照样找 | 返回 None |
| 开着的门不许斜着进出 | 只有走到跟前再开的（`WALKABLE_DOOR`）不许 |

不改，记进 `debt.md`：开门关门推迟到这一刻的生物都走完；旁观和死了的玩家当作不在；身子宽过 1 格的在 `search` 里按 1 格算；营火、岩浆块当墙时的怪路不搬。

### CI 第二次跑出来的失败

| 失败 | 原因和处理 |
|---|---|
| 「路上放了方块」 | 实现的错：`brief_mobs` 每次先清掉上次交来的，一刻里交两次（测试里就是）头一次的就丢了。改成 `tick_all` 用完再清 |
| 「会变的全局量都在名单里」 | 实现的错：警告只说一次的另存了一份全局量，改用 `world::log::warn_once` |
| 「走不动了」 | 测试的错：每刻把往下的速度也清掉，生物不压着地、不算站在地上，原版这时也不看走没走动。只清横着的，断言没动 |
| 「先挨打后摔伤」 | 测试的前提错：`hurt_by` 还记着的时候清 `hurt_by_entity`，感应器又写回来。先等忘掉再清，断言没动 |
| 「绕开岩浆块」 | 底层没有岩浆块（内容取舍里定的），这个场景走不到。换成「绕开仙人掌」，守的是同一条需求里写了的旁边代价 8 |

## 第 4 组：对着生物的菜单

### 断言了旧形状的测试（开工前列）

`Menu`、`SlotAt` 只加新的一种，`write_menu` 的编号接着往后排，旧的都没变。断言它们的测试一处都不用改：`server` 的 `net_inventory.rs`（逐种写了再读、写坏的）、`client` 的 `scenario_net_inventory.rs`、`scenario_mod_menus.rs`、`scenario_mod_block_entity.rs`、`sim` 的 `mod_menus.rs`、`jvmbridge` 的 `scenario_compat_bridge_menus.rs`。

## 统一审查

### 第一轮（`39411130c`，两个只读子代理：功能、稳定和性能）

采纳的：

| 意见 | 处理 |
|---|---|
| 菜单的标题是纯文字时，客户端界面上不出现（发过来在 `title` 里，对着生物的只看 `label`） | `mod_menu_title` 两个都看；顺带发现标题在规则看到生物之前就问了，`entity_menu::open` 先 `refresh`；加场景「菜单的标题」 |
| 谁隐身了是 `game` 告诉生物的，这一段没有测试 | 加 `scenario_mod_entity_brain` 的「隐身效果管用」，两个玩家轮流隐身 |
| 玩家走了编号给下一个人，生物的记忆、`last_damage_by` 算到新的人头上 | `Mobs::forget` 把每只生物记着他的都忘掉；加场景「编号给了别人」 |
| 没有玩家、生物停着时，交来的 `shape_changes` 一直攒着 | 这一刻不走也清掉，叫世界先别记；单元测试 |
| 模组的命令换界面时，对着生物的菜单规则收不到 `closed`，原料留在格子里 | `Game::open_menu` 先关掉旧的；加场景「换成别的界面」 |
| 占位数大于 `i32::MAX` 时读档崩 | 登记时报错；加场景「位数太多」 |
| `Timed` 每刻都新建一份进入条件 | 装起来时问一次，存着 |
| 存档里记着的位置没查范围 | 和兴趣点用同一个检查；加场景「记着的位置坏了」 |
| `EntityMenu::button` 的编号是网络上来的、`may_place` 看到的是一个新的物品，注释没说 | 补注释 |
| 找路的 `far` 先换成小数再减，离原点远了不准 | 先减再换 |
| 文档和代码对不上：测试文件头、tasks 3.1 和 3.2 的场景数、design 里 `create_path` 的样子 | 改 |

不采纳的：

| 意见 | 理由 |
|---|---|
| 行为自己直接调 `create_path` 时不看份额 | 原版也不限；份额是 `MoveToTargetSink` 用的。注释里说明，村民的变更里量 20、100 只的耗时 |
| 方块换了类型、同一刻它的区块才进范围时，这一刻里占的位下一刻会丢 | 只有一刻的空档；丢了的，占着的村民下一次核对时自己会放弃重找，不会错占 |
| Shift 点、拖着分、数字键换这几种操作没有单独的测试 | 走的是所有菜单共用的代码，各自已有测试；村民交易界面的场景会再走一遍 |
| 结果格 Shift 点、背包只放得下一部分时，多的掉在脚边，原版是没了 | 和现有工作台的做法一样，东西不丢；村民的交易界面写进它自己的审查 |
| 给另一只还没走过一刻的生物写记忆会丢 | 引擎里 `Brain` 在第一刻才建；用到它的（村民生孩子）自己建好再写 |

修正以后 CI（运行 52627411834）：编译通过，测试只有「地图传送到远处」一个失败，它在 main 上也时好时坏（规划会话 12-29 21:40 的名单），和这次的改动无关。
