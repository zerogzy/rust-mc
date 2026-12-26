## Context

- `Jar::read` 是读原版资源的唯一入口，先看编进程序的叠加文件（`EXTRA`，九个 `.bin`，第一个是 `packs.bin`），再看官方 jar；别的命名空间去模组 jar 里读。`AssetIndex` 另读资源库里的大图和声音。
- `load_assets` 启动时在后台线程烘焙一次：外观表放进 `world::visual` 的 `OnceLock`，精灵表放进 `entities::SPRITES`，粒子放进 `particles::KINDS`，贴图和材质交给 `Renderer::new`。
- `visuals()` 返回 `&'static`，九十来处在用，有的在工作线程里（网格化、小地图）。
- `Streamer::remesh` 能把加载着的区段网格全部重做。

原版规则（26.3）：`FolderRepositorySource`、`PackRepository`、`PackSelectionModel`、`PackSelectionScreen`、`TransferableSelectionList`、`PackCompatibility`、`OverlayMetadataSection`、`Options.updateResourcePacks`、`Options.loadSelectedResourcePacks`。资源包格式是 97.1。

## Goals / Non-Goals

**Goals:** 底层回到官方贴图；资源包照原版选、照原版叠；点"完成"当场生效。

**Non-Goals:**

- 编程艺术、高对比度两个内置包（贴图在资源库里，另有一个辅助功能开关连着），记 `debt.md`。
- 包里的着色器、字体、`sounds.json`。着色器和原版的渲染管线绑在一起，这里没有对应的东西。
- respackopts 这类要另装模组才有的写法。Fresh Ores 当普通资源包用时，表现是原版不装 respackopts 时的样子。
- 服务器发的资源包、世界自带的资源包。

## Decisions

### D1 叠放的先后

从上到下：选中的资源包（列表里靠上的优先）→ 模组 jar → 底层的叠加文件 → 官方 jar。照原版：文件夹里的包默认插在最上面，用户的包能盖住模组和原版。叠加文件是还没搬出去的模组内容，等于原版里"模组自带的资源"，所以在资源包下面。

选中的包放在 `assets::packs` 的全局表里（`RwLock<Arc<[Pack]>>`），`Jar::read`、`AssetIndex::texture`、`AssetIndex::read` 先问它。不改这几个函数的签名，调用方不用动。只在换包时写。

测试各自要不同的包时，给 `Jar` 加 `with_packs`（和已有的 `with_mods` 一样），不碰全局表。

### D2 认包

照 `PackDetector`：文件夹里有 `pack.mcmeta` 的，或文件名以 `.zip` 结尾、里面能读到 `pack.mcmeta` 的。编号是 `file/<文件名>`，标题是文件名，说明是 `description`（文本组件取纯文字加颜色码）。`pack.mcmeta` 坏了的打一条警告、不列出来。

兼容判断照 `PackCompatibility.forVersion`：包声明的格式范围的上限小于 97.1 是"旧"，下限大于 97.1 是"新"。范围照 `PackFormat.IntermediaryFormat.validate` 读：`min_format`/`max_format`，没有时用 `supported_formats`、`pack_format`；小数按整数读（Fresh Ores 的叠加层写的 97.1 是 97）。校验不过的退到只读说明，算"未知"；`overlays` 校验不过的整个包不列（`Pack.readPackMetadata`）。

`.mcmeta` 只认和贴图同一层或更靠上的（`FallbackResourceManager`）；语言文件各层合并；`sounds.json`、图集、字体的定义也是合并的，这一版不从包里读，不让它们整份盖掉官方的。`filter`（藏掉下面的包的文件）没做，记 `debt.md`。

叠加层照 `overlaysForVersion`：条目的范围包含 97.1 的都用，写在后面的盖前面的，最后盖住包的根目录。

读文件不区分操作系统的大小写规则：文件夹里的包按给的名字原样找。名字里有 `..` 的一律找不到。

### D3 外观表能换

`VIS` 从 `OnceLock<Visuals>` 换成 `world::swap::Swap`（里面是 `AtomicPtr`）：`set` 照旧是先到的算数（启动时、测试里用），`replace` 用 `Box::leak` 一份新的换掉指针、版本号加一。换包时外观表最后换，别的表先换好，见到新版本号的就能读到新表。`visuals()` 仍返回 `&'static`，九十来处调用不用改；工作线程手里拿着旧的也一直有效。

