# Proposal

## Why

现在每加一个模组，都要改一圈中心文件：`Kind` 枚举、`KINDS` 表、sim 和 client 里 76 处 `match kind()`、`BlockEntity` / `Level` / `Edits` 的字段、`Registry::load`，还有 client 7000 行的 `main.rs`。原模组里的事件处理器没有地方接，就被改成了散落的字段，比如 `Edits.smelt`（瞬间熔炼）、`Edits.hat`（森罗草帽，原模组是 CropDropHandler），或者写死的钩子（InControl 的 7 处检查）。加功能越来越难，模组之间也搅在一起。

用户决定：废弃 `docs/总纲/计划.md` 里"一律做进游戏本体，不做成模组"的做法。以后的功能都做成模组，通过统一的开发接口接入；老模块一个变更迁一个，迁完删掉老写法。本变更是第一步：先有"模组"这个概念和事件总线，拿 InControl 当第一个模组来验证。

## What Changes

- 新增模组的定义：每个模组 crate 交出一个常量 `ModDef { id, deps, init }`。`id` 就是命名空间，规则照原版 `Identifier` 的命名空间；`minecraft` 留给原版。原版内容不算模组，是底层框架。
- 新增 `crates/modlist`：手写的模组列表，客户端和服务器共用这一份。启动时检查 id 格式、重复、依赖顺序。
- 新增 `crates/modapi`：模组唯一允许依赖的门面 crate，只重新导出模组能用的类型和函数。
- `sim` 新增事件总线：启动时建好以后冻结，由 `Level` 和 `Mobs` 持有。共 10 个事件：
  - 能取消或修改的（pre）：`BreakBlock`、`BlockDrops`、`PlaceBlock`、`LeftClickBlock`、`UseItemOn`、`UseItem`、`MobSpawn`、`MobDrops`；
  - 事后通知的（post）：`BlockBroken`、`PlayerTick`。
  处理器只能读世界；要做的事交成命令（`Cmd`），由 sim 或持有玩家数据的一方执行。
- 新增根目录 `mods/`，工作区成员加上 `mods/*`。InControl 从 `sim/src/control.rs` 和 `client/src/control.rs` 搬到 `mods/incontrol`，改成订阅事件。
- 玩家破坏方块的规则判断从 `client/src/interact.rs` 挪进 sim 的 `Edits::dig`。
- 放置事件改在方块真正放下时触发（`Edits::place`），和原模组用的 `BlockEvent.EntityPlaceEvent` 一致。**和改写前的行为不同**：以前手里拿着方块右键时，放置规则在最开头就判断，被拒绝时连方块自己的右键反应（比如开箱子）也一起被挡掉；改写后只挡放置本身。
- 刷怪蛋放生物从 client 挪进 sim 的新入口，自然生成和刷怪蛋都触发 `MobSpawn`，事件里带上生成原因。
- InControl 规则里的 `random` 改用跟世界走的确定性随机数，不再用全局随机数。世界时间、天气、生物数量改由事件上下文提供，删掉 `CLOCK`、`WEATHER`、`SEED`、`RULES` 这些全局变量。
- `Edits.smelt` 和 `Edits.hat` 删掉，改成 `BlockDrops` 的两个处理器。食物模组还没迁，这两个处理器暂时在 sim 里内部注册，等迁食物模组时再搬进 `mods/`。
- **BREAKING**（代码层面，不影响存档）：删掉 `sim::control` 模块和 `client::control` 模块；`Edits` 删掉 `smelt` / `hat` 两个字段；`Edits::dig` 改为接收玩家信息。`Level::new`、`Mobs::new` 不变，默认带一个空的事件总线，另外加设置事件总线的入口。
- 文档：`docs/总纲/计划.md` 删掉"一律做进本体"，「架构」里加一节"模组接口"（含后续路线）；`README.md` 的目录表加上 `mods\`、`crates\modapi`、`crates\modlist`。

不在本变更范围（后续变更）：注册表和命名空间化的方块/物品名、方块行为 trait、模组数据附件和存档、世界加载/保存事件（第二个变更）；客户端扩展点（第三个变更）；其余模组的迁移（之后每个变更一个）。

## Capabilities

### New Capabilities

- `mod-loading`：模组怎么定义、怎么列进游戏、启动时检查什么、按什么顺序初始化。
- `mod-events`：事件总线的语义（优先级、取消、修改、命令、递归深度、确定性），以及 10 个事件各在什么时候触发、能改什么。
- `incontrol-rules`：InControl 的 7 个规则文件（spawn、loot、breakevents、placeevents、leftclicks、rightclicks、effects）在事件总线上的行为。
- `kaleidoscope-drops`：森罗系列改掉落的两个效果：瞬间熔炼（挖矿掉落直接烧好）、戴草帽割草多掉作物。

### Modified Capabilities

（无：`openspec/specs/` 里还没有已定的规格。）

## Impact

- **代码**：
  - `sim`：新增 `hooks/`；改 `place.rs`（`Edits::dig` / `place` / `destroy` 触发事件，删 `smelt` / `hat`）、`uses.rs`、`level.rs`（`Level` 持有事件总线、生物数量快照）、`mob/mod.rs`（生成、掉落触发事件，新增刷怪蛋入口）；删除 `control.rs`。
  - `client`：改 `interact.rs`（去掉 InControl 的检查，改为触发左键、右键、使用事件并执行命令）、`camera.rs`（玩家每刻事件，去掉 `set_world`）、`main.rs`（启动时用 `modlist` 建事件总线），删除 `control.rs`。
  - 新增 `crates/modapi`、`crates/modlist`、`mods/incontrol`；根目录 `Cargo.toml` 的 `members` 加上 `mods/*`。
- **存档**：格式不变。
- **规则文件**：`rules/*.json` 的写法不变。
- **性能**：破坏、放置、生成、掉落、玩家每刻这些路径上多了事件触发。没人订阅时只有一次分支判断；要给改前改后的数字。
- **依赖**：不加新的第三方依赖。
