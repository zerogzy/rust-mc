# mod-registry 审查记录

按 `docs/review-and-testing.md`「审查循环」做。每个审查子代理同时做功能审查和稳定性能审查，意见按模块编号：W = world 注册表，S = sim 行为和附件，C = client 存档和 session，A = assets / modjar / audio，M = mods/mcwwindows。

## 第 1 轮

- 范围：`30bdad3..8565da2`（提案提交之后到 13.1 端到端脚本）。
- 五个审查子代理并行，只读。
- 判断时对照过的原文：26.3 `InteractionResult`（只有 `Success` 覆盖 `consumesAction`）、`ServerPlayerGameMode#useItemOn`、`NeighborUpdater.UPDATE_ORDER`（W E DOWN UP N S）、`Level.destroyBlock`（标志 3）、`FaceBakery.computeMaterialTransparency`、NeoForge 26.3 全部源码里没有读 `render_type` 的地方（只在 `tests/src/main/resources` 的 json 里出现），窗户 26.3 字节码 `ConnectedWindow.onPlace`（先 `setBlock(pos, s, 2)`，再清 `wasInteractedWith`）。

### world 注册表（W）

| 条 | 意见 | 采纳 | 理由 / 处理 | 提交 |
|---|---|---|---|---|
| W1 | 坏的标签文件（缺 `values`、条目不是字符串、id 不合法）丢掉整个标签，26.3 只丢那一个文件 | 采纳 | 整个文件先校验，不合格写警告、跳过这个文件（`replace` 也不生效）；条目按 `Identifier::parse` 补命名空间；加单元测试 | c6601a2 |
| W2 | 物品没有"老模块的不在 minecraft 命名空间"的保护测试 | 采纳 | 加物品版的测试 | 1d05140 |
| W3 | 不写命名空间的 `tag(id, "...")` 每次要拼 `minecraft:` 再查，热路径上多一次拷贝和哈希 | 采纳 | 建表时 `minecraft` 标签的路径也作为键 | d50e3ff |
| W4 | 模组初始化期间的临时注册表一直不释放 | 不采纳 | 模组初始化期间 `reg()` 返回的是指向临时表的 `&'static` 引用，模组代码可能留着它；之后释放临时表就要用 unsafe，安全地做不到。临时表只在装了模组时有一份，大小和正式表相当 | — |
| W5 | `Identifier::intern` 对已驻留的名字也分配 | 采纳 | 栈上拼名字查表，第一次见到才分配 | 1c3c4e8 |

### sim 行为和附件（S）

| 条 | 意见 | 采纳 | 理由 / 处理 | 提交 |
|---|---|---|---|---|
| S1 | `Fail` 被当成"已处理"，26.3 里 `Fail.consumesAction()` 是 false，方块返回 FAIL 后物品照样 `useOn`（必须改） | 采纳 | `consumes_action` 只认 `Success`、`Consume`；单元测试 `consumes_action_like_26_3` 原来断言的是错的行为，照 26.3 改正 | 43d1a80 |
| S2 | `on_place`（或 `affect_neighbors_after_removal`）改掉本格后，外层照样通知邻居、照样做形状更新；26.3 `Level.setBlock` 只在这一格还是新状态时通知（必须改） | 采纳 | 有模组方块参与时，本格已经不是新状态就不通知邻居、不做形状更新；加测试。连体窗的标记因此照 26.3：锤子用过后放下朝东的窗，相邻的窗不重算 | 25ced52、67e5ef1（测试） |
| S3 | 物品标签合并没照 `TagLoader`：缺必需条目只丢这个文件、`#引用` 的结果看 zip 里的文件顺序（必须改） | 采纳 | 改成和方块标签同样的做法（先合并原样写法，再按依赖展开），加单元测试 | 8365144（D9）、eec3b63 |
| S4 | `neighbor_changed` 按 E W UP DOWN S N 发，26.3 是 W E DOWN UP N S | 采纳 | 改顺序 | 25ced52 |
| S5 | `set_flags` 漏进同一调用栈里不相干的 `set`（形状更新拆掉方块时用的是去掉了 1 的标志位），26.3 `destroyBlock` 固定用 3 | 采纳 | `destroy_by` 里按 `UPDATE_ALL` 写 | f5f65a5 |
| S6 | 原版方块排的计划刻到点前那一格换成模组方块，会调到模组方块的 `tick` | 采纳 | 没有模组排刻记录、又不是读档带来的刻就不调 | a424eb2 |
| S7 | 装了模组方块以后每次改方块多查 6 个邻居，和 D6 "只多一次查表" 不一致 | 不采纳 | D6 那句说的是不装模组（`any()` 为假）时的开销，那时一次都不多查。装了模组方块时通知六个邻居是 26.3 `updateNeighborsAt` 的语义，要照做；性能验收线（specs/mod-loading）只管不装新模组的情况 | — |
| S8 | 附件序列化失败静默写 null；不存档的类型能标 `copy_on_death`；读档跳过不存档的类型不写警告 | 采纳 | 序列化失败写警告；`copy_on_death` 没有序列化时注册报错（NeoForge 照样抛）；读档跳过时写警告 | 80fe612 |
| S9 | 配方产出 `count` 不校验范围（26.3 是 1..=99）；modtest 的 `right_click` 取消时不执行命令，和 client 不一致 | 采纳 | 范围外按不支持的写法处理；`right_click` 取消时也执行命令 | c514c89、1d2dd2d |

