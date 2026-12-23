# Design

## Context

动机见 proposal.md 的 Why。和做法有关的现状：

- **注册表**（`crates/world/src/blocks.rs`）：`static REG: LazyLock<Registry>`，第一次调 `reg()` 时 `load()` 一次建好：先读 `blocks.bin`（原版 1121 个方块、1131 个物品），再依次 `append` 老模块（branch、farm、furniture、food、backpack、tech、extra、guns、warborn），一共约 2490 个方块、3409 个物品。方块编号 `BlockId` 是 u32（物品从 `ITEM_BASE = 0x0080_0000` 起），不会不够。
  - 名字只有一个 `name: &'static str`：原版是不带命名空间的路径；老模块为了不撞名，有 31 个食物加了前缀（`cookery_tomato`）、5 个沉浸工程加了 `ie_`；两个模组都有的东西合成了一个（沉浸工程的铜粒并进原版 `copper_nugget`，`fried_egg`、`milk_bottle` 两个食物模组合一）。
  - 原 id 能从 `tools/` 的 `food_facts.json.gz`、`tech_facts.json.gz` 反查（食物 1042/1042，科技 593/595，剩下 2 个是项目自己克隆的 `cc_system_devices`）；其余老模块各自只来自一两个模组，路径就是原路径（战争重生把 `-` 换成了 `_`）。
  - 标签表 `tags: HashMap<&str, u16>`：原版标签不带命名空间，其他带，家具的被去掉了命名空间。
  - 按名字查：`Stack::named` 约 523 处、`default_of` 266 处、`.name() ==` 193 处、`id_of` 98 处；`parse` 支持 `name[k=v]`，查不到方块再查物品。InControl 读规则时把 `minecraft:` 去掉再查（`rules.rs:86/418/558`）。
  - 很多 `LazyLock` 依赖 `reg()`（`level.rs:91` 的 `KINDS`、`rules.rs:74` 的 `RULES` 等），`main.rs:6876` 的 `map::tool::run` 在模组初始化之前就会碰到 `reg()`。
- **存档**（`crates/client/src/save.rs`，`VERSION = 2`）：区域文件的方块名表写 `full_name`（`name[k=v]`），认不得的当空气；`world.json` 里物品的 `id` 是裸名字，认不得的丢掉（物品栏、盔甲、副手、饰品、掉落物、潜影盒、背包、末影箱、物品展示框、盔甲架、方块实体里的物品）。下落方块、活塞推动、搬运的方块也存名字。方块实体在 `world.json` 的 `level.blocks`（`Inside`），只存有内容的。管道外壳在 `Tech.v[3]` 里存了方块编号（`pipes.rs:409`），编号变了就会读错。
- **方块行为**：没有统一的入口，派发分散在各处，按 `Kind` 或按类名字符串分支：右键 `uses.rs:177`（`use_block`，有没有拿东西没分开）、形状更新 `place.rs:909`（`update_shape`，按类名字符串，热路径）、邻居变化 `level.rs:773` → `redstone.rs:367`（热路径）、随机刻 `grow.rs:35/62`（只看带 `RANDOM_TICK` 标记的状态）、计划刻 `level.rs:1154` → `redstone.rs:564`、放置 `place.rs:1440` 起、挖 `uses.rs:1001`。碰撞箱、轮廓、面遮挡、挡光已经是每个状态一份的数据（`State`）。
- **世界打开、保存、关闭**（`crates/client/src/main.rs`）：`start_world`（4553）里 `Level::new` → `restore` → `set_hooks` → 放好相机（4634）；`save_world`（4497）先 `capture` 再交给后台线程写；`close_world`（4675）和退出（6439）各自保存。
- **资源**（`crates/assets`）：整个原版 jar 读进内存；`assets/minecraft/` 写死在 `lib.rs:119/130/194`、`bake.rs:569/594/602/644` 和 `main.rs`、`gui`、声音、字体里；模型引用只会去掉 `minecraft:`（`model.rs:9-11`）。老模块的资源是编进程序的 `EXTRA`，键也是 `assets/minecraft/...`。贴图数组每层 2048 张，最多两层（`4096` 有断言）。语言：`en_us` 从 jar 读，其他从资源索引读。配方、标签、战利品表都是离线导出的（`sim/data/rules.json`）。
- **模组接口**：`ModDef { id, deps, init }`，`Registrar` 只有 `on::<E>` 和 `rules_dir`；`hooks::build` 检查 → 遗留处理器 → 按顺序 `init` → 冻结。处理器只读世界，改东西交命令（`Cmd`）。`crates/modtest` 的 `Game` 能挖、放、炸，`right_click` 只触发事件、不走方块反应，没有推进若干刻的入口。
- client 只有可执行程序，没有库：client 的测试只能是 `#[cfg(test)]` 模块。

## Goals / Non-Goals

**Goals:**

- 名字、注册、冻结、别名、附件、世界事件的命名和语义照 MC 26.3 加 NeoForge，以后兼容桥第 2 层直接对着同一套概念接。
- 现有约 1000 处按裸名字查的代码不用改，照样能查到。
- 不装新模组时，原版和老模块的热路径（每帧、每刻、每个方块）不变慢：模组方块的分支只在方块本身是模组方块时才走到。
- 模组 jar 里的东西在运行时读，仓库里不出现任何从 jar 里来的文件。

**Non-Goals:**

- 把原版方块或老模块改成走行为 trait（老模块迁成模组时再说）。
- 区块和生物上的附件、附件同步、注册表同步（没有联机的玩法前用不上）。
- 模组 jar 往 `assets/minecraft/` 下放的覆盖原版资源的文件（资源包式覆盖）；模组 jar 里的世界生成、进度、其他类型的数据。
- 兼容桥第 2 层（JVM）。
- `BlockBehaviour` 里试点和测试模组用不上的方法（`entity_inside`、`step_on`、`fall_on`、`attack`、`player_will_destroy` 等）：以后哪个模组要用，再按 26.3 的名字加上，加的时候派发也接上。

