# 设计

## Context

缺口 D4a：模组要能往资源包、数据包的列表里加包（NeoForge 26.3 `net.neoforged.neoforge.event.AddPackFindersEvent`）。改的规格目录是 `mod-resources`、`resource-packs`、`commands-chat`，别的变更在这期间不动它们。

现在引擎读数据和贴图有三条路：

- **启动时的表**：`modload::load` 扫 jar → `modjar::install` → `sim::hooks::build_all`（模组初始化、注册表、标签、生成名单、地物）→ `sim::rules::rules()`（配方、战利品表）。读的都是 `Jars::data_files`，一个进程只建一次，建完冻住。
- **一个世界的数据包**：`sim::commands::packs::Packs` 记名单，`load()` 给命令引擎，`paths()` 给地形、结构、维度和地形指纹。后面这一串传的都是磁盘上的路径 `PathBuf`。
- **资源包**：`client::packswap` 列 `run\resourcepacks\`，`assets::packs::Selection` 叠放，`Jar::read` 经过它。

三条路都只认磁盘上的文件或 jar，没有放内存里的包的地方，也没有"必选""放最下""来源"这几样。

## Goals / Non-Goals

**Goals**

- 照 26.3 和 NeoForge 的语义做 `addRepositorySource`、`addPackFinders`：编号、位置、必选、固定、来源、自动启用、每次列包重新问。
- 模组加的包到得了现有的每条读取路径；到不了的在「读取路径」里逐条写明为什么。

**Non-Goals**

1. jar 里套着的 jar。底层不读；模组自己读出里面的文件，当现场生成的包交进来。
2. 旧版本（1.21.1）数据的转换。包里的文件当 26.3 的写法读。
3. Java 模组经兼容桥发 `AddPackFindersEvent`。桥的 Java 那一半没有 `PackRepository`、`JarContents`，要另开变更。
4. `isTrusted()`、`KnownPack`。它们只管"配置阶段少发哪些注册表内容"，引擎的协议不发 known packs。
5. `Pack.hidden()`、`withChildren()`。NeoForge 只拿它们把每个模组自带的包收在 `mod_resources`、`mod_data` 下面，这个事件用不到。
6. `mod_resources` 单独成一行。引擎现在把官方和模组自带的资源并成"默认"一行，不改。
7. 「读取路径」里写着"不做"的那些。

## Decisions

### D1 包的内容：`PackFiles` 和 `PackAt`

`crates/structure`（最底下的 crate）加：

```rust
/// 一个不在磁盘上单独成文件的包。名字相对包的根目录，用 `/` 分开。
pub trait PackFiles: Send + Sync {
    /// 日志里用的名字。
    fn name(&self) -> &str;
    /// 全部文件，按名字排好。
    fn names(&self) -> &[String];
    fn read(&self, name: &str) -> Option<Vec<u8>>;
    /// 叠加层 `overlay` 里的文件。
    fn read_overlay(&self, overlay: &str, name: &str) -> Option<Vec<u8>> {
        self.read(&format!("{overlay}/{name}"))
    }
    /// 叠加层 `overlay` 里的全部文件，名字相对叠加层的根，按名字排好。
    fn names_overlay(&self, overlay: &str) -> Vec<String> {
        let root = format!("{overlay}/");
        self.names().iter().filter_map(|n| n.strip_prefix(&root)).map(str::to_owned).collect()
    }
}

/// 一个包在哪。
#[derive(Clone)]
pub enum PackAt { Path(PathBuf), Files(Arc<dyn PackFiles>) }
```

`names_overlay` 给列命名空间用（D6）：叠加层里有什么不能从 `names()` 推，`JarDir` 的叠加层不在它自己的目录下面（D2）。

`world` 转手导出。下面这些从 `PathBuf` 换成 `PackAt`：`GeneratorContext.packs`、`world::vanilla::structures::load` 和它的缓存键、`save::terrain`、`stems::{stems, build}`、`Here.packs`、`Packs::paths()`。`server::world::session::Config.extra_packs`（命令行给的）还是路径，在 `prepare` 里转。

三个读包的地方各加一种来源：`structure::Pack`、`modjar::pack::Pack`、`assets::packs::Pack`。一个文件最多读多大照各处现有的上限（64 MiB、1 MiB、不限），不另定。

结构的缓存按内容认：`PackAt` 的相等是"路径相同"，或者"名字和 `data/` 下每个文件的内容都相同"。先比 `Arc::ptr_eq`，再比文件名，最后比内容。来源每次列包都可能给新的 `Arc`，只比指针的话每次开世界都重读一遍，缓存也会越积越多。

地形指纹 `recipe.rs::files` 对 `PackAt::Files` 现算大小和 CRC32，格式和磁盘上的包一样，所以同样内容的目录、zip、内存里的包指纹相同（现有规则，`gen-handshake`「同样的东西」）。

### D2 两种内容：jar 里的目录、内存里的文件

`crates/modjar` 加 `finders.rs`：

- `JarDir`：拿着 `Arc<ModJar>` 和目录。照 `JarContentsPackResources.JarContentsResourcesSupplier`：去掉末尾的斜杠，再照 `FileUtil.normalizeResourcePath` 规范化（`\` 换成 `/`，合并连着的斜杠，去掉 `.` 段，消掉 `x/..`），所以 `packs//a`、`./packs/a`、`packs/x/../a` 都是 `packs/a`；包的编号照登记时写的，不规范化。往上越出根目录的（`../a`）那边是空指针，这里写警告、当空目录，接着因为没有 `pack.mcmeta` 算坏包，一样失败。目录后面必须跟 `/` 才算里面的文件（`packs/a` 不含 `packs/ab/`）。叠加层照它的 `openResources` 从 **jar 的根目录**开（`new JarContentsPackResources(locationInfo, contents, s)`，没有带上前缀），所以 `read_overlay`、`names_overlay` 都单独写，读和列的是同一个目录。这是 NeoForge 的行为，照搬。
- `GeneratedPack`：名字 → 字节。`GeneratedPack::new(name).with("data/…", bytes)`，交出去以后不能改。名字里有空段、`.`、`..`、`\`、`:` 的不收、写警告，和 `assets::packs::Source::read` 现在的检查一样。

`Jars.jars` 从 `Vec<ModJar>` 换成 `Vec<Arc<ModJar>>`：`JarDir` 要拿着 jar，而测试里的 jar 表不是 `'static`。启动时改名（`ModJar::rename`）在分享出去之前，用 `Arc::get_mut`。

