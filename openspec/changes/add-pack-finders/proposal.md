# 提案

## Why

NeoForge 的模组能用 `AddPackFindersEvent` 往资源包、数据包的列表里加包：jar 里带一个备选的材质包让玩家自己开，或者照自己登记的内容现场生成标签、配方、模型，当一个一直启用的包交出去。引擎里没有这个口子：数据包只认 `vanilla`、`mod_data` 和世界的 `datapacks` 目录，资源包只认 `run\resourcepacks\`。要这个口子的模组移植不过来。

## What Changes

- 模组初始化时能登记一个回调，照 NeoForge 26.3 的 `AddPackFindersEvent` 加包：
  - `add_pack_finders`：自己 jar 里的一个目录，写明是资源包还是数据包、显示的名字、来源、是不是一直启用、放最上还是最下。编号是 `mod/<modid>:<路径>`；
  - `add_repository_source`：一个来源，每次列包时问它一遍，包的内容可以是 jar 里的目录，也可以是内存里现场生成的文件。
- 数据包的名单（`datapack` 命令、`/reload`、打开世界）里有这些包，次序、自动启用、必选照 26.3 `PackRepository` 和 NeoForge 的改动。包里的函数、战利品表、附魔、进度、结构、维度这些按世界读的都读得到，生成地形的指纹也算上它们。
- 标签、配方、方块和实体的战利品表、战利品修改器、群系修改器、地物这些启动时读一次的表，读一直启用的那些包。能停用的包进不了这些表，启动时写一条警告（design.md「决定记录」第 1 条）。
- 资源包的界面、启动、当场换包都认这些包：必选的取消不了，放最下的排在"默认"下面，说明后面写来源。包里新命名空间的语言文件也读。
- 模组加的包坏了（没有 `pack.mcmeta`、读不出来）照 NeoForge 26.3 失败，报错写明模组和包：启动时就坏的启动失败（客户端两种包都列，专用服务器只列数据包）；后来才坏的，打不开世界、`/reload` 报错、打开资源包界面存盘退出。只剩必选的资源包还装不上时也照 26.3。玩家自己放的坏包不变，还是写警告、不列（design.md D9）。
- 同一路径的数据文件，几个模组 jar 都有时，只用最后一个 jar 的（标签照旧合并），照 26.3 `FallbackResourceManager.listResources`。现在配方会两条都加载。

不做的：jar 里套着的 jar（模组自己读出来，当现场生成的包交进来）；旧版本（1.21.1）数据的转换；Java 模组经兼容桥发的这个事件；包里的 `sounds.json`、`font/`、`atlases/`、`shaders/`、`post_effect/`（所有资源包现在都不读）；数据包的叠加层和 `features`。完整的清单和原因在 design.md「读取路径」，以后要补的在 `debt.md`。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `mod-resources`: 加「模组往包的列表里加包」「模组加的包坏了就报错」「一直启用的数据包在启动时读」「模组加的数据包里的结构和维度」。
- `resource-packs`: 加「模组加的资源包」「模组的资源包坏了或装不上」；「选择界面」「当场换上」写上必选的包和按位置插，原有场景不变。
- `commands-chat`: 「数据包的启用和停用」写上模组加的包怎么排、怎么启用、坏了怎么报，原有场景不变。

## Impact

- `crates/structure`（包的来源）、`crates/world`（转手导出、结构的缓存）、`crates/modjar`（包的类型、jar 目录和内存里的包、启动时的表怎么读）、`crates/modload`、`crates/sim`（`hooks`、`rules`、`loot`、`commands/packs.rs`、`commands/cmd/datapack.rs`）、`crates/server`（开世界、地形指纹）、`crates/assets`（`packs.rs`）、`crates/client`（`packswap.rs`、`gui/menu/packs.rs`、`bones.rs`、`modmobs.rs`、视图）、`crates/jvmbridge`（给 Java 的物品标签换一个读法）、`crates/modtest`（测试模组）。
- 公开接口变了形状：`GeneratorContext.packs`、`save::terrain`、`stems`、`Here.packs`、`Packs::paths` 里的 `PathBuf` 换成能表示内存里的包的类型；`Jars.jars` 里换成 `Arc<ModJar>`；`Packs::open` 多一个参数，返回 `Result`；`Commands::reload` 返回 `Result`；`session::check_new` 多一个参数。
- 存档格式不变：还是 `enabled`、`disabled` 两个名单，里面多了 `mod/…` 这种编号。旧存档照读。
- 设置格式不变：`resource_packs` 里多了 `mod/…` 这种编号。
- 协议不变，不加版本号。
- 没有模组登记时，各处的结果和现在一样。
- 和按世界换配方的那条线（`world-recipes`）都动 `rules`、`recipes`，要一先一后合。不和改 `mod-resources`、`resource-packs`、`commands-chat` 的别的变更并行。
