# 设计：earth-mod

## Context

- `ChunkGenerator`、`WorldPreset`、`LevelStem`、`Registrar::{chunk_generator, world_preset}` 已经有了（`vanilla-terrain`）。真实地球是 `world::terrain_gen::Planet`，靠 `ChunkGenerator::planet()` 把经纬度、比例尺、河海数据漏给染色、远景、地图。
- `client` 直接用 `earth::`：选地点、地图的边界和下载、标题以外的下载提示、出图工具。
- 真实地球的世界在存档里是 `terrain: "earth-2"` 加 `earth: {lat, lon, scale}`，不写 `generator`。
- 不带 `--earth`、不读存档的自测和跑分，现在走的是超平坦（代码里 `None` 就是超平坦），不是真实地球；"默认是真实地球"只在新建世界界面里。真实地球的跑分一直是写明 `--earth 30.25,120.15` 跑的。
- `terrain-features` 还没合回，它给 `ChunkGenerator` 加了 `cover`，也改 `lod.rs`、`terrain_gen.rs`。`authority-split` 在改 `session.rs`、`main.rs`。

## Goals / Non-Goals

做的见 proposal。不做：改真实地球地形的行为；把引擎自带的矿、气候带、树形搬走（D8）；原版世界的出生点、生物名单、远景提速。

## Decisions

### D1 模组和名字

- 模组 id `real_earth`，crate 在 `mods/real_earth/`。不是移植来的，没有原 modid 可用；不叫 `earth`，免得和别人的模组撞名，也和原来的 crate 名分得开。
- 生成器类型和预设都叫 `real_earth:earth`。维度类型还是底层的 `rmc:tall`（0 到 2047，超平坦也用它）。
- 默认设置 `{lat: 30.9, lon: 103.6, scale: 5.0}`，不变。
- 模组只依赖 `modapi`（加自己的下载、解压库）；不够用的在 `modapi::generator` 里加重新导出。

### D2 别名

| 这里 | 照的原件（NeoForge 26.3） |
|---|---|
| `Registrar::chunk_generator_alias(from, to)`、`world_preset_alias(from, to)` | `DeferredRegister.addAlias` |
| `Registry::add_generator_alias`、`add_preset_alias` | `BaseMappedRegistry.addAlias` |
| `Registry::resolve_generator`、`resolve_preset` | `BaseMappedRegistry.resolve` |

规矩照 `BaseMappedRegistry`：`from` 等于 `to` 时什么也不做；同一个 `from` 指向两个不同的名字报错；绕成圈报错；查的时候名字本身登记过就用它，没有才看别名，可以接好几层。`from` 能是任何命名空间。

`real_earth` 登记 `rmc:earth` → `real_earth:earth`（生成器和预设各一条）。`Registry::create`、`preset`、`has_generator` 都先解析别名，造出来的 `Terrain` 记的是新名字。

### D3 存档

格式不变。真实地球的世界读进来，`earth-2` 加经纬度换成一份 `GeneratorData`：预设和生成器都写老名字 `rmc:earth`，设置是经纬度和比例尺；往后和别的预设走同一条路。写回去时，生成器是 `rmc:earth` 别名指向的那个，就仍然写成 `earth-2` 加 `earth`，`bare` 也照旧。

不改成写 `generator`：那样旧版游戏打不开新存的世界，也没有换来什么。代价是 `save.rs` 里留着一小段认识这个旧写法的代码。`client` 里别的地方不再有 `EarthData`：`NewWorld`、`Config` 换成"预设 id 加可缺省的设置"，`Opened`、`Info`（会话）去掉这个字段，存的时候从地形的 `LevelStem` 取。

没装模组：`rmc:earth` 解析不到，`save::open` 在读区域文件之前返回错误，说明缺 `real_earth`；世界列表里标成打不开。不写任何文件，不留 `.bak`、`.damaged`；从别处拷来、还没有 `lock` 的，也不建 `lock`（先读一遍 `world.json` 再上锁）。

### D4 新建世界的选项