### client 存档和 session（C）

| 条 | 意见 | 采纳 | 理由 / 处理 | 提交 |
|---|---|---|---|---|
| C1 | 游戏里旧存档再保存，没改过的区域文件仍是版本 2（必须改） | 采纳 | 读档时版本低于 3 的区域记为要重写；场景测试改走游戏里保存的那条路。c70850a 的提交说明里「引入」写成了 90f731f，查实是 2a7e0a6 | c70850a、56ab9f9（测试） |
| C2 | 比游戏新的 `world.json` 结构变了时被当成坏文件，改名 `.damaged` 去读旧备份（必须改） | 采纳 | 先只读版本，比游戏新就报错、不动文件；加测试 | 913bd18 |
| C3 | 搬运中方块的附件用全局事件总线，不用 `Config.hooks` | 采纳 | `restore` 带上事件总线；加单元测试 | aa6fb50 |
| C4 | `scenario_content_registry.rs` 的测试注释少了能力和需求两段 | 采纳 | 改注释 | 56ab9f9 |
| C5 | 「在世界里退出游戏」只测了 `session::close`；"卸载事件交出的命令不执行"没有测试 | 采纳 | 补卸载命令不执行的测试；退出路径在测试注释里写明依据（`exiting` 只调 `end_session`） | 890488c |
| C6 | design D8 写的保存顺序（先触发 `LevelSave` 再交后台线程）和代码不一致，代码的顺序才对 | 采纳 | 改 D8 | 6eddee6 |
| C7 | `--mods` 后面不跟值时一个模组都不装，也不报错 | 采纳 | 列表为空时报错 | f0ce819 |

### assets / modjar / audio（A）

| 条 | 意见 | 采纳 | 理由 / 处理 | 提交 |
|---|---|---|---|---|
| A1 | NeoForge 26.3 不读模型的 `render_type`，26.3 按每个面的贴图透明度分层；规格、实现、测试都依据了不存在的行为（必须改） | 交用户 | 核对属实。改要动规格的场景、改玩家看得见的画面，按 CLAUDE.md「设计变更」先问用户 | — |
| A2 | 没放 jar 时模组方块和物品什么都不画，不是缺失贴图的模型；测试绕开了真实路径（必须改） | 采纳 | 模组命名空间的方块没有方块状态文件、或不是 multipart 而没匹配到变体时用缺失模型（26.3 `createBlockStateToModelDispatch`），物品没有物品模型定义时同理；测试改走方块状态和物品定义那条路 | 20aafae |
| A3 | jar 里的贴图名带 `\|`、`#` 能让烘焙越界 panic；动画帧高大于图高也会越界（必须改） | 采纳 | 模组的贴图和模型引用按 `Identifier` 规则校验，不合法当找不到；坏的动画贴图当坏贴图 | a610102 |
| A4 | 按 zip 头声明的大小预分配内存 | 采纳 | 预分配和读取都设上限 | 54041d9 |
| A5 | 模组模型的贴图键引用不到、引用不存在的 `minecraft:` 贴图时不写警告 | 采纳 | 补警告：只看真正烘焙的模组模型，一个模型一条，同一引用只列一次 | 04974f2 |
| A6 | jar 里有 `assets/minecraft/` 时不写警告（D9 写了要写） | 采纳 | 补警告 | 6e4a830 |
| A7 | 模型父链有环时没照 26.3 丢弃 | 采纳 | 照 26.3 `ModelDiscovery.resolve`：父链成环或接到环上的模型换成缺失模型并写警告（26.3 对所有命名空间都这样做，原版模型本来不成环） | e568c9a |
| A8 | `sounds.json` 少了 26.3 的校验（缺 `name`、`volume`/`weight` 不大于 0） | 采纳 | 照 26.3 `SoundManager`：整个文件先解析，有一处不合格就整个文件不读，写一条警告 | 8a75d9a |

### mods/mcwwindows（M）

| 条 | 意见 | 采纳 | 理由 / 处理 | 提交 |
|---|---|---|---|---|
| M1 | D10 说马赛克玻璃的光束颜色在注册时记下，实际没记 | 采纳 | 改 D10：还没记，等做信标光束时一起加 | 3e8eb45 |
| M2 | 规格「锤子留下的全局标记」说只有朝北放下时邻居重算，代码里朝东放下也重算，建议把规格改成"不论朝向" | 不采纳 | 字节码里 `onPlace` 先 `setBlock(pos, s, 2)` 再清标记，标记为真时内层形状更新不重算邻居，外层因为本格已不是放置状态不通知，所以规格写的才是 26.3 的行为；代码的偏差是 S2，按 S2 改代码 | — |
| M3 | `classes.rs` 文件头写的类数和列出的对不上 | 采纳 | 写清数的是什么 | ffa7d43 |
