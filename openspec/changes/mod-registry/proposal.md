# Proposal

## Why

上一个变更（mod-event-bus）给模组搭了事件总线，但模组还是只能"听"，不能"加"：加不了方块和物品，存不了自己的数据，世界打开、保存、关闭时也收不到通知。方块和物品的名字是一张不分命名空间的大表，老模块的内容为了不撞名被改成了 `ie_crusher` 这样的名字，存档也写这种名字。用户定的最终目标是：MC 26.3 加 NeoForge 的模组 jar，放进 mods 文件夹就能用，中间架兼容桥。不先把名字换成原版和 NeoForge 的 `命名空间:路径`、把注册和冻结照 NeoForge 的规矩做，兼容桥就没有地方接。

本变更是模组接口的第二步：注册表和命名空间、方块行为、数据附件、世界事件，再加上兼容桥的第 1 层（资源和数据从模组 jar 里直接读），拿 Macaw 的窗户（`mcwwindows`）当试点验证。mod-event-bus 留下的"不装模组时自然生成慢约 3%"（`docs/待办.md` 第 5 节）也在本变更里先查清。

## What Changes

- **先查性能**：同一次开机里改前改后交替跑，各跑至少 3 次，查清不装模组时自然生成慢约 3% 的原因，能修就修，不修写明理由。
- **名字**：新增 `Identifier`（`命名空间:路径`），写法和解析照原版 26.3 的 `Identifier`；不写命名空间的当 `minecraft`。
- **注册表**：模组在初始化时通过 `Registrar` 注册方块、物品、方块物品、别名、数据附件类型，语义照 NeoForge 的 `DeferredRegister` / `RegisterEvent`。顺序是原版，再到还没迁的老模块，再按模组列表的顺序注册模组；注册完冻结。重复注册、冻结后再注册都报错。别名照 `Registry#addAlias`，能连着解析，冲突或成环时报错。
- **老模块的内容改名**：还没迁成模组的老模块（农夫乐事、沉浸工程、家具等）的方块和物品挂回原模组的 modid 和原路径，现在的裸名字登记成别名，代码里按旧名字查照样能查到。项目自己做的内容（10 种圆枝干）挂在 `rustmc` 命名空间下；为农夫琐事补的水瓶和半桶挂在 `farmers_dislikes` 下。
- **标签**按命名空间：原版标签是 `minecraft:xxx`，模组可以往原版标签里加东西，也可以用 `c:` 公共标签。
- **存档**写全名（方块 `minecraft:oak_log[axis=y]`，物品 `{"id":"minecraft:stone"}`），存档版本从 2 升到 3。**旧存档**（版本 2）照样能读：裸名字先当 `minecraft`，再按别名找到新名字。认不得的方块变成空气、物品丢掉，都写日志警告。**BREAKING**：新存档不能再用改动之前的程序打开（旧程序看到版本 3 会拒绝读，不会读坏）。
- **方块行为**：新增方块行为 trait，方法名照 26.3 的 `BlockBehaviour` / `Block`（`use_item_on`、`use_without_item`、`update_shape`、`neighbor_changed`、`on_place`、`affect_neighbors_after_removal`、`random_tick`、`tick`、`get_state_for_placement`、`set_placed_by`、`player_will_destroy`、`entity_inside`、`step_on`、`fall_on`、`attack`）。只有模组注册的方块走它；原版方块的写法不动。碰撞箱、轮廓、面剔除、要不要随机刻在注册时就定成数据，不在每帧每刻的路径上调 trait。
- **数据附件**：照 NeoForge 的 `AttachmentType`，模组可以把自己的数据挂在世界、玩家、方块实体上；第一次取时建默认值，可选随存档保存，读档时认不得的类型写日志后跳过。处理器改附件通过新的命令 `SetData`。
- **世界事件**：照 NeoForge 的 `LevelEvent` 加 `Load`、`Save`、`Unload` 三个事件。
- **模组资源（兼容桥第 1 层）**：游戏启动时扫 `run/mods/*.jar`，按 `META-INF/neoforge.mods.toml` 认出是哪个模组，由 Rust 直接从 jar 里读它的资源和数据：方块状态、模型、贴图（含 NeoForge 的 `render_type`）、物品模型定义、语言、声音、标签、合成配方、战利品表。没有 Rust 实现的 jar 只写日志警告，不加载（要等兼容桥第 2 层）。
- **试点模组 `mods/mcwwindows`**：照 Macaw 的窗户 26.3 NeoForge 版 2.4.3 的代码手工移植 346 个方块、351 个物品和它们的行为（开关窗、竖着连开、连体窗、百叶、护窗板、窗帘、女儿墙）。资源和数据运行时从 `run/mods/` 里用户放的原 jar 读，不进仓库。行为照 26.3 jar 实际的样子，包括它在 26.3 里失效的地方（关上的百叶窗不挡光、木窗不能当燃料、锤子换过样式后同种窗户都不再自动连接）。
- **测试手段**：`crates/modtest` 加上右键走完方块反应、推进若干刻、装注册表；新增测试模组验证附件和世界事件；新增一份版本 2 的旧存档样本；跑分加随机刻和"进世界"计时。
- **文档**：`docs/总纲/计划.md`「原则」加上模组 jar 兼容桥的那条例外（用户已同意的原文），「架构」第 10 节写进模组接口的后续路线；`README.md` 加上 `mods/mcwwindows` 和 `run/mods/`。