| 这里（`modapi::client::preset_editor`） | 照的原件 |
|---|---|
| `ClientRegistrar::register_preset_editor(预设 id, 编辑器)` | NeoForge `RegisterPresetEditorsEvent.register` |
| `trait PresetEditor { create_edit_screen(&设置) -> Box<dyn EditScreen> }` | 26.3 `PresetEditor.createEditScreen` |

原版点"自定义"按钮另开一个界面；现在的选地点就排在"世界"页里，玩家看到的不改，所以 `EditScreen` 给出的是一组控件（按钮、输入框、文字，坐标相对页面中线和选项区顶边），由新建世界界面摆在原来的位置。按下、改字交给它，`settings()` 返回 `None` 表示没填对、不能创建。有编辑器的预设不显示种子框，和现在一样。没有编辑器的，"自定义"按钮照旧是灰的。

同一个预设登记两次，后一个顶掉前一个（NeoForge 就是 `put`）。

"重新创建"把存档里的设置交给 `create_edit_screen`。

### D5 地图的数据来源

地图的边界、经纬度、比例尺、底图、地名、数据出处都只有真实地球有。原版和 NeoForge 没有对应的东西，名字自己起：

`ClientRegistrar::register_map_source(生成器 id, fn(&设置) -> Box<dyn MapSource>)`，放 `modapi::client::map_source`。

`MapSource`：`edges`（世界的四条边）、`meters`（一格几米）、`lonlat`、`block_of`、`base_tile`（底图的一块）、`places`（地名）、`credits`（数据出处）、`low_priority`（包住一次画图，里面要的数据排到后面下）。

放在客户端而不放在 `ChunkGenerator` 上：底图 14 MB、地名 0.4 MB，服务器用不着。没有登记的生成器，地图和现在的超平坦、原版世界一样。

### D6 区块生成器的可选方法

`ChunkGenerator` 去掉 `planet()`，换成都有默认实现的：

| 方法 | 用在哪 | 原来 |
|---|---|---|
| `cover(…, overrides)` | 远景和地图细的几级的树冠 | `terrain-features` 已经加了 `cover`；真实地球要按砍掉的树一棵棵去掉，所以把玩家改过的地表也传进去，"改过就没树"那一步挪到原版生成器里 |
| `climate_tint(origin, texel, size)` | 草、树叶、水的颜色图 | `tint::area` |
| `forests()`、`forest(x, z, ground)` | 地图粗的几级：一共有哪几种树林、各长什么树；这一格是哪种、多密（要读气候和地表，数据在生成器手里，所以不放进 `MapSource`）。给了的，粗的几级按疏密掺颜色；没给的照 `cover` 画 | `flora::zone`、`density`、`species` |
| `loading()` | 脚下没生成时的提示：断没断网、还有几个文件 | `earth::net` |
| `spawn_angle()` | 新世界的出生朝向 | `session.rs` 里写死的朝西 |

换世界时丢掉没开始的下载（原来 `session::open` 里直接调）：模组在造生成器时和 `LevelUnload` 事件里自己做。

飞行时的预取 `prefetch` 现在只对真实地球调，改成都调；别的生成器用默认的空实现，没有变化。

### D7 颜色

`Visuals::tints`（每种柯本气候的草、树叶颜色）烘焙时从颜色图取。`Visuals::colormaps` 里就有同样的颜色图，模组自己取，结果和烘焙出来的逐个相同（测试对照），`Visuals::tints` 去掉。

### D8 留在底层的

- `worldgen::bands::BandFeatures`：没有群系、按气候带分地物的生成器放自带的矿和模组地物的入口（新加）。规则表里面的东西不开放，模组只调它。
- `ore.rs`：引擎自带的矿。只有真实地球放它，但 `mod-worldgen` 的 `remove_features` 靠它的行号认自带的矿，搬走要先给"生成器自带的地物"设计接口。记 `debt.md`。
- `climate::Band`、`Climate`：生物、天气、模组地物都用，原版世界也归到这五个带。
- `trees.rs`、`branch.rs`：枝干方块和树形，树苗长大用。
- `terrain_gen::biome`：沉浸工程矿脉的群系标签，`sim` 用，生成器用 `biomes()` 给。
- `Ground::cover`：地面类别的编号，地图的地貌名用它；是通用字段，真实地球填卫星地表图的类别。
- `terrain_gen::layered`（按每格地面堆出一列）、共用的石头区段：超平坦也用，开放给模组。
- `rmc:earth`、`earth-2` 这几个旧名字，只在 `save.rs` 和 `--earth` 参数里。