### D3 包的描述和登记

`finders.rs` 里的类型，名字和语义照 26.3：

| 这里 | 26.3 / NeoForge |
| --- | --- |
| `PackType::{ClientResources, ServerData}` | `PackType` |
| `LocationInfo { id, title, source }`，`title` 是文本组件的 JSON | `PackLocationInfo`（没有 `knownPackInfo`） |
| `SelectionConfig { required, position, fixed }` | `PackSelectionConfig` |
| `Position::{Top, Bottom}` 和 `insert(list, item, config, reverse)` | `Pack.Position` |
| `PackSource { key, auto }`，常量 `DEFAULT`、`BUILT_IN`、`FEATURE`、`WORLD`、`SERVER`；`PackSource::create(key, auto)` | `PackSource`。装饰只支持"接一个语言键"这一种，26.3 自己的五个都是 |
| `ModPack::new(location, config, files) -> Result<ModPack, PackError>`，`PackError { id, why }` | `Pack.readMetaAndCreate`，读不出来时那边返回 `null` |
| `trait RepositorySource { fn load_packs(&self, out: &mut dyn FnMut(Result<ModPack, PackError>)); }`，闭包也算 | `RepositorySource`。交出 `Err` 等于那边把 `null` 交给 `packConsumer`，或者来源抛异常 |
| `AddPackFinders::{pack_type, add_repository_source, add_pack_finders}` | `AddPackFindersEvent` |

登记用 `Registrar` 的新方法（`ModDef` 只有三个字段，新能力都这样加）：

```rust
r.add_pack_finders(|ev: &mut AddPackFinders| {
    if ev.pack_type() == PackType::ServerData {
        // made 是 ModPack::new 给的 Result，照 NeoForge 的写法 packs.accept(Pack.readMetaAndCreate(…)) 直接交出去
        ev.add_repository_source(move |out: &mut dyn FnMut(Result<ModPack, PackError>)| out(made.clone()));
    }
    ev.add_pack_finders("mymod:resourcepacks/dark", PackType::ClientResources, json!({"translate": "mymod.dark"}), PackSource::BUILT_IN, false, Position::Top);
});
```

登记的回调放进 `hooks.ext` 的 `Finders`，和建注册表时用的 jar 表（`Arc<ModJar>` 的列表）放在一起，能克隆，`Send + Sync`。`Finders::discover(ty, &taken) -> Result<Vec<ModPack>, String>`：按模组的先后调回调，收来源，再按来源的先后问包；一个来源给的几个包按编号排，来源之间照先后（`PackRepository.discoverAvailable`）；编号相同的后面的换掉前面的。`taken` 是引擎自己的编号（`vanilla`、`mod_data`、三个特性包、`file/` 开头的），撞上的不列、写警告：26.3 里后来的会把 `vanilla` 换掉，引擎的 `vanilla` 不是一份能换的文件。

**什么时候问**：启动建表时、打开世界、`/reload`、`datapack list`；资源包在启动时、打开选择界面、界面重读文件夹、点"完成"。26.3 是造 `PackRepository` 时发一次事件、每次 `reload()` 问来源；引擎每次连回调一起重调，结果一样。来源要省事的，自己留着 `Arc`，引擎不缓存。

**命名空间**：`add_pack_finders` 的命名空间不是装着的模组时，`discover` 返回 `Err`，和坏包走同一条路（D9）。启动时数据包在 `build_all_in` 里列，资源包在客户端 `hooks::load` 的末尾列（专用服务器不列资源包，26.3 也不发），都是启动失败。是装着的模组但没有 jar 的，写警告、没有这个包（`mod-resources`「jar 缺了或者版本不对」现有的规矩）：NeoForge 的模组一定有 jar，没有这种情况，不算坏包。jar 在、里面没有那个目录的是坏包。

