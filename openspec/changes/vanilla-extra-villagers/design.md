# 设计

## Context

模组生物在 `Mobs::tick_each` 里一只一只地想，手里是 `&mut Mobs` 和只读的世界（`View`）。写方块都经过 `Edits::changed`，它手里是 `&mut Level`，碰不到 `Mobs`。生物的一刻之前，`Level::brief_mobs` 把规则、难度抄给 `Mobs`。引擎只有主世界一个维度。

照的 26.3 源码：`world/entity/ai/village/poi/`、`world/entity/ai/Brain.java`、`ai/behavior/{Behavior,OneShot,GateBehavior,RunOne,ShufflingList,TriggerGate,DoNothing,InteractWithDoor,MoveToTargetSink,LookAtTargetSink}.java`、`ai/memory/`、`ai/sensing/Sensor.java`、`ai/navigation/PathNavigation.java`、`level/pathfinder/WalkNodeEvaluator.java`、`server/level/{ServerLevel,SectionTracker}.java`、`world/entity/player/Player.java`（`openMenu`）。

## 目标和不做的

目标：后面的村民能逐个类照搬原版的行为。不做的见 proposal。

## Decisions

### D1 兴趣点放在 `Mobs` 里

`Mobs::poi: PoiManager`，和 `hives` 放在一起。原因：占位要当场生效，同一刻后面那只村民就不能再占；生物是一只一只算的，不用加锁。

写方块时 `Edits::put`（活塞、`/clone`、严格模式的命令、`/place` 不通知邻居，但都走它）比较新旧状态的兴趣点类型，不同才往 `Level::poi_changes` 推一条，下一次 `brief_mobs` 时按先后应用。原版一般当场生效（`updatePOIOnBlockStateChange` 里的 `execute` 在服务端线程上直接跑），这里最多晚一刻。没有登记类型时这一步只是一次空表判断。

不选放进 `Level`：生物想的时候拿不到 `&mut Level`，占位只能推迟，会有两只占到同一格。

### D2 类型和查表

`Registrar::poi_type(path, PoiType)`，照 NeoForge `DeferredRegister<PoiType>`；`PoiType::new(max_tickets, valid_range)` 后面接 `.block(名字)` 或 `.block_state(名字, 属性)`。方块写名字，全部模组注册完才查，可以是别的模组的；没有这个方块时启动失败。`build` 时建"方块状态 → 类型"的表查重，一个状态属于两种类型时启动失败，报错带两个名字。

类型标签（`#minecraft:village`、`#minecraft:acquirable_job_site`）的原版成员用 `locate poi` 已有的那张表（`commands/cmd/terrain.rs` 的 `POI_TAGS`，有测试和官方 jar 核对），搬到 `mob/poi.rs` 两边共用；模组 jar 的 `tags/point_of_interest_type` 加在后面，读法和别的标签一样；代码里也能用 `.tag(名字)` 给自己的类型加。

### D3 什么时候有记录

- 方块变了：D1。
- 区块进入生物的范围（`Mobs::populate`，和天然蜂巢同一处；走远了再回来算重新进入）：用 `View::blocks_in` 找登记过的状态，它先看调色板，有才逐格看（`checkConsistencyWithBlocks`、`mayHavePoi`）。和存档里的记录对一遍：还在的留着占位数，没了的去掉，多出来的加上。

和原版不同：原版只在区段标了无效时才重对，这里每次载入都对一遍。引擎的世界生成不经过 `Edits`，不对就会漏。结果只会更准。

### D4 查询的先后

原版 `getInRange` 按区块（`ChunkPos.rangeClosed`）、区段从低到高给，同一区段里是哈希表的顺序，不固定。这里区块和区段的先后照原版，同一区段里按位置排，结果固定。距离用格子中心对格子中心（`distSqr`）。

### D5 离村庄几个区段

`sections_to_village`：最近的、有"属于 `#minecraft:village` 而且被占了"的记录的区段，按 26 个方向数，最多数到 5，再远是 7；`is_village` 是不超过 1。`MAX_VILLAGE_DISTANCE` 是 6，但原版的 `DistanceTracker` 一共 7 级，没有记录的 7 夹成 6，所以算出来是 6 的从来不写；6 只会留在中心没了以后、原来在 5 以内的区段上，重新进世界就没了。照搬。原版用增量的 `SectionTracker`；这里在占位变化时把那一圈（11×11×11）重算进一张表，查的时候只查表。

### D6 `Brain`

新文件夹 `crates/sim/src/mob/brain_ai/`（`brain.rs` 已经是原有动物的）。

- `MemoryModuleType<T>` 是带类型的键，值存成 `Box<dyn Any + Send + Sync>`，每条带可选的剩余刻数。能存档的类型登记时给读写函数。
- `Behavior` 接口：`required_memories`、`check_extra_start_conditions`、`start`、`can_still_use`、`tick`、`stop`、时长范围；`OneShot`、`GateBehavior`、`RunOne`、`TriggerGate`、`DoNothing` 照原版。
- `BehaviorBuilder` 的函数式写法不搬，写成一个闭包加一份记忆条件，判断的先后照原版。
- 生物引用存编号。单独记一只的，`Brain::tick` 一开始查一遍，不在世界里的清掉；死了还没消失的留着，和原版一样靠行为自己判断。列表里的由用的人查。
- `EntityClass::brain(BrainProvider)`：登记了的在 `custom_server_ai_step` 之前调 `Brain::tick`，先后照原版：过期的记忆、感应器、开始没在跑的、走正在跑的。`GoalSelector` 照样可以同时有。
- 行为要看、要改别的生物的记忆（村民互相看着走过去）：`GoalCtx::brain_of`、`brain_of_mut`。
- `Brain` 一直在生物身上（`Ext::mind`），走一刻时只把感应器和行为取下来，走完放回；行为拿着 `&mut GoalCtx`，用 `ctx.brain()`、`ctx.brain_mut()` 读写。第一刻之前就有人要写记忆的（`hurtServer`、`GoalSelector`），当场照登记的建好，存档里的记忆放回去。
- 跑的中途换了一个（`refreshBrain`）的：等调它的那个行为返回，取下来的旧行为全部停下，这一刻到此为止。原版旧的行为会把这一刻走完，做的事都落在新的 `Brain` 上；差的只是这一刻里剩下的几个行为。
- 时间用世界的游戏刻（`Level::time`，`brief_mobs` 抄给 `Mobs::game_time`）：`last_slept`、`last_worked_at_poi` 这些要存档，不能用生物自己的刻数。