不在本变更范围：客户端扩展点（第三个变更）；兼容桥第 2 层，即在内嵌 JVM 里跑模组的 Java 代码（第四个变更）；老模块迁成模组（之后每个变更一个）；把原版方块改成走行为 trait；生物和区块上的附件；联机时的注册表同步。

## Capabilities

### New Capabilities

- `content-registry`：`Identifier` 的写法和解析，方块和物品怎么注册、按什么顺序、什么时候冻结，别名，命名空间化的标签，老模块内容的新名字，以及存档里怎么写名字、旧存档怎么读回来。
- `block-behavior`：模组方块的行为方法在什么时候被调用、返回什么，和事件的先后；碰撞箱、轮廓、面剔除、随机刻怎么在注册时定下来。
- `mod-attachments`：数据附件的类型、能挂在哪些地方、默认值、命令修改、随存档保存和读回。
- `mod-resources`：从 `run/mods/*.jar` 按命名空间读资源和数据，包括找 jar、认模组、模型和贴图、语言、声音、标签合并、合成配方、战利品表，以及 jar 缺了或版本不对时怎么办。
- `mcwwindows`：试点模组 Macaw 的窗户在游戏里的行为：各类窗户的放置、开关、连动、外形和掉落。

### Modified Capabilities

- `mod-loading`：初始化时除了订阅事件，还注册内容；初始化完以后注册表也冻结；游戏的模组列表加上 `mcwwindows`。
- `mod-events`：加上世界加载、保存、卸载三个事件；命令加上 `SetData`。

## Impact

- **代码**：
  - `world`：`blocks.rs` 的注册表改成先建后装（`Identifier`、别名、按命名空间的标签、老模块的名字对照表），新增方块行为的表。
  - `sim`：`hooks/` 的 `Registrar` 加上注册方法，新增世界事件和 `SetData` 命令；`level.rs` 的 `Kind` 加上模组方块，`BlockEntity`、`Level`、`Player` 加上附件；`place.rs`、`uses.rs`、`grow.rs`、`redstone.rs` 在派发处给模组方块调行为方法；新增数据附件模块。
  - `assets`：新增模组 jar 的资源管理（按命名空间读），模型和贴图的引用去掉写死的 `assets/minecraft/`；`audio` 能放模组 jar 里的声音。
  - `client`：`save.rs` 存档版本 3、写全名、读旧档、存附件；`main.rs` 启动顺序改成模组初始化、装注册表、读模组数据，再开资源线程，世界打开、保存、关闭时触发世界事件；`paths.rs` 加 `run/mods/`。
  - 新增 `mods/mcwwindows`；`crates/modlist` 加上它；`crates/modtest` 加测试手段和测试模组；`crates/bench_hooks` 加随机刻。
  - 新增 `tools/` 里从 `*_facts.json.gz` 生成老模块名字对照表的脚本，生成的数据文件放 `crates/world/data/`。
- **存档**：版本 2 升到 3，旧存档能读，新存档旧程序不能读（会拒绝，不会读坏）。`run/options.json` 里存的物品名（JEI 书签、快捷建造剪贴板）下次保存时换成全名，读旧的照样认得。
- **运行目录**：新增 `run/mods/`，用户把 `mcw-windows-2.4.3-mc26.3neoforge.jar` 放进去；不放时窗户方块照样注册、存档不丢，只是没有模型、名字、配方和掉落，日志写明缺哪个 jar。
- **性能**：不装模组时，挖方块、爆炸、自然生成、随机刻各自不比改前慢超过 2%；客户端平均帧时间不比改前慢超过 2%，1% 低帧不变差；启动到标题、进世界各不比改前慢超过 5%。装上窗户以后，启动到标题仍在 2 秒以内，进世界在 1 秒以内。
- **依赖**：不加新的第三方依赖。`neoforge.mods.toml` 只读 `[[mods]]` 下的 `modId` 和 `version`，手写一个小解析就够；读 jar 用工作区已有的 `zip`。