**`pack.mcmeta`**：`ModPack::new` 读它，和 `assets::packs::Pack::open` 用同一个读法（挪到 `modjar`，`assets` 依赖它），资源包、数据包查的东西一样，格式的两个数按 `PackType` 给，`pack`、`overlays` 两段都用这一种的：

| | 资源包 | 数据包 | 26.3 |
| --- | --- | --- | --- |
| 现在的格式 | 97.1 | 121.0 | `SharedConstants` 的 `RESOURCE_PACK_FORMAT_*`、`DATA_PACK_FORMAT_*` |
| 最后一个没有小号的格式 | 64 | 81 | `PackFormat.lastPreMinorVersion` |

现在 `assets::packs` 里写死的 `CURRENT`、`LAST_PRE_MINOR` 是资源包的，不能拿去查数据包：数据包的叠加层只写 `"formats": [48, 81]` 在 26.3 合法，按 64 查会报少了 `min_format`，好包变成坏包、启动失败。没有这个文件、不是 JSON、没有 `pack.description`、`overlays` 段写错的是 `Err`，都是 26.3 `Pack.readPackMetadata` 返回 `null` 的情况。`features` 段写错那边也是 `null`，引擎没有特性开关、不读这一段，不查。`pack` 段的格式字段不对只影响资源包的"不兼容"（`assets::packs` 现有的判断，26.3 改用 `FALLBACK_TYPE` 只读说明）；数据包兼不兼容引擎现在不查，不加。

### D4 启动时的表读一直启用的数据包

`modjar::Data<'a> { jars, below, above }`：jar 表加上放最下、放最上的必选包，各按 `Position.insert` 的次序。`From<&Jars>` 是没有包的。它有自己的 `data_files(dir)`，次序是 下面的包 → jar → 上面的包：

- `tags/` 开头的目录，每一层的文件都留着（`FallbackResourceManager.listResourceStacks`）；
- 别的目录，同一路径只留最上面的（`listResources`）。两个 jar 有同一路径时也这样；现在配方会两条都加载，这次改对。
- 放最下的包在官方的下面：别的目录里，官方 jar 有的文件不用。读不到官方 jar 时，放最下的包里 `minecraft` 命名空间的这些文件都不用，写一条警告。标签文件的 `"replace": true` 只清比它更低的放最下的包，交给各处合并之前就处理掉，官方的不受影响。

`run(mods, env, jars)` 在全部 `init` 之后、`entity::finish` 之前（它里面的 `has_loot_table` 要看得到包）调 `Finders::discover(ServerData)`，必选的分上下放进 `Data`；列不出来时 `build_all_in` 返回 `Err`，启动失败（D9）。这时 `reg()` 给的临时表里只有原版和还写在引擎里的模组的内容，没有这次模组登记的；要照自己登记的方块物品生成标签、配方的模组，登记时自己记下编号，接口注释写明。`Built` 带着这两层，`Built::install` 时装进 `modjar` 的全局（`OnceLock`，和 jar 表一样只装一次），`modjar::data()` 取。

改成读 `Data` 的：`build_all_in` 里的方块、兴趣点、群系标签，`entity.rs` 的 `read_tags`、`spawn_modifiers`、`spawn_table`、`has_loot_table`，`hooks/worldgen.rs`，`rules/jar.rs` 的 `item_tags`（"没有 jar 就不动"改成"没有 jar 也没有包"）和 `recipes`，`loot.rs::load`，`jvmbridge/src/native.rs` 的物品标签。`sim::rules::build` 的参数写成 `impl Into<Data<'_>>`，测试里传 `&Jars` 的不用改。官方目录的配方（`rules/jar.rs::official`）里，已经有同 id 文件的跳过，和战利品表现在的做法一样。

能停用的包里有这几类目录的文件时，启动写一条警告，写明编号和目录。

### D5 一个世界的数据包名单

`Packs::open(dir, saved, finders) -> Result<Packs, String>`：多一个参数，12 处调用漏不掉。`scan`、`discover` 也返回 `Result`，先列完再改名单，`Err` 时 `available` 和两个名单都是原来的（26.3 `PackRepository.reload` 也是 `discoverAvailable` 成功以后才赋值）。`available` 从按名字排的表换成有次序的列表，每一项是编号、内容（没有、路径、`Arc<dyn PackFiles>`）、`SelectionConfig`、`PackSource`。次序照 26.3 的来源次序：`vanilla` 和特性包、`file/…`（按名字）、`mod_data`、模组加的。`vanilla` 是放最下、能停用，`mod_data` 是必选、放最上，`file/…` 是放最上、来源 `WORLD`，都和现在的行为一样。