## Decisions

### D1 先查自然生成慢 3%，再动别的代码

- 做法照 `docs/待办.md` 第 5 节：用 `git worktree` 检出 mod-event-bus 合并前的 main（合并提交的第一个父提交）和当前 main，各自的 `CARGO_TARGET_DIR`；同一次开机里交替跑 `bench_hooks` 的「自然生成」，各至少 3 次。
- 逐项回退 mod-event-bus 在这条路径上加的东西（每个候选点造 `MobSpawn` 事件并 `fire`、生成后再查 `hooks.has`、`Env` 和 `Mobs` 多的字段、`hand` 多的 4 格盔甲），每回退一项跑一轮；或者用 profiler 看热点。
- 找到原因能在局部修掉的就修（单独一个提交，带改前改后的数字）；修不掉或者不值得修的，写明理由接受，报告用户。数字记在本变更目录的 `bench.md`。
- 自然生成进性能验收线（用户已定）：以后和 main 比不慢超过 2%（见 `mod-loading` 的「不装新模组时不变慢」）。
- 考虑过：和其他工作一起做。不这样做，因为本变更也会动自然生成附近的代码（`Kind`、方块查找），混在一起就分不清是谁慢的。

### D2 `Identifier`

```rust
// crates/world/src/id.rs
pub struct Identifier { full: &'static str, colon: u16 }  // "ns:path"，Copy
impl Identifier {
    pub fn parse(s: &str) -> Result<Identifier, IdError>;   // 照 Identifier.parse / bySeparator
    pub fn try_parse(s: &str) -> Option<Identifier>;        // 照 tryParse
    pub fn of(ns: &str, path: &str) -> Result<Identifier, IdError>; // fromNamespaceAndPath
    pub fn namespace(&self) -> &str; pub fn path(&self) -> &str;
}
```

- 合法字符、`..`、在第一个 `:` 断开、`:` 在开头或没有 `:` 时用 `minecraft`，逐条照 `reference/原版源码-26.3/net/minecraft/resources/Identifier.java`。
- 字符串驻留成 `&'static str`（注册表建一次，泄漏的是有限个字符串），`Identifier` 是 `Copy`，比较是比字符串。
- `hooks::check` 里模组 id 的检查改用 `Identifier` 的命名空间检查，不再自己写一份。
- 放在 `world`，因为注册表在 `world`，`sim`、`assets`、`client` 都依赖它。

### D3 注册表先建后装，装一次就冻结

```text
main:  modlist --(--mods 过滤)--> hooks::build(mods, env)
         |  原版 blocks.bin + 老模块 append（编号和现在一样）
         |  各模组 init：Registrar 收集方块、物品、别名、附件类型、创造模式物品页
         |  modjar::scan(run/mods) -> 合并模组 jar 里的标签
         v
       (Hooks, Registry) --> world::blocks::install(Registry)   <- 冻结
         v
       读模组 jar 的配方、战利品表（RULES 等 LazyLock 第一次用到时）
         v
       资源线程（模型、贴图、语言、声音）
```

- `REG` 从 `LazyLock` 改成 `OnceLock`。`install` 只能成功一次，第二次返回"注册表已经冻结"的错误（对应 NeoForge 的 "Registry is already frozen"）。
- `reg()` 在 `install` 之前被调用时，自动装一份只有原版和老模块的注册表（`tools/` 的导出程序、不关心模组的单元测试照旧能用）；之后再 `install` 就会失败。
- 例外是模组初始化期间：`build` / `build_all` 调各模组 `init` 时，本线程的 `reg()` 给一份**不冻结**的临时表（原版加老模块，编号和最后装的一样），不触发自动装。InControl 的 `init` 读规则时要按名字查方块和物品，`init` 又在 `install` 之前跑，没有这条例外 client 一启动就 `install` 失败。对应 NeoForge：注册阶段原版内容已经能查（别的模组刚注册的内容在临时表里查不到，NeoForge 里能查到；现在没有模组这样用，用到时再说）。`Builder::vanilla` 有临时表时复制它，不再解析一遍 `blocks.bin`。所以 `main.rs` 里模组初始化和 `install` 必须是第一件碰到注册表的事：`map::tool::run`（6876）挪到它后面；加一个测试，从干净的进程走一遍 client 的启动顺序，确认 `install` 成功。
- 建注册表的部分是纯函数（`Builder` → `Registry`），不碰全局：「装模组不改编号」「冻结后再建一次」这些场景直接建两份比较。
- 测试：要用测试模组方块的测试二进制，开头调 `modtest::install_test_mods()`（`Once`，装上 `rmc_test_a`、`rmc_test_b`）；`modtest::Game::new` 自动调它。一个测试二进制里只能有一套方块，所以同一个二进制里的测试都用这一套。
- 考虑过：每个 `Level` 自己带注册表。不这样做：`BlockId` 到方块属性的查找遍布 world、sim、gfx、phys，热路径上都是 `reg()` 一次取全局，改成到处传引用工作量大、还会变慢；NeoForge 本身也是全局冻结的注册表。

### D4 `Registrar` 照 `DeferredRegister` 加注册方法

```rust
impl Registrar<'_> {
    pub fn block(&mut self, path: &str, props: BlockProps, behavior: impl BlockBehaviour) -> BlockKey;
    pub fn item(&mut self, path: &str, props: ItemProps) -> ItemKey;
    pub fn block_item(&mut self, block: BlockKey, props: ItemProps) -> ItemKey; // 同名物品
    pub fn alias(&mut self, from: &str, to: &str);                             // 两边都是完整 id
    pub fn attachment<T: AttachData>(&mut self, path: &str, ty: AttachmentType<T>) -> AttachKey<T>;
    pub fn creative_tab(&mut self, path: &str, tab: CreativeTab);
}
```