### D7 作息

原版的作息是环境属性 `minecraft:gameplay/villager_activity`，值来自 `data/minecraft/timeline/villager_schedule.json`。这里启动时从官方 jar 读这个文件的两条轨道，`Schedule::named(id)` 给出某一刻的活动。`Brain::update_activity_from_schedule` 照原版每 20 刻最多看一次。没有官方 jar 时一直是 `idle`，写一条警告。

### D8 寻路

- `EntityClass::can_open_doors`、`required_path_length(n)`。能开门的把 `#minecraft:mob_interactable_doors` 里手能开的木门当成能走，过门那一格不许斜着走（`WALKABLE_DOOR`）。
- 一次最多展开的格子数照原版：`max(跟随范围, required_path_length) × 16`，村民是 768。只对登记了 `Brain` 的生物这样算，别的照旧 220。
- 每刻全部生物的总数原来是 600。带 `Brain` 的另有一份，4096；用完了这一刻找不成，下一刻再找。原版没有这个上限，这是有意的差别，免得一百个村民同一刻找床时卡住。
- `GoalCtx::create_path(to, reach)`、`create_path_any(targets, reach)` 返回 `NavPath`：路点、目标、够不够得着；`move_along(path, speed)`。多个目标一次找，先到哪个算哪个。
- 哪里走得、加多少代价照 `PathType`（`path.rs` 的 `walk_cell`、`malus`），只给 `Finder::search` 用；引擎原来的 `find` 不变。
- `PathNavigation` 的状态在 `Ext::nav`（`Nav`）：走不走得动照 `doStuckDetection`，引擎原来按撞墙次数算的那个对走着 `NavPath` 的不起作用。路点由 `Mobs` 移动那一步去数，和别的生物一样。
- 路上的方块变了重新找路（`shouldRecomputePath`、`recomputePath`）：有带 `Brain` 的生物在走时（`Level::watch_shapes`），`Edits::put` 把碰撞箱变了的格子记下，下一刻开始时交给它们。没有这种生物时只多一次判断。停着、冻住的（没有玩家、走远了）收不到，再走起来直接重新找。

### D9 对着生物的菜单

- `sim::uses::Menu` 加 `Entity(u32, MenuKey)`；`pos()` 对它返回 `HERE`，用到位置的地方逐个看过。
- `Used` 加 `Open(MenuKey)`，`Interaction::open_menu(key)` 设它。
- 格子的东西不在方块实体里：`EntityMenu` 接口，`EntityClass::menu(key, fn() -> Box<dyn EntityMenu>)`，放得进什么（`may_place`）、结果怎么算（`result`）、拿走结果时扣什么（`take`）、收到按钮怎么办（`button`）、标题、多发给客户端的数据（`extra() -> Vec<u8>`，变了才发，消息 `rmc:menu_extra`；它走模组消息的通道，和打开界面的包谁先到不一定，客户端把先到的留一份，等那个编号的容器打开）。商人菜单的报价走最后这条。格子有哪些仍由 `MenuType` 说，多了 `SlotAt::Input(k)`（原料格，关掉时还给玩家）和 `SlotAt::Result`。
- 规则算的时候碰不到生物：要改生物的（扣库存、加经验）在 `commit(&mut EntityMenuCtx)` 里做，一次动作以后调一次；`closed` 在关掉时调。规则只在权威一侧有，界面手里的那份没有，结果照同步来的。
- 还能不能开着：生物活着、`EntityMenu::still_valid` 说行、离玩家不超过交互距离加 4（`isWithinEntityInteractionRange(entity, 4.0)`）。
- 同步：`write_menu` 多一种，写生物的网络编号。客户端照菜单类型打开登记的界面。
- 按钮：用原版那种 `ServerboundContainerButtonClick`（引擎里是 `Action::ContainerButtonClick`），认容器编号，只办开着的那个菜单，不加新消息。画界面的 `MenuPainter::mouse_clicked` 返回 `MenuClick::Button(n)` 就发它；`see_entity` 每帧给它看多发的数据和原料格。

### D10 存档

世界的 json 加 `poi`：每条是位置、类型全名、剩余占位数（`free_tickets`），没有记录时不写。生物加 `Brain`，写法照原版 `{"memories": {"minecraft:home": {"value": …, "ttl": …}}}`，位置带 `dimension: "minecraft:overworld"`。认不得的类型、记忆写一条警告后跳过，不丢别的。

## Risks

- `Menu` 是到处 `match` 的枚举，加一种要改很多处：编译器会指出漏的，另外 grep `menu.pos()`。
- 每刻的开销：没登记时 `bench_hooks` 要在线内；登记了的由下一个变更量 20 个和 100 个村民。