- `with_new`（`configurePackRepository`、`ReloadCommand.discoverNewPacks`）：两个名单里都没有、`source.auto` 的接在最后；然后新来的里放最下的移到最前（`ResourcePackLoader.reorderNewlyDiscoveredPacks`）。
- `rebuild`（`PackRepository.rebuildSelected`）：名单里还在的照次序，缺的必选包逐个 `Position::insert`。
- `datapack enable` 不写位置时用包的默认位置；`link` 用包的来源；模组的包没有要的特性，`missing_feature` 不拦。
- `save()` 现在靠再开一个新世界的名单来比，会多问一遍来源。改成用已经列出来的包算新世界的名单。
- 存档格式不变。名单里没有的编号照规则自动启用；名单里有、现在没有的写警告、去掉。

客户端算地形的那一份（`replica/generator.rs::installed`）也传 `Finders`，两端装一样的模组时指纹才相同。

新来的能停用的包自动启用、放在玩家自己的 `file/…` 上面：26.3 就是这样，照搬。

### D6 资源包的列表

`packswap::found() -> Result<Vec<Arc<Pack>>, String>` = 文件夹里的包 + `Finders::discover(ClientResources)` 转成的 `assets::packs::Pack`。文件夹里的坏包照旧在 `packs::discover` 里写警告、不列，只有模组加的会给 `Err`（D9）。`Pack` 多 `config`、`source_key` 两样，标题换成文本组件；文件夹里的包是能停用、放最上、没有来源装饰，和现在一样。

- "默认"当成一个必选、放最下的包参加排序，编号还是 `vanilla`。`full`、`top_first` 换成 D3 的 `rebuild`：设置里的照次序，缺的必选包按位置插。放最下的必选包插在最底，就是"默认"下面。
- `at_start` 去掉"设置是空的就返回"。`store` 比较补全了必选包以后的两份名单，没动过就不写设置、不重装。26.3 第一次打开界面点"完成"会因为设置里多出必选包的编号重装一次，这里不装：现有规格写着没变就不重新装载。
- 界面 `Choice`（`PackSelectionModel`）：`select`、`unselect` 用 `Position::insert(…, reverse = true)`（界面上最上面的在最前）；必选的不能取消；自己或旁边的是固定位置时不能移。标题用模组给的名字，说明照 `PackSource.decorate`。
- 退回：抽一个不碰显卡的 `packswap::fallback(tried, found, retreated, why) -> Next`，`first_bake`、`packs_frame`、`main.rs` 里"选了包但启动时没用上就清设置"的判断都用它。`retreated` 是这一次换包已经去掉过包没有。照 `Minecraft.rollbackResourcePacks`（NeoForge 补丁之后）和 `reloadResourcePacks`：

  | 试的是什么 | `Next` | 26.3 |
  | --- | --- | --- |
  | 有能停用的包 | `Try`：清掉设置里选的，只留必选的再试 | `clearResourcePacksOnError` |
  | 只有模组的必选包，没退过 | `Quit`：存好世界，报错退出 | `Util.throwAsRuntime`，崩溃 |
  | 只有模组的必选包，退过 | `Title`：存好世界，回标题画面，用 `resourcePack.load_fail` 作标题说明原因，外观还是换之前的 | `abortResourcePackRecovery` |
  | 一个模组的必选包也没有 | `Keep`：和现在一样，画面照旧 | 不照搬，见 D9 |

  服务器的包装不上时照旧先只去掉它，算退过一次。启动时 `Quit`、`Title` 都是启动失败：26.3 的 `Title` 在启动时会停在没有资源的标题画面，设置已经清空，下次启动就是 `Quit`，这里少绕一圈。找不到、打不开官方 jar 不算包装不上，照旧。
- 服务器要的包照旧放在 `above` 的最前面。26.3 它是固定在最上的（`DownloadedPackSource`），结果一样。

`Selection::lang` 现在只看 `minecraft` 和装着的模组的命名空间，改成看每个包自己有的命名空间（`PackResources.getNamespaces`）：包的根目录（`names()`）和每个用得上的叠加层（`names_overlay()`）取并集，照 `OverlayedPackResources.getNamespaces`，只在叠加层里有的命名空间也算。直接放在 `assets/` 下的文件不算命名空间，不合格的写警告、跳过。文件夹和 zip 里的包一起改，列命名空间要读一遍目录，只在装载时做。

`bones.rs`、`modmobs.rs` 读 `minecraft` 以外的贴图时直接问 jar 表，绕过了资源包，改成走 `packs::active().read`。

### D7 照的源码

NeoForge 26.3（`reference/NeoForge-26.3`）：

- `event/AddPackFindersEvent.java`：全部。
- `resource/JarContentsPackResources.java`：`JarContentsResourcesSupplier`、`getResource`、`listResources`。
- `resource/ResourcePackLoader.java`：`populatePackRepository`、`reorderNewlyDiscoveredPacks`。
- `patches/net/minecraft/server/MinecraftServer.java.patch`、`server/commands/ReloadCommand.java.patch`：什么时候重排。
- `patches/net/minecraft/server/packs/repository/PackRepository.java.patch`（`discoverAvailable`）、`client/Minecraft.java.patch`（`rollbackResourcePacks`）：坏包在哪里失败（D9）。