- 命名空间自动取模组 id，模组只给路径（`DeferredRegister.create(registry, modid)`）。路径不合法、重复都在 `build` 里报错，报错带模组 id 和路径。
- `BlockProps` 照 26.3 `BlockBehaviour.Properties`：`strength`、`sound`、`map_color`、`no_occlusion`、`no_collision`、`requires_correct_tool`、`random_ticks`、`push_reaction`、`ignite`、`instrument`、`friction`、`light` 等；属性（`BooleanProperty`、`EnumProperty`、`IntegerProperty`）在 `BlockProps` 里声明，默认状态是每个属性的第一个值（照 `StateDefinition`）。
- 模组方块的类名是 `ModBlock`。模组的类继承了原版类时（Java 里 `extends StainedGlassBlock` 之类），注册时用 `BlockProps::extends("<原版类链>")` 把那个原版类的继承链接在后面，写法同原版导出的类链，例如马赛克玻璃板是 `ModBlock>StainedGlassPaneBlock>IronBarsBlock>CrossCollisionBlock>Block>BlockBehaviour`。派发仍按排在最前面的 `ModBlock` 走 `Kind::Mod`、调模组的行为；原版里按类判断的地方（`Block::is`，相当于 `instanceof`：玻璃板、铁栏杆、墙连不连 `IronBarsBlock`，`IronBarsBlock` / `HalfTransparentBlock` 的同种相邻面剔除，`TransparentBlock` 的视线）照 26.3 认到它。
- 每个状态的轮廓、碰撞、遮挡形状由行为的 `shape`、`collision_shape`、`occlusion_shape` 给出（照 26.3 的 `getShape` 等），**在 `build` 时对每个状态算一次**，写进现有的 `State` / `shapes` 表；挡光没给就照 26.3 `BlockBehaviour#getLightDampening` 的默认算法算。冻结以后，网格化、物理、光照都只查表，不调模组代码。
- 物品的翻译键照 26.3 `Item.Properties#useBlockDescriptionPrefix`：`ItemProps` 默认用 `item.<命名空间>.<路径>`，标了才用 `block.<命名空间>.<路径>`。窗户 jar 的语言文件里方块物品用的是 `item.mcwwindows.*`，移植时照它的 `ItemInit` 不标。
- 返回的 `BlockKey` / `ItemKey` 里直接是编号：原版和老模块先注册，模组注册时编号已经定了，不需要 `DeferredHolder` 那样延迟解析。
- 冻结后 `Registrar` 不存在了（`init` 借用结束），所以"冻结后再注册"在类型上就做不到；能做到的只有再 `install` 一次，按 D3 报错。
- 考虑过：照搬 `RegisterEvent` 的事件式注册。Rust 里模组本来就在 `init` 里拿到 `Registrar`，再包一层事件没有好处。

### D5 老模块的新名字和别名