### D9 默认预设和要写明预设的地方

- 注册表自带的次序改成 `minecraft:normal`、`minecraft:flat`，第一个是默认的；模组的排在后面，`real_earth:earth` 是第三个。
- `NewWorld::preset` 必填。`Config::preset` 必填：自测和跑分原来什么都不带时是超平坦，由 `main.rs` 解析参数时写明成 `minecraft:flat`，所以展示清单的 16 个视图和不带参数的 `--bench` 不变。
- `--earth 纬度,经度` 留着，等于 `--world-preset rmc:earth` 加设置。`terrain:*` 视图照旧默认 `minecraft:normal`。真实地球的跑分照旧写 `--earth 30.25,120.15`，和以前可比。
- 测试：`scenario_world_generator`（client、world、sim 三份）里默认和次序的断言按新规格改；用 `earth: None, preset: None` 当超平坦的（`content_registry`、`incontrol_rules`、`mod_events`、`mod_payloads`、`vanilla_commands`）写明 `minecraft:flat`；用平地代替地球数据的（`mod_worldgen_save`、`world_generator`、`sim` 和 `world` 的 `mod_worldgen`、`terrain_unchanged`）改用模组里的替身。
- `--map-bake`、`--map-world` 两个出图工具照旧，经注册表建地形。

### D10 测试替身

`real_earth::stub`：地面、气候固定的平地，其余走真实代码，从 `Terrain::stub` 搬来。经存档打开的测试用线程内的开关让工厂函数造替身，从 `save.rs` 的 `stub_for_test` 搬来。都标 `#[doc(hidden)]`。`world`、`sim`、`client` 用 `dev-dependencies` 引它；`world` 里用到它的单元测试挪到 `tests/`（单元测试会编出两份 `world`）；跑分程序 `bench_worldgen` 里用到它的那一项挪到模组的 `examples/bench_features.rs`。

`client` 的测试在一个进程里跑，有的要装着模组、有的要没装，全局注册表又只能装一次，所以加 `world::generator::set_for_thread`：本线程的 `installed()` 改成返回给的那份，只给测试用。

### D11 搬的次序

先开口子、再搬文件、最后改名字和默认值，每一步都能单独构建，搬文件的提交只改路径：

1. 建 `mods/real_earth`（先依赖 `crates/earth`），选地点的编辑器搬过去，挂在老名字 `rmc:earth` 上。
2. 地图的数据来源；`world.bin`、`places.tsv` 单独一个提交搬。
3. （等 `terrain-features` 合回）`ChunkGenerator` 的可选方法，去掉外面对 `planet()` 的使用。
4. `crates/world` 里先把真实地球拆进自己的文件（纯搬动），再开放模组要用的函数。
5. `crates/earth` 搬进 `mods/real_earth`；拆出来的几个文件跟着搬，同一个提交里改登记，不然编不过。
6. 别名、存档、缺模组的提示。
7. 默认预设换成 `minecraft:normal`。等 `vanilla-spawn`（原版世界照原版找出生点）合回 main 再换，单独一个提交；还没合回就先做收尾里别的事。

## Risks / Trade-offs

- 真实地球悄悄变了 → 平地替身的逐方块哈希（`terrain_unchanged`）全程不改；搬之前用本机缓存的地球数据在几个地方记一份列、远景、颜色图的哈希，搬完再比。
- 和别的会话撞文件 → `main.rs`、`session.rs` 只改必须的几行，每组开始前合 main。
- `modapi` 开放的东西多了 → 集中在 `modapi::generator`，写明是给生成器用的。
- 跨 crate 以后内联少了，生成变慢 → thin LTO 编 release，收尾和 main 对照跑分。

## Migration Plan

存档不改。要撤掉就回退合并提交，期间建的世界都还能开。

## 等用户定的

1. 真实地球模组默认装着（规划会话的假设）。
2. 默认预设现在就换成原版（规划会话的假设）；出生点由 `vanilla-spawn` 先补上。