原版 26.3（`reference/原版源码-26.3`，`net/minecraft/` 下）：

- `server/packs/repository/`：`Pack`（`readMetaAndCreate`、`Position.insert`）、`PackRepository`（`discoverAvailable`、`rebuildSelected`）、`PackSource`、`RepositorySource`；`server/packs/` 的 `PackLocationInfo`、`PackSelectionConfig`、`OverlayedPackResources`（`getNamespaces`）、`OverlayMetadataSection`、`metadata/pack/PackFormat`；`util/FileUtil.normalizeResourcePath`。
- `server/MinecraftServer.configurePackRepository`、`server/commands/{DataPackCommand,ReloadCommand}`。
- `server/packs/resources/FallbackResourceManager`（`listResources`、`listResourceStacks`）、`tags/TagLoader`。
- `client/gui/screens/packs/PackSelectionModel`、`client/Options`（`updateResourcePacks`、`loadSelectedResourcePacks`）、`client/Minecraft`（`clearResourcePacksOnError`、`rollbackResourcePacks`）。

有意不照搬的：Non-Goals 4～6；编号撞上引擎自己的包（D3）；没改过就不重装（D6）；坏包报错的时机和样子有几处不同（D9「和 NeoForge 不一样的」）。

### D8 Horizon 有什么

`reference/horizon/crates/`（commit `833aa39ae`，MC 26.4.1）。能用的：

- `horizon-mod-vocab/src/client/pack_finders.rs`、`src/hooks/add_pack_finders.rs`：接口的类型。
- `horizon-client/src/game/modding/pack_finders/{mod,tests}.rs`：登记、检查、列包，和它的测试。
- `horizon-client-render/src/packs/selection.rs`：插入、补必选、界面的两列。`horizon-client-render/src/datapack/selection.rs`：数据包的挑选和分层。
- `horizon-client-render/src/pack_screen.rs`：说明后面写来源。
- `horizon-assets/src/resource_source.rs`：内存里的包、子目录、列命名空间。
- `horizon-client/src/game/administration/functions.rs`、`functions/{datapack_cmds,pack_load}.rs`：命令和重读。

和 26.3 不一样、照 26.3 写的：它不能加任意来源，包只能是模组目录；来源只有 `BuiltIn`、`Feature`；所有包按编号混在一起排；只自动启用 `file/` 的包；`hidden` 是登记时写的。

照搬的文件头写明来源。

### D9 坏包照 NeoForge 失败（「决定记录」第 2 条）

NeoForge 26.3 里什么会失败，查过源码：

| 情况 | 那边怎么走 | 失败吗 |
| --- | --- | --- |
| 模组加的包元数据读不出来：没有 `pack.mcmeta`（含 jar 里没有那个目录）、不是 JSON、没有 `pack.description`、`overlays` 或 `features` 段写错 | `Pack.readPackMetadata` 只写警告，`readMetaAndCreate` 返回 `null`；`addPackFinders` 不检查就交给 `packConsumer`，`PackRepository.discoverAvailable` 对它调 `streamSelfAndChildren()`，空指针 | 失败，整个 `reload()` 抛出去。和必选、能停用、选没选无关 |
| 回调或来源抛异常，含命名空间不是装着的模组（`Mod not found`） | 从 `populatePackRepository` 或 `loadPacks` 抛出去。`ModLoader.postEvent` 在 FML 里，`reference/` 没有它的源码，外面包成什么异常没核对 | 失败 |
| 资源包装载失败，选中的只有必选的 | `Minecraft.rollbackResourcePacks` → `Util.throwAsRuntime` | 崩溃 |
| 资源包装载失败，去掉能停用的以后再试又失败 | `abortResourcePackRecovery` | 不崩，退出世界、回标题画面、弹提示 |
| 包里某个注册表文件写错（配方、战利品表、进度、附魔、维度、结构……） | `RegistryDataLoader` 抛出，打不开世界；`/reload` 报 `commands.reload.failure` | 失败，但和包是谁加的无关，玩家的包也一样。引擎现在多数是写警告跳过，这次不改（`debt.md` 第 3 条） |
| 包里的标签、函数写错 | 写日志，跳过那一个 | 不失败 |
| 玩家放的包没有 `pack.mcmeta` 或者读不出来 | `FolderRepositorySource.loadPacks` 只交出不是 `null` 的；没有 `pack.mcmeta` 的文件夹在 `PackDetector` 里就不算包 | 不失败 |
| 模组 jar 自己的 `assets/`、`data/` | `ResourcePackLoader.packFinder` 用 `readWithOptionalMeta`，没有 `pack.mcmeta` 也行；要求单独显示的坏了记一条加载警告、跳过 | 不失败 |
| 格式版本不兼容、格式字段写错；编号重复 | 标成不兼容；后来的换掉前面的 | 不失败 |

引擎照这张表：`discover` 遇到第一个 `Err` 就停，返回一句话，写明模组、编号、原因，比如「模组 rmc_test_p 加的包 p:bad 坏了：没有 pack.mcmeta」。模组是登记回调的那个，不是编号里的命名空间。来源想自己挑掉坏包的，看一眼 `ModPack::new` 的结果、不交出来，等于那边的 `if (pack != null)`。来源里的恐慌不拦（见 Risks），要报错就交 `Err`。