- 新增 `tools/方块导出/legacy_ids.py`：读 `*_facts.json.gz`，没有 facts 的老模块读 `C:\Users\12953\Desktop\MC-1.21.1-底层改写\mods\` 里原 jar 的方块状态、物品文件名（只读），配上改动前从 main 导出的全部名字（见 D13），生成 `crates/world/data/legacy_ids.tsv`（旧名字 → 完整 id）。两个模组都有同名路径的，带前缀的归前缀那个模组、不带的归另一个；脚本里有一张手写的消歧表，每条写理由，还有没消歧的就报错退出。
- 项目自己做的 10 种圆枝干是 `rustmc:<路径>`；为农夫琐事补的 `water_bottle`、`partial_milk_bucket_1/2`、`partial_water_bucket_1/2` 是 `farmers_dislikes:<路径>`（用户已定）。
- 合并过的：`copper_nugget` 是原版的，另外登记别名 `immersiveengineering:nugget_copper` → `minecraft:copper_nugget`；`fried_egg`、`milk_bottle` 归 `farmersdelight`，`kaleidoscope_cookery` 的同名 id 登记成别名；农夫琐事的 jar 里也有这两样（`farmers_dislikes:fried_egg`、`farmers_dislikes:milk_bottle`，合并时一起并掉了），也登记成别名。
- `Block` / `Item` 加字段 `id: Identifier`；原来的 `name` 留着当"短名"：原版是路径，老模块是改动前的名字，模组是完整 id。代码里按 `name` 比较的地方（`.name() == "oak_log"`）一个不用改；老模块的 `EXTRA` 资源、编进程序的语言表也照旧按 `name` 找。老模块迁成模组时再换成 `id`。
- 每个老模块的旧名字都登记别名 `minecraft:<旧名字>` → 新 id。因为没写命名空间的当 `minecraft`，按旧名字查就自然经别名找到新名字，和规格里的规则是同一条。
- 查找不分配内存：两张表，短名 → 编号（原版路径、老模块旧名字、模组完整 id）和完整 id → 编号，再加别名表。没 `:` 的查短名表；有 `:` 的查完整 id 表，查不到而且命名空间是 `minecraft` 的再按路径查短名表，最后走别名链。结果和"解析成 `Identifier` 再按别名找"一样。
- 编号不变：原版和老模块按现在的顺序先注册，模组排在最后，管道外壳 `Tech.v[3]` 里存的编号照样对。
- InControl 读规则时不再去掉 `minecraft:`，直接按完整 id 查（`rules.rs` 三处）。
- 考虑过：把老模块的 `name` 也改成完整 id，一次改完所有按名字比较的代码。改动面约 1000 处，而且老模块迟早要整个迁成模组，到时候本来就要重写，现在改是白改。

### D6 方块行为 trait

```rust
// crates/sim/src/behavior.rs
pub trait BlockBehaviour: Send + Sync + 'static {
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult { InteractionResult::TryEmptyHand }
    fn use_without_item(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult { InteractionResult::Pass }
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> { Some(c.default) }
    fn set_placed_by(&self, c: &mut BlockCtx, pos: IVec3, state: BlockId) {}
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId { state }
    fn neighbor_changed(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, from: IVec3) {}
    fn on_place(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {}
    fn affect_neighbors_after_removal(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {}
    fn random_tick(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {}
    fn tick(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {}
    // 注册时调，每个状态一次（D4）
    fn shape(&self, s: &StateView) -> Vec<Box6>;
    fn collision_shape(&self, s: &StateView) -> Vec<Box6> { self.shape(s) }
    fn occlusion_shape(&self, s: &StateView) -> Vec<Box6> { self.shape(s) }
    fn get_light_dampening(&self, s: &StateView) -> Option<u8> { None }
    fn get_fluid_state(&self, s: &StateView) -> FluidState { FluidState::Empty }
}
```

- 方法名、参数、默认返回值照 26.3 `BlockBehaviour` / `Block`（snake_case）；`InteractionResult` 照 26.3 的 `Success`、`Consume`、`Fail`、`Pass`、`TryEmptyHand`。右键的先后照 26.3 `ServerPlayerGameMode#useItemOn`：右键方块事件 → （没潜行或两手空）`use_item_on` → （`TryEmptyHand` 且主手）`use_without_item` → 物品自己的使用。
- 派发：`level.rs` 的 `Kind` 加 `Kind::Mod`，模组方块的状态在 `KINDS` 表里都是它；`BEHAVIORS: OnceLock<Vec<Option<Box<dyn BlockBehaviour>>>>` 按方块下标，随注册表一起装。各派发点加一个 `Kind::Mod =>` 分支：`use_block`、`Edits::set` 之后的形状更新（在按类名字符串匹配之前先看 `Kind`）、`changed` → 邻居变化、`grow.rs` 随机刻、计划刻、放置。原版方块走到的还是原来的分支，多出来的只有 `match` 的一个分支。
- `get_fluid_state`（照 26.3 `getFluidState`）和形状一样在注册时每个状态调一次，写进状态的流体（`Water` 是静止的水源，和原版泡水方块一样），之后流体、渲染、挡天空光（`propagatesSkylightDown` 的默认算法要求没有流体）都只查表。泡水方块的水怎么流、拆掉后留不留水，走原版泡水方块已有的按状态流体处理的代码；`update_shape` 里 26.3 的 `scheduleTick(pos, WATER, …)` 也由这段代码负责，行为方法里不用写。
- 右键的两个方法带做这件事的玩家 `&Player`，参数顺序照 26.3（`stack, state, level, pos, player, hand, hit`，`level` 换成 `c`）。`Player` 现在只有 `crouching`（`isCrouching`，取自右键时按没按潜行），窗户的窗帘蹲着点往回换；`hand`（`InteractionHand`）还没有模组用到，不加，要用时再加。
- `BlockCtx` 包着 `&mut Edits`：`get`、`set_block(pos, state, flags)`（标志位照 26.3 `Block.UPDATE_NEIGHBORS`=1、`UPDATE_CLIENTS`=2、`UPDATE_KNOWN_SHAPE`=16 等：有 1 时邻居收到邻居变化，没有 16 时邻居收到形状更新；窗户用到 2、3、10）、`set`（= flag 3，原版 `setBlockAndUpdate`）、`schedule`（计划刻，复用 `Level` 的计划刻队列，随存档；照 26.3 `ScheduledTick.type`，计划刻本身带着排刻的方块：同一格按排刻方块分开去重，到点时这一格已经不是它就什么都不调（原版方块的分支也不走），存档里同时记下排刻的方块，认不出来的丢掉并写错误。原版方块和老模块排的不记方块，到点时这一格是模组方块不调。旧存档没有这项，读进来的方块计划刻不知道是谁排的：到点时是模组方块就调，去重时和这一格新排的方块计划刻当作同一个（26.3 存档里记的 type 几乎总是这一格自己的方块，读档时又还没有方块可查）。存档里的计划刻是一张按到点次序排好的表，排刻方块按下标另记，读档后同一刻、同一优先级的先后次序不变（26.3 `LevelChunkTicks.pack`/`unpack`））、`sound`（`Level::sound`，声音名是 `Identifier`）、`drop`、随机数 `random(n)` 和 `random_float()`（`RandomSource.nextInt(n)`、`nextFloat()`，窗户的声音音调用后者）、读写附件。行为方法直接改世界，不走命令：它是方块自己的逻辑，对应原版 `Block` 里的代码；命令是事件处理器（别的模组插手）的规矩。
- `on_place` 和 `affect_neighbors_after_removal` 在 `Edits::set` 里，只在新旧方块有一个是 `Kind::Mod` 时才查行为表（查 `KINDS` 是一次下标）。
- 考虑过：每个方块都走 trait（原版也包成行为对象）。原版方块现在的分支派发已经写好、测好，热路径上换成虚调用会变慢，收益要等迁老模块时才有。

### D7 数据附件

```rust
pub struct AttachmentType<T> { default: fn() -> T, serialize: bool, copy_on_death: bool }
// AttachmentType::builder(|| 0u32).serialize().copy_on_death().build()
pub trait AttachData: Clone + Send + Sync + serde::Serialize + serde::de::DeserializeOwned + 'static {}
```

- 照 NeoForge `AttachmentType.builder(Supplier)`、`serialize(...)`、`copyOnDeath()`。存档写法统一用 serde 转 JSON（相当于 `serialize(MapCodec)`），不存档的类型也要求能 Clone（命令里要传值）。
- 持有者：`Level`、`sim::player::Player`、`BlockEntity` 各加一个 `Attachments`（按附件类型下标的小表，空的时候不分配）。附件类型表在 `Hooks` 里（随 `build` 建，不是全局），所以同一个进程里不同的模组列表可以各有各的附件类型，测试不受 D3 一个二进制一套方块的限制。
- 读写：行为方法和世界事件的上下文 `data::<T>(holder)`（取时建默认值，照 `getData`）、`has_data`；事件处理器只读，改用命令 `Cmd::SetData { holder, key, value: Arc<dyn Any + Send + Sync> }`，执行时 clone 一份放进去（照 `setData`）。`Holder` 是 `Level`、`Player`（做这件事的玩家）、`BlockEntity(IVec3)`。`Cmd` 的 `PartialEq`、`Debug` 对这一种手写（比 `Arc` 指针、打印附件 id）。
  - 事件上下文只读，`Ctx::data` 取不到时返回默认值、不存进持有者（存进去就是写世界，处理器要写只能交命令）；在持有者上直接调 `Attachments::get_data` 才建默认值。
  - 上下文能读到哪些持有者：触发处用 `Ctx::with_data` 给世界的附件、方块实体表和做这件事的玩家（事件的 `actor`，`Event::actor` 取）。
  - 附件类型登记在每份 `Hooks` 里，按完整 id 取键：`Hooks::attachment::<T>(id)`（值的类型对不上是 None）、读档用的 `attachment_type(id)`。
- 存档：`world.json` 的 `level`、`player`、每个 `Inside` 加 `attachments: { "<id>": <JSON> }`，空的不写。方块实体只要有附件就要保存（`capture` 的过滤条件加上这一条）。读档时认不得的 id 警告后跳过，照 NeoForge `AttachmentHolder#deserializeAttachments`。
- 玩家重生时去掉没标 `copy_on_death` 的附件。
- 方块实体被拆掉时，附件跟着 `BlockEntity` 一起没了，不用另外处理。

### D8 世界事件

- `hooks` 加三个事件 `LevelLoad`、`LevelSave`、`LevelUnload`（照 `LevelEvent.Load/Save/Unload`），都不能取消，事件里带 `&Level`，上下文能读世界附件。
- 新增 `crates/client/src/session.rs`，把 `start_world`、`save_world`、`close_world` 和退出时不依赖窗口和 GPU 的部分搬进去：`open`（建 `Level`、`restore`、装事件总线 → 触发 `LevelLoad` → 执行命令）、`save`（`capture` → 交给后台线程写 → 触发 `LevelSave` → 执行命令；事件里改的东西不会混进这次已经交出去的区域快照，和 `world.json` 对得上）、`close`（最后一次 `save` → 触发 `LevelUnload`，丢掉命令）。`main.rs` 里回到标题和退出游戏两条路都调 `session::close`。这样世界事件能在 client 的 `#[cfg(test)]` 里不开窗口测。
- `session::open` 的设置里带着这个世界用的事件总线（游戏里是 `hooks::shared()`，测试传自己的模组列表建的），读档、生物、玩家附件都按它；三个事件由 `Level::fire_world` 触发（事件里借着 `&Level`，上下文能读世界和方块实体的附件），加载、保存交出的命令用 `hooks::apply` 执行。
- `LevelSave` 在 `capture` 之后触发：照 NeoForge 在 `ServerLevel#save` 末尾触发，事件里改的东西进下一次保存（规格里的场景就是这个语义）。
- 考虑过：`LevelSave` 放在 `capture` 之前，让改动进这一次保存。和 NeoForge 不一致，兼容桥接上以后模组的行为会不一样，不这样做。

### D9 模组 jar 和资源

- 新增 `crates/modjar`：扫目录、读 `META-INF/neoforge.mods.toml`（只解析 `[[mods]]` 下的 `modId`、`version`，手写，几十行）、按命名空间找 jar、按路径读条目。jar 只读 zip 的目录，用到哪个文件解压哪个，不整个读进内存。建好以后装进全局 `OnceLock`（和注册表一样装一次）；测试用临时目录 `rmc-test-*` 建自己的，不装全局。
- 模组在 `init` 里声明要从 jar 读资源：`r.resources_from_jar("2.4.3")`（移植时对照的版本）。`modjar` 按规格处理找不到、版本不同、重复、坏 jar、没有实现的 jar。
- 谁读什么：
  - `world`：建注册表时合并 `data/*/tags/block`、`tags/item`（照 26.3 `TagLoader`：`replace`、`#标签`、`required`）。标签名换成 `Identifier`，原版的裸标签名当 `minecraft`，家具被去掉的命名空间补回来。
    - 现在 `blocks.bin` 里的原版标签是展开过的成员表，丢了"标签里引用别的标签"这层关系：窗户加进 `minecraft:walls` 以后，引用了 `#minecraft:walls` 的 `mineable/pickaxe`、`blocks_motion_no_leaves` 等也要跟着有它。所以新增 `tools/方块导出/vanilla_tags.py`，从本机的 26.3 原版 jar 导出 `data/minecraft/tags/{block,item}/` 的原样写法（直接成员加 `#引用`），生成 `crates/world/data/vanilla_tags.json`（和 `blocks.bin` 一样是导出的原版数据，不是贴图、模型、声音）。建注册表时：原版原样写法 + 老模块的标签（成员表）+ 模组 jar 的原样写法，合在一起再按 `TagLoader` 展开。单元测试：不装模组时展开的结果和现在 `blocks.bin` 里的成员表逐个标签一样。
    - 本项目砍掉了一些原版方块（`docs/总纲/内容取舍.md`）：原版标签和模组 jar 标签里指向 `minecraft:` 方块的直接条目都当作不必需的（26.3 里这些方块都在，标签照样加载；窗户 jar 的 `minecraft:walls` 列了砍掉的墙）。
    - 老模块加进原版标签的方块，展开以后原样并回那个标签，不顺着别的原版标签的 `#引用` 传开（和改动前 `blocks.bin` 的成员一样，不改老模块的行为）；原版没有的老模块标签当直接条目参与展开。
    - 物品标签（`tags/item`）在规则表里（`sim` 的 `Rules::tag`），由 `sim` 读，见下一条。解析和展开和方块标签用同一套（`world::tag`），合并的来源也一样：原版物品标签的原样写法（`vanilla_tags.json` 的 `item` 段）+ 规则表里的标签 + 模组 jar 的原样写法。规则表里原版也有的标签，其中不在 `minecraft` 命名空间的物品（老模块加的）展开以后原样并回去，不顺着别的标签的 `#引用` 传开；原版没有的标签（老模块自己的）当直接条目（不必需）参与展开。原版标签和模组 jar 里指向 `minecraft:` 物品的直接条目当作不必需的。规则表里原有的标签展开后不加载时留成空表（项目自己的配方还引用着它），新标签不加载就没有。只在装了模组 jar 时这样重建，不装时规则表不变。写回规则表的只有三类：规则表里原有的标签、jar 里有文件的标签、jar 的配方实际引用的标签；其余原版标签只在读 jar 的配方和战利品表时查得到，不进规则表（项目自己的逻辑按规则表的标签集合办事，比如背包、分拣，装了模组不能多出一批标签来）。
  - `sim`：`RULES` 第一次建时读 `data/<ns>/recipe/`（`crafting_shaped`、`crafting_shapeless`，26.3 写法：材料是 id 字符串或 `#标签`，产出 `{id, count}`）；方块战利品表 `data/<ns>/loot_table/blocks/` 解析成按方块下标的表，只认 `minecraft:item` 条目和 `match_tool` 条件，其余写警告、那张表不掉东西。`match_tool` 的谓词照 26.3 `ItemPredicate` 的 codec：只认 `items`、`count`、`components`、`predicates`，其余键忽略（窗户的马赛克玻璃那 34 张表写的是旧的 `enchantments`，在 26.3 里因此变成空谓词，不用精准采集也掉；26.3 爆炸时工具参数是空物品，也满足）。
    - 配方的材料或产出是本项目砍掉的原版物品（`minecraft:` 命名空间、注册表里没有，见 `docs/总纲/内容取舍.md`）时，那条配方不加载、不写警告（26.3 里这些物品都在；和标签里砍掉的原版方块同样处理）。窗户 jar 有 49 条这样的配方（绯红木、诡异木、黑石、石英、下界砖做的窗户），这些方块照样注册，只是合不出来。其他命名空间的物品找不到照旧写警告。
  - `assets`：资源按 `Identifier` 找来源（`minecraft` → 原版 jar 和 `EXTRA`，其余 → 那个模组的 jar），写死的 `assets/minecraft/` 全部改成按命名空间拼路径；模型父链、贴图引用跨命名空间；`render_type` 决定画在哪一层；物品模型按 `assets/<ns>/items/<path>.json`；语言先当前语言再 `en_us`。
    - 模组命名空间的模型找不到时画成缺失贴图的方块（26.3 `MissingBlockModel`），贴图找不到、贴图键引用不到时用缺失贴图（`minecraft:missingno`，16×16 黑和品红的格子），写一条含那个引用的警告。`minecraft` 命名空间的（原版、老模块、材质包）照旧：找不到的模型当空模型、那个面不画，不写警告（现有的材质包、老模块里有十几处 `#missing` 和 3 处找不到的文件，换成缺失贴图会改现有的画面）。
    - `render_type` 写了的照它（`translucent` 全部进半透明层，`cutout`、`cutout_mipped` 全部进镂空层，`solid` 都不进），没写的照旧按贴图里有没有透明像素分层。
    - GUI 的语言：原版 `en_us` → 各模组 jar 的 `en_us` → 原版的当前语言（资源索引）→ 各模组 jar 的当前语言，之后才是老模块自带的文字。
  - `audio`：读模组 jar 的 `sounds.json` 和 `.ogg`，声音事件名用 `Identifier`。
    - 同名事件照 26.3 `SoundManager`：`replace` 为真时换掉先前的声音，否则接在后面。client 里原版和老模块的事件表照旧（不带命名空间、后加的盖前面的），模组 jar 的事件带着命名空间另记，ogg 从那个模组的 jar 读。
- 模组 jar 里 `assets/minecraft/` 下的文件不读（Non-Goals），有就写一条警告。
- 贴图数组：窗户有 168 张贴图。实现时先数现有的层数，超了 4096 就是 Risks 里那条。

### D10 窗户模组的移植

- `mods/mcwwindows`：`MOD = ModDef { id: "mcwwindows", deps: &[], init }`。`init` 里声明从 jar 读资源（2.4.3），注册 346 个方块（属性表照 26.3 jar 的 `BlockInit`：类、硬度、抗爆、声音类型、地图颜色）、346 个方块物品和 5 个物品（`window_base`、`window_half_bar_base`、`window_centre_bar_base`、`hammer`、`key`）、1 个创造模式物品页。
- 每个 Java 类一个 Rust 结构实现 `BlockBehaviour`，文件头写来源（`// 照抄 Macaw's Windows 2.4.3（mc26.3 neoforge）com/mcwwindows/kikoz/objects/WindowBarred.java`）。以 26.3 jar 的字节码（`javap -c`）为准，1.21.1 的反编译源码只当阅读辅助；两者不一样的地方写进代码注释。
- 照 26.3 实际的样子移植（用户已定），代码里逐条写明"照 26.3 原样"：
  - 百叶窗的 `getLightBlock(BlockState,BlockGetter,BlockPos)` 在 26.3 没有对应的方法（挡光改在 `initCache` 里按形状算），所以任何状态都不挡光；
  - 护窗板的 `getOcclusionShape(BlockState,BlockGetter,BlockPos)` 同样失效，遮挡形状就是轮廓；
  - `FuelItemBlock` 的 `getBurnTime` 在 NeoForge 26.3 没人调（燃料改看 `COOKING_FUEL` 组件），木窗不能当燃料；
  - 锤子的 `wasInteractedWith` 是挂在方块类型上的静态标记、不存盘、整个进程共用：连体窗在下一次放下同种连体窗时清掉，哥特窗永远不清；
  - 马赛克玻璃的战利品表用的是 26.3 不认识的旧谓词，所以不用精准采集也掉自身；
  - 马赛克玻璃板没有 `noOcclusion`（原版染色玻璃板有），只影响相邻面剔除。
- 放置时的通知顺序照 26.3 加 NeoForge：玩家放置时先写方块、调 `on_place`，再通知邻居（NeoForge `markAndNotifyBlock`，只在那一格的状态仍是放置时算出的状态时通知）。连体窗清标记的时机依赖这个顺序。
- 哥特窗的连动完全照原模组（用户 2026-12-22 定）：递归，没有深度上限，扩散的先后和原模组一样。相连的太多时会栈溢出，游戏会崩，和原模组一样；Rust 和 JVM 的栈大小不同，崩的阈值不一样。
- 项目里还没有信标光束，马赛克玻璃的光束颜色（`getColor`，原模组 `MosaicBlock` 和原版 `StainedGlassPaneBlock` 的 `DyeColor`）现在没有记，方块表里也没有这一项；等做信标光束时，方块表加上染料颜色、注册时一起记。
- 测试用的 jar 从 `run/mods/` 读（D13），不进仓库。

### D11 和 NeoForge / 26.3 的名字对照

| 本项目 | NeoForge / 26.3 |
|---|---|
| `world::Identifier` | `net.minecraft.resources.Identifier` |
| `ModDef.init` 里的 `Registrar::block/item/block_item` | `DeferredRegister.Blocks#registerBlock`、`Items#registerItem` / `registerSimpleBlockItem` |
| `hooks::build` 的注册顺序，`blocks::install` | `RegisterEvent`（原版 bootstrap → 按模组顺序），`RegistryManager` 冻结 |
| `Registrar::alias` | `Registry#addAlias` / `resolve` |
| `BlockProps` | `BlockBehaviour.Properties` |
| `BlockBehaviour` 的方法 | `BlockBehaviour` / `Block` 同名方法 |
| `InteractionResult` | `net.minecraft.world.InteractionResult` |
| `AttachmentType`、`data`、`Cmd::SetData` | `AttachmentType`、`IAttachmentHolder#getData`、`setData` |
| `LevelLoad` / `LevelSave` / `LevelUnload` | `LevelEvent.Load` / `Save` / `Unload` |
| `modjar` 读 `neoforge.mods.toml` | FML 的 `ModFileInfo` |
| 标签合并 | `TagLoader` |

兼容桥第 2 层把 Java 侧的这些调用转到右边这一列对应的 Rust 实现上。

### D12 性能验收和跑分

- `bench_hooks` 加第 5 项「随机刻」：超平坦世界铺满会随机刻的原版方块（小麦、草方块），量每刻 `grow` 的耗时。四项（挖、爆炸、自然生成、随机刻）都进验收线。
- client 跑分报告加 `enter_ms`（进世界：从 `session::open` 开始到进世界后第一帧）；`startup_ms`（启动到第一帧，就是标题画面）照旧。
- client 加命令行参数 `--mods <id,…>`，只装这几个模组；和 main 对照"不装新模组"时带 `--mods incontrol`。
- 对照方法：`git worktree` 检出 main（自己的 `CARGO_TARGET_DIR`），同一次开机里交替跑，各至少 3 次，比中位数；两边带同一个 `--preset`，先比「分段 GPU ms」确认负载一样（`docs/lessons.md` 里 worktree 那条）。数字记 `bench.md`。
- 带窗户的绝对线（启动到标题少于 2 秒、进世界少于 1 秒）：先量 main 现在的基线，基线本身就接近或超过时报告用户，不擅自放宽。

### D13 测试手段

- **测试模组**：`crates/modtest` 里加 `rmc_test_a`、`rmc_test_b` 两个测试模组（规格场景里的 `toggle`、`keyhole`、`facing`、`picky`、`watcher`、`needs_floor`、`ticker`、`delay`、`tall` 方块和 `counter`、`scratch`、`saves` 附件），每个方法把调用记进测试模组自己的记录，供断言；`install_test_mods()` 见 D3。
- **`modtest::Game` 补的入口**：`right_click(pos, face, point)` 走完整个右键（事件 → 行为 → 物品使用）；`sneak` 开关；`tick(n)` 推进 n 刻（随机刻、计划刻、邻居更新）；`fill_section` 铺满一个区段；执行玩家命令（含 `SetData`）。
- **改动前的名字导出**：在 main 的 worktree 里导出全部方块状态的 `full_name`、属性和物品名、最大堆叠数，存成 `crates/world/tests/data/names-v2.tsv`。「旧名字一个不少」按它逐个查。只有本项目的名字，不含原版资源。
- **版本 2 的旧存档样本**：在 main 的 worktree 里用一段一次性的测试代码建一个 `rmc-test-` 世界：放原版方块（带属性的）、老模块方块（`ie_workbench`）、箱子（里面有 `cookery_tomato`）、玩家物品栏、下落方块，保存；连同这段代码读回来的结果（`expect.json`）一起放进 `crates/client/tests/data/save-v2/`。全是本项目自己写出来的数据。
- **认不得的名字**：手写一个只有几格的区域文件和 `world.json`（含 `minecraft:not_a_block`、`mcwwindows:oak_window`、`rmc_test_missing:thing`）放进测试数据；日志警告用测试里装的日志收集器断言。
- **client 的测试**：存档、附件存档、世界事件都在 client 的 `#[cfg(test)]` 模块里（`save.rs`、`session.rs`），场景测试模块名按能力取（`scenario_content_registry` 等），世界目录用系统临时目录下的 `rmc-test-*`，测完删掉。要用测试模组（`rmc_test_a` 的方块、附件）的 client 测试在子进程里跑：client 的测试二进制里别的测试先碰了注册表就会自动装上不带模组的注册表，测试模组装不上；所以这种测试用 `testkit::with_test_mods` 把自己在同一个测试二进制的子进程里重跑一遍（只跑这一个测试，环境变量标明是子进程），子进程里最先 `modtest::install_test_mods()`，再跑测试本体，父进程看子进程的退出码。
- **窗户 jar**：`modtest::windows_jar()` 从工作区根目录的 `run/mods/` 找 `mcw-windows-2.4.3-mc26.3neoforge.jar`，没有就 panic，信息里写明文件名和 `run/mods`。用到它的测试（窗户行为、资源、标签、配方、掉落）都调它。
- **模组 jar 的坏情况**：测试在临时目录里用 `zip` 现场拼 jar（改 `neoforge.mods.toml` 的版本、modId，放一张用 `random_chance` 的战利品表），不进仓库。
- **端到端**：client 加测试视图 `--ui-test windows`：超平坦世界里在相机前面摆一排窗户（开、关、连体、百叶、窗帘），`--offscreen --out` 截图；检查截图里窗户所在的格子没有缺失贴图的品红色。另外用 `--world rmc-test-*` 开一次新世界、退出，检查存档版本是 3、名字是全名。
- **试玩自测（13.5）**：client 加测试视图 `--ui-test windows-play:<place|use|dig>`，走玩家真实的输入（`Act::Use` 按下松开、`Act::Attack` 按住）：创造模式拿着窗户放下竖排平开窗三格、连体窗一行三格、两个并排的百叶窗、护窗板、窗帘、两个并排的哥特窗；`use` 再空手右键其中几个；`dig` 再换生存模式拿铁斧挖几个。每一步前把玩家挪到那一格前面、对准；做完打印这一带每格的方块和地上的掉落物，截一张图，配 `--out` 时截完退出，出过错（缺物品、挖不掉、步骤名不认得）退出码是 1。改动前的存档：在 main 的 worktree 里用 `--world rmc-test-old-* --ui-test things` 建世界（存档版本 2），复制到本分支的 `run/saves/` 用 `--ui-test shot` 打开，比较截图和重存后的背包、相框、盔甲架、生物、区域名表。

### D14 文档

- `docs/总纲/计划.md`「原则」加用户已同意的那条例外（原文见 proposal 的讨论记录，提交时照抄），「架构」第 10 节写进路线：① 事件总线（已完成）② 本变更（兼容桥第 1 层）③ 客户端扩展点 ④ 兼容桥第 2 层（内嵌 JVM，用窗户原 jar 和手工移植版对照验证）⑤ 老模块一个变更迁一个。
- `README.md` 目录表加 `mods\mcwwindows`、`crates\modjar`、`run\mods\`（说明要用户自己放 jar）。
- 设计改动单独提交，不和代码混在一起。

## Risks / Trade-offs

- [`install` 之前有代码碰了 `reg()`，自动装了没有模组的注册表，`install` 失败] → client 启动顺序改成模组初始化和 `install` 最先；加从干净进程走启动顺序的测试；`install` 失败的报错写明是哪个调用先碰了注册表（记下第一次自动装时的调用栈）。
- [老模块改名后，某处按新旧名字混着查导致查不到] → 「旧名字一个不少」逐个查改动前的全部名字；全量测试覆盖老模块的现有测试。
- [存档版本 3 以后，用户再开旧程序时这个存档打不开] → 旧程序会拒绝读、不会读坏；合并前在报告里告诉用户，玩之前备份存档。
- [`Kind::Mod` 分支、`Edits::set` 里的检查拖慢热路径] → 只多一次下标查表；四项基准和客户端跑分按 D12 对照，超线就返工。
- [贴图数组超过 4096 张] → 先数；超了就报告用户，不擅自改贴图数组的上限（会动渲染）。
- [窗户 jar 的写法有本变更不支持的（某种模型写法、配方类型）] → 不支持的写警告、不崩；实现时用测试把 jar 里每个方块状态、每张战利品表、每个配方都解析一遍，列出不支持的，逐个补上或报告用户。
- [世界事件要把 `main.rs` 的打开、保存、关闭搬进 `session.rs`] → 只搬不依赖窗口和 GPU 的部分，一次搬一个函数、各自提交，搬完跑 client 现有的测试。
- [一大片相连的哥特窗右键时栈溢出、游戏崩溃] → 用户定了完全照原模组，不修；收尾报告里写明。
- [26.3 字节码和 1.21.1 源码对不上的地方移植错] → 以字节码为准；功能审查时抽查行为和字节码对不对得上。

## Migration Plan

- 存档：读到版本 2 自动按别名补全名字，下次保存写成版本 3。不需要转换工具。
- `run/options.json` 里的物品名：读时按别名认，下次写出时变成全名。
- 回退：整个变更是一次 `--no-ff` 合并，回退这个合并提交即可；已经用新程序保存过的世界，回退后的旧程序打不开（会拒绝），要用备份。

## Open Questions

- Better Animals Plus 的 modid：现在代码里写的是 `betteranimals`，以 `legacy_ids.py` 读它原 jar 的 `neoforge.mods.toml` 为准，不影响做法。