代价是旧的一份不释放。一份几十 MB，只在玩家换包时多一份；为它在每次读时加引用计数不划算。实测一份多大写进 `bench.md`。

`SPRITES`、`KINDS`、`CROSSHAIR` 同样换法。各处按层号记的 `LazyLock`、`OnceLock` 缓存（`FLARE_ART`、`INCENSE_ART`、`ART`、`conveyor`、`pipe`、`blockitem`、`mekdyn`、`gui/preview.rs`、小地图的 `Looks`）改成记着外观的版本号 `visual::version()`，不一样就重算。

### D4 换包的次序

点"完成"、列表真的变了才换（`Options.updateResourcePacks`）：

1. 设好选中的包，存设置，后台线程跑一遍 `load_assets` 的烘焙，画面照旧。显示一行"正在换资源包……"（原版是盖住全屏的载入画面；这里不挡，世界照走）。
2. 烘焙好以后在主线程一次做完：停下网格化的派活、等手上的活收完 → 换外观表、精灵表、粒子表，版本加一 → 显卡空闲后换地形贴图、材质、模型四边形、大图、准星 → 清掉旧网格，`Streamer::remesh` 重做 → 界面图标、小地图、气候颜色图作废。
3. 从换上到重做完，近处会有一小会儿没有网格。原版也是全部重做。

先等收完再换，是因为网格里存的是材质编号：旧编号的网格配新材质表会画错。烘焙失败（包坏了）时照原版：退回一个包也不选，打警告，再烘焙一次。

远景瓦片和船的网格也记着材质编号，一起停、一起重做。光影包是照外观的编号编的：换之前先关掉，换好以后照原来的选择重编。在飞的粒子记着层号，清掉（原版重载贴图时也清）。

这些不跟着资源包走，启动时取一次、一律用官方的：天空贴图（取到 `shaders/vanilla/`，光影模块也读它）、玩家默认皮肤。生物的贴图和模型来自 `mobs.bin`，不经过 `Jar`，也不跟。都记 `debt.md`。

### D5 界面

照 `PackSelectionScreen`、`TransferableSelectionList` 的位置、大小和点法：两列各宽 200，中间隔 30；一行高 36，左边 32×32 的图标，图标上的箭头：没选的整块是"选中"，选中的左半"取消"、右上"上移"、右下"下移"。不兼容的底色是红的，点选中时先问一句。右列一开始最下面是"默认"：不能取消，能上下移（照 `ClientPackSource.VANILLA_SELECTION_CONFIG`：必选、默认在最下、位置不固定）。排在"默认"下面的包盖不住官方的文件，只有官方没有的文件才用得上。

新包放在自己的文件 `gui/menu/packs.rs`；`pages.rs` 里只加一页。文件夹每秒看一次有没有变，变了就重读。拖文件进窗口照原版问一句再复制进文件夹。

从设置页和暂停菜单的设置页都能打开，换包时世界可以开着。

### D6 Fresh Ores 的记号

着色器里 252、253、200 的判断整段删掉，`bake.rs` 里把这三个值当不透明的那一处也删掉，原版没有。装上 Fresh Ores 时，用了这几个透明度的物品照原版当半透明画。`display_context` 分背包和手持的样子是原版自己的写法（望远镜、三叉戟），留着；`qflag::INSIDE_OUT` 是反着的盒子靠背面剔除，原版一样，也留着。

### D7 透明度门槛

`terrain.wgsl`、`entity.wgsl` 的 `fs_glass` 从 0.01 改成 0.1。光影包那条路的门槛由包自己定，不动。

## Risks / Trade-offs

- [换包时漏掉一处按层号记的缓存，会画成别的贴图] → 全仓搜 `OnceLock`、`LazyLock` 逐个核对，结果列进 `review.md`；视图里换包以后截图检查。
- [贴图层数变了，显卡上的数组要重建，绑定它的描述符都要更新] → 只有地形、实体、图标三处用；换之前等显卡空闲。
- [「搬出底层」的会话同时在动 `assets/src/lib.rs` 的 `EXTRA`] → 资源包的代码放新文件 `assets/src/packs.rs`，`lib.rs` 只加三处转发、去掉一个 `include_bytes!`。