在哪里报，按什么时候列包分：

| 什么时候列 | NeoForge 客户端 | NeoForge 专用服务器 | 引擎客户端 | 引擎专用服务器 |
| --- | --- | --- | --- | --- |
| 启动，资源包 | `Minecraft` 构造时 `reload()` 抛出，崩溃报告「Initializing game」 | 不列 | `hooks::load` 返回 `Err`，打印「模组加载失败：…」，退出码 1 | 不列 |
| 启动，数据包 | 不列 | `Main` 接住 `WorldLoader.load` 的异常，写「Failed to load datapacks」后退出；`--safeMode` 也先列一遍，一样失败 | `modload::load` 返回 `Err`，同上 | `modload::load` 返回 `Err`，打印「模组加载失败：…」，退出码 1 |
| 新建世界 | `CreateWorldScreen` 的 `loadResult.join()` 抛出，崩溃 | 同启动 | 回原来那一页，标题 `selectWorld.unable_to_load`，下面写原因；不留下存档目录 | `DedicatedServer::start` 返回 `Err`，打印「服务器起不来：…」，退出码 1 |
| 打开有的世界 | `WorldOpenFlows` 接住，`DatapackLoadFailureScreen`；安全模式也先 `reload()`，一样失败 | 同启动 | 同上，`world.json` 不变；命令行直接开世界的打印「世界打不开：…」，退出码 1 | 同上 |
| `/reload` | `discoverNewPacks` 抛出，`Commands.performCommand` 接住，报 `command.failed`，原因在悬停里；世界照旧跑，用原来的包 | 一样 | 报 `command.failed`，下一行写原因；名单和读进来的内容不变，日志也写一条 | 一样 |
| `datapack list` | 同 `/reload` | 一样 | 同 `/reload` | 一样 |
| `datapack enable`、`disable` | 不重新列，用上次列出来的 | 一样 | 一样 | 一样 |
| 打开资源包界面、界面重读文件夹 | `PackSelectionScreen.reload` 抛出，`emergencySaveAndCrash`：存盘、崩溃 | 没有 | 存好世界，打印原因，退出码 1 | 没有 |
| 点"完成"、进出要资源包的服务器 | `reloadResourcePacks` 里的 `reload()` 抛出，同上 | 没有 | 同上 | 没有 |
| 进别人的服务器，数据包 | `KnownPacksManager` 构造时 `reload()` 抛出，断开，`disconnect.packetError` | 没有 | 不断开：只有自己算地形用到（`replica/generator.rs::installed`），走 `State::Refused`，区块全由服务器发 | 没有 |

启动那两行拦住了一开始就坏的；后面几行只在来源后来才给坏包时走到。

引擎里的接法：

- 开世界：`session::prepare` 里的 `Packs::open` 用 `?` 往外传，那时还没动存档里的东西。新建的世界先走 `check_new`，它在建存档目录之前，加一步先列一遍数据包。`dedicated/level.rs::open` 末尾的 `engine.reload` 换成只重读、不再列包，免得世界读好了又失败。
- `/reload`：现在先报成功再重读，照 `ReloadCommand` 换过来，先列包，成了才报 `commands.reload.success`。原因那一行是红字，引擎的命令文字没有悬停。
- 存盘退出：照 `App::drawn` 的做法设 `self.error`、`el.exit()`，`App::run` 收尾的 `leave()` 存世界，`main` 打印、退出码 1。界面自己拿不到 `el`，经新的 `Cmd` 交给 `menu_cmd`。

和 NeoForge 不一样的（写这一节时定的，不在规划会话的答复里）：

1. 数据包坏了，客户端启动就失败；那边能进标题画面，但新建、打开世界、进服务器都会失败。启动时的表要在启动时读数据包（「决定记录」第 1 条），列不出来时没法往下建。表改成每个世界一份以后挪到打开世界（`debt.md` 第 1 条）。
2. 新建世界时回菜单说明原因，不崩溃：引擎新建和打开走同一条路。
3. 进别人的服务器不断开：引擎没有 known packs（Non-Goals 4），地形有退路。
4. 没有模组的必选包时，资源包装不上照旧"画面照旧"，不崩溃。玩家自己的包现有的行为不变。

## 读取路径

"到"＝模组加的包读得到，括号里是任务组。"必选的到"＝只有一直启用的包到。

模组加的包坏了在哪里报（D9）：标（3）的在启动时，客户端和专用服务器都是；标（4）的在打开世界、`/reload`、`datapack list`，地形指纹那一行在客户端进服务器时是不自己算地形；标（5）的在客户端启动、打开资源包界面、换包时。单个文件坏了照每一行现有的读法，不因为包是模组加的就不同。

### 数据

| 读什么 | 在哪读 | 现在读什么包 | 模组加的包 |
| --- | --- | --- | --- |
| 方块标签 | `sim/hooks/mod.rs::build_all_in` | jar | 必选的到（3） |
| 兴趣点、群系、实体类型标签 | `sim/hooks/{mod,entity}.rs` | jar | 必选的到（3） |
| 物品标签 | `sim/rules/jar.rs::item_tags`、`jvmbridge/src/native.rs` | jar | 必选的到（3） |
| 配方 | `sim/rules/jar.rs::recipes` | jar、官方 jar 的几个目录 | 必选的到（3） |
| 方块、实体战利品表，战利品修改器 | `sim/loot.rs::load` | jar、官方 jar 里模组登记的 | 必选的到（3） |
| 群系修改器、生成名单 | `sim/hooks/entity.rs` | jar | 必选的到（3） |
| 地物、放置地物和它们的标签 | `sim/hooks/worldgen.rs` | jar | 必选的到（3） |
| 函数和函数标签、对话框、命令用的战利品表、谓词、物品修改器、格子来源、数值提供器、进度、交易、附魔提供器 | `Packs::load` → `commands/function` | 世界启用的包 | 到（4） |
| 伤害种类、附魔和附魔标签 | 同上，重开世界才换 | 世界启用的包 | 到（4） |
| 结构、结构集、模板池、处理器、模板 | `Packs::paths` → `world/vanilla/structures.rs` | 世界启用的包 | 到（4） |
| 维度、维度类型 | `Packs::paths` → `server/world/stems.rs` | 世界启用的包 | 到（4） |
| 地形指纹 | `server/world/recipe.rs`、`client/replica/generator.rs` | 世界启用的包 | 到（4） |
| 噪声、密度函数、群系、地表规则、原版地物 | `levelgen/src/{data,feature/data}.rs` | 只有官方 jar | 不做：`datapacks` 里的包现在也到不了，要先让地形生成认数据包 |
| 世界预设 | `Registrar::world_preset`，代码里登记 | 都不读 | 不做：同上 |
| 附魔方块的官方表、村民作息、官方目录的配方 | `sim/loot.rs::enchanted_blocks`、`mob/brain_ai/schedule.rs`、`rules/jar.rs::official` | 只有官方 jar | 不做：引擎拿官方的当内置数据，哪种包都盖不了。配方和方块的表例外，包里有同 id 的就用包的（D4） |
| 引擎自带的配方 | `rules.json` | 没有 id | 不做：没有 id 就没法按路径盖，模组 jar 现在也盖不了 |
| 数据包的叠加层、`features` | `modjar/src/pack.rs` | 都不读 | 不做：所有数据包都不读，引擎也没有特性开关 |

### 资源

| 读什么 | 在哪读 | 现在读什么包 | 模组加的包 |
| --- | --- | --- | --- |
| 方块状态、模型、物品模型、贴图和 `.mcmeta`、颜色图、粒子定义 | `assets/src/lib.rs::{Jar::read, AssetIndex}` | 选中的资源包 | 到（5） |
| 界面贴图、模组界面的贴图 | `client/gui/{mod,modgfx}.rs` | 选中的资源包 | 到（5） |
| 语言文件 | `assets/packs.rs::lang` | 选中的资源包，只看 `minecraft` 和装着的模组 | 到，命名空间不限（5） |
| 骨骼模型用的贴图 | `client/bones.rs::file` | 直接问 jar | 到（5）。当场换包不换已经读过的，重开游戏才换：贴图编号记在缓存的模型里，显存里的贴图放进去就不能改，要换得连模型一起重传，这次不做 |
| 模组生物的贴图 | `client/modmobs.rs::read_texture` | 直接问 jar | 到，当场换包也换（5） |
| `geo` 模型和动画 | `modapi/client/geo_model.rs` | 直接问 jar | 不做：`modapi` 看不到 `assets`；这是模组读自己 jar 的接口，不归资源包管的文件 |
| 兼容桥的实体贴图清单 | `jvmbridge/src/render.rs` | 直接问 jar | 不做：只列 jar 里声明了哪些贴图，贴图本身走上面那几条 |
| `sounds.json` 和声音文件 | `client/sound.rs`、`audio/src/events.rs` | 官方和 jar | 不做：见「决定记录」第 3 条，欠在 `debt.md` 第 2 条 |
| `font/`、`atlases/`、`shaders/`、`post_effect/` | `assets/packs.rs::merged` 挡着 | 官方 | 不做：同上，`resource-packs`「叠放的先后」写着这一版不读 |
| 包的图标 `pack.png` | `assets/packs.rs::icon` | 文件夹里的包 | 到（5） |

## 测试手段

- 测试模组 `rmc_test_p`，放 `crates/modtest/src/testpacks.rs`，不登记方块和物品，不进 `modtest::OWN_MODS`（进了会改掉现有的名单断言）。`testpacks::with(finder, || …)` 把这次测试的回调放在线程局部里，`MOD.init` 取它登记，各测试互不影响。坏包用少了文件或写错 `pack.mcmeta` 的 `GeneratedPack`；"启动以后才坏"用一个按次数换内容的来源。
- 它的 jar 现场拼，照 `testgen::Pack` 的做法：系统临时目录，`rmc-test-` 开头，测完删。现场生成的包直接用 `GeneratedPack`。不读 `run/mods/`，全部在 CI 上跑。
- `mod-resources` 的场景测试文件叫 `mod_resources_packs.rs`，不写进现有的 `mod_resources.rs`：`tools/ci/test.ps1` 把 `mod_resources::` 整个归本机，写进去 CI 就不跑了。新名字不含 `mod_resources::`，不会被它滤掉。
- 启动时的表用 `build_all_in` 建出来不装，配方和战利品表用 `sim::rules::build`。
- 名单和命令用 `CommandGame`，加一个 `with_finders`：`with_mods` 从全局的 jar 表读，测试要给自己的。
- 资源包用 `gui/menu/scenario_resource_packs.rs` 现有的写法，不要显卡。
- 坏包的端到端两个，不截图，只看退出码和打印的字，因为 `process::exit` 和存盘退出那一段单元测试走不到：`packs:broken`（来源一开始就给坏的资源包，启动就该退出）和 `packs:breaks`（进世界以后来源才给坏的，打开资源包界面就该存盘退出）。
- 端到端的截图视图只有一个 `packs:mod`（`packs_view.rs`）：命令行是它时另外装一个给现场生成的资源包的测试模组，做法照 `fluid_play::test_mods`，平常启动没有。一个必选包把泥土换成纯红，一个能停用的包把它换成纯蓝。走真实输入：进世界截一张；打开界面截一张；选上蓝的、点"完成"截一张；取消、点"完成"再截一张。这个测试模组另外给一个带函数的数据包，试玩 `datapack` 命令时用。

## Risks / Trade-offs

- [`PathBuf` 换成 `PackAt` 碰到十几个测试文件] → 单独成第 1 组，只换形状不换行为，原有测试全过才往下走；给 `From<PathBuf>`。
- [启动时的表冻住，能停用的包在那几类上不起作用，玩家停用、启用看不出变化] → 启动写警告；「决定记录」第 1 条，欠在 `debt.md` 第 1 条。
- [一个模组的坏包让整个游戏起不来，能停用的也一样] → 规划会话定的，照 NeoForge；报错写明模组和包，玩家知道拿掉哪个。
- [装着的 jar 和移植时对照的版本不同，少了登记的目录，启动失败] → 也是照 NeoForge；报错里有包的编号，日志里另有现有的版本不同的警告。
- [现场生成的内容每次不一样，地形指纹就对不上] → 接口注释写明同样的输入要给同样的字节；对不上时照现有规则由服务器发区块，不会错，只是多发。
- [回调里用 `reg()` 查东西，启动时和打开世界时看到的不一样，两次给的内容就不同] → 接口注释写明启动那一次查不到模组登记的内容。
- [回调里恐慌或死循环] → 不拦，和模组别的回调一样。
- [来源很慢，`datapack list`、开界面会卡] → 接口注释写明会反复问，要自己留着。
- [和 `world-recipes` 都改 `rules`、`recipes`] → 一先一后合；后合的那个按 D4 的 `Data` 读。

## 决定记录

写提案时留下的三个问题，都由规划会话定，2027-01-02。三条都不改存档和协议，以后换得过来。

### 1. 能停用的数据包里的标签、配方、战利品表怎么办

26.3 里数据包按世界启用，停用以后配方马上没了。引擎的这些表一个进程只建一次、全部世界共用，`datapacks` 目录里的包现在也进不去。

**定：A，只读一直启用的包，能停用的写警告**（规划会话定，2027-01-02）。模组照自己登记的内容现场生成标签、配方，用的都是一直启用的，够用。26.3 每个世界重读一遍，这些表改成每个世界一份记在 `debt.md` 第 1 条，以后作为原版对齐的一项做。做法在 D4。

没选的：

- B：这次就改成每个世界一份。要动规则表、注册表和联机同步，配方那部分已经有别的线在做。
- C：能停用但默认启用的也读进去，玩家停用了也还在。停用不起作用，比 A 更容易误会。

### 2. 模组加的包坏了怎么办

没有 `pack.mcmeta` 时 NeoForge 把 `null` 放进列表，列包时空指针；只剩必选包还装不上时 26.3 也崩溃。

**定：B，照 NeoForge 和 26.3 失败，报错写明模组和包**（规划会话定，2027-01-02）。理由：框架的行为照原版和 NeoForge。提案原来推荐的是 A。玩家自己放的包不变，坏了还是写警告、不列。哪些算失败、每条路在哪里报在 D9。

没选的：

- A：写警告、不列或不用这个包，游戏照常。和引擎对坏的文件夹包、坏 jar 的做法一致。

### 3. 模组加的资源包里的声音、字体、图集、着色器读不读

现在所有资源包都不读这几类（`resource-packs`「叠放的先后」）。

**定：A，这次不读**（规划会话定，2027-01-02）。以后给所有资源包一起做，记在 `debt.md` 第 2 条。

没选的：

- B：这次只给模组加的包做。同一个界面里两种包不一样，以后还要再改一遍。
