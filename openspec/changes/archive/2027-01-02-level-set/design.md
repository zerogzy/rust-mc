# 设计

## Context

动机见 proposal.md。现状：

- `Game` 里有一个 `lv`、`mobs`、`drops`；方块在另外传进来的 `w: &mut impl EditWorld` 里，服务端是 `StoreEdit`（一个 `ChunkStore`、一份光照）。
- `Game::tick_all` 一刻里人和世界交替着走，次序见 `step.rs`。
- 别人的东西放在 `Game::others`，轮到谁就用 `Game::as_player` 换上来。
- 每个世界的身份、共用的编号、`Level::pass_shared` 在 `level-identity` 里做好了。
- 存档是一个 `world.json`、`regions/`、`generated.json`、`biomes.json`。

别的线：`item-data-accessors` 动全部读写物品的地方，`item-data-ownership` 去掉 `Level::packs`，本变更不往 `packs` 上加东西。

## Goals / Non-Goals

**Goals:** 几个世界能加载、走刻、存档、关闭；现有函数的签名尽量不变，别的线不用跟着改。

**Non-Goals:** 玩家、实体换世界；命令选维度；客户端知道自己在哪个维度；下界、末地的噪声设置（只有主世界的能用）；NeoForge 的 `neoforge:seed_override`。`minecraft:noise` 写别的设置照旧报错。

## Decisions

### D1 轮到哪个世界，就把它换上来

`Game::elsewhere: Vec<Parked>` 放别的世界，`Parked { lv, mobs, drops, beds, past, absent_mobs, empty, seat, others }`。`EditWorld` 加 `fn turn_to(&mut self, _to: Identifier) -> bool { false }`，`StoreEdit` 用同样的办法换自己的 `store`、`lights`、`centers`。

```rust
/// 把 `dimension` 换上来跑 `f`，跑完换回去。没有这个世界是 None。
pub fn in_level<W: EditWorld, R>(&mut self, dimension: Identifier, w: &mut W, f: impl FnOnce(&mut Game, &mut W) -> R) -> Option<R>
```

- 已经在上面的直接跑。可以嵌套，换回的是原来那个。
- 人留在自己的世界里：`seat` 是坐在 `Game::player` 位子上的那个人，`others` 是那个世界的别人，换世界时一起换，不然那个世界的生物会看见主世界的人。没有人的世界，位子上是个替身（编号不和任何玩家重，`present` 是假的），那个世界交给“正在处理的玩家”的东西落在它身上，每刻换一个新的。这个变更里玩家都在主世界，别的世界都是替身；`level-switch` 再按各人的维度分。
- 先换人再换共用的状态：`Level::ender` 装着正坐着的人的末影箱，得先还给他。
- `Parked` 在换的函数里穷举拆开，加了字段忘记换就编译不过，和 `Someone` 一样。
- 考虑过把 `Game`、`EditWorld` 改成按维度取：约 1200 处要改，和全部在做的线冲突。考虑过每个世界一个 `Game`：玩家、命令引擎、菜单只有一份，拆不开。

### D2 共用的状态：换世界时对换字段

`Level::pass_shared` 现在只换 `shared`。时间、天气的倒计时、规则、难度这些留在 `Level` 原处，由它一起对换：`time`、`day`、`clock`、`clock_rate`、`tick`、`game_rules`、`difficulty`、`difficulty_locked`、`default_mode`、`packs`、`maps`、`ender`、`notes`，`Weather` 的 `raining`、`thundering`、`rain_time`、`thunder_time`。

- 原计划是把它们挪进 `Shared`。那样要改一千多处 `lv.weather`、`lv.game_rules`，和别的线冲突，得到的结果一样。以后哪条线把字段挪进 `Shared`，从对换的名单里去掉就行。
- 没轮到的世界手里的这些字段是旧的，不能读。所以读别的世界一律走 `in_level`，`Parked` 的字段不公开。
- `hooks`、`threads`、`plants`、`save_dir`、`seed` 开世界时每个世界给同一份，不换。`save_dir` 都是整个存档的目录。`flat` 都照主世界的生成器设。
- `ender` 是正换在上面的那个人的，跟着人走，所以也换。

### D3 一刻的次序

照 `MinecraftServer.tickChildren`。`tick_all` 里主世界的 `LevelPost` 以后，别的世界依次：`LevelPre`、边界和天气、`world_part`、掉落物、机器、`LevelPost`，用已有的 `world_only_tick` 拆出来的那一段；函数、时间不走。`extra_tick` 补跑的刻一样。

- `begin_tick` 拆开：游戏刻加 1 只在主世界做，边界和天气每个世界做。
- 天气照 `advanceWeatherCycle`：`Level::can_have_weather`（`has_skylight`、没有 `has_ceiling`、不是 `minecraft:the_end`）为假时什么都不动，雨和雷的强度一直是 0，`is_raining`、`is_thundering` 自然是 false。
- 没人的世界停下（`emptyTime`）：每个世界数 `empty`，有玩家、`forced`、`forceloads` 就清零；满 300 以后跳过生物、掉落物和 `tick_world` 里实体和方块实体那几段。主世界也数。专用服务器原有的 `pause-when-empty-seconds` 照旧先起作用。
- 没有玩家、有 `/forceload` 的区块的世界，那些区块里的生物和蜂巢照走（原版强制加载的区块里实体照走）。`Mobs::tick_all` 没有玩家时什么都不走，不改它；另加 `Mobs::tick_forced`，生物的 AI 要有一个理着的人，给一个离哪都远、谁也看不见的。这样的世界里不生成、不放动物，怪物也不因为离玩家远而消失（`Mob.checkDespawn` 找不到最近的玩家就不管）。主世界一个人都没有时一样。
- 别的世界那一段产生的声音、粒子没有人看，丢掉。交给玩家的命令（`asks`、`open`）没有对象，也丢掉。
- `StoreEdit` 每刻对每个世界收生成好的列、换强制加载的名单、放结构带的生物。

### D4 有哪些世界

`crates/server/src/world/stems.rs`：`stems(预设或存档, packs, jar) -> Vec<(Identifier, LevelStem)>`。

- 对照 `WorldDimensions.bake`、`keysInOrder`、`BUILTIN_ORDER`，`LevelStem.CODEC`，NeoForge 的 `LenientUnboundedMapCodec`。
- 从 `Packs::paths()` 的包里读 `data/*/dimension/**.json`，后面的包盖掉前面的；同一个包里按名字排。维度类型先在包里找，再找官方 jar，再认引擎自带的 `rmc:tall`。
- 目录名会撞在一起或者跑到外面去的 id（有一段是空的、以 `.` 结尾）报错：它们在盘上和别的维度是同一个目录。
- 生成器的写法是 `{"type": …, 其余是设置}`，和 `GeneratorData` 一样。`biome_source` 照原样留在设置里。
- 数据包也可以盖掉 `minecraft:overworld`，旧世界也一样，维度类型（连同高度、天空光这些）和生成器整个照数据包的（`WorldDimensions.bake`）。存档里照旧记原来的主世界，拿掉数据包就回去。高度变了以后，落在外面的方块改动不显示，留在存档里，高度变回来又在。没有被盖掉时，存档里主世界记着的高度照旧优先，旧规矩不变（类型后来改了高度，盖好的世界不跟着变）。
- 必填的字段缺了算写错：`minecraft:noise` 的 `settings`、`biome_source`，`minecraft:flat` 的 `settings.layers`。`minecraft:noise` 直接写内容的噪声设置、别的群系来源，引擎还不支持，算建不出地形，不能悄悄换成主世界的。
- 带 `neoforge:conditions` 的维度文件，条件还不会判断，跳过并写日志；先定哪个包的文件生效，再看条件。
- `WorldPreset` 加 `dimensions: Vec<(Identifier, Value)>`，写法和数据包的 `dimension` 文件一样，自带的预设都是空的；模组能加。
- 存档的 `world.json` 加 `dimensions`：id 对着 `LevelStem.CODEC` 的写法（`{type, generator}`，原样存；`GeneratorData` 只记高度，存不下没有天空光这些），不含主世界（主世界还是 `generator`、`earth` 那几项）。存的是和数据包合起来**以前**的名单：新世界是预设的，旧世界是读到的（`server/Main.java` 的 `createNewWorldData`、`CreateWorldScreen.onCreate`、`MinecraftServer` 构造函数都是这样；最初写的「照 `WorldGenSettings.of` 存合起来以后的」不对，26.3 里没有地方调它，2026-12-31 源码对照时改正）。读不出来的下次存档就不在里面了（NeoForge 的 `LenientUnboundedMapCodec` 也是读不出来的就没了）；读得出来、只是引擎建不出地形的，和没有官方 jar 时的，照旧留着。目录都留着，再声明它时接着用。读到建不出来的跳过，写日志；数据包里的建不出来，世界就打不开（26.3 注册表读不出来也进不去）。
- 数据包和模组 jar 里写得对、只是引擎的生成器建不出地形的（比如 `minecraft:noise` 用别的噪声设置）跳过，写日志。本机装着的 Katters Structures 就带着一个这样的维度，照「写错了」处理的话装着它就一个世界也打不开；原版是能开的。
- 数据包在 `/reload` 时改了维度不管，下次开世界才算，和原版一样。

### D5 生成器按设置建

`vanilla.rs` 的工厂本来就按每个世界的设置和高度建，两份 `LOADED` 也不用改：一局里的世界用同一个 jar、同一份包，现在又只认 `minecraft:overworld` 这一种噪声设置，海平面都一样。以后加别的噪声设置（下界、末地的内容变更）时，再把海平面从 `LOADED` 的群系数据里拿出来。

### D6 命令引擎

函数、计分板、钟整个服务器一份，一刻只走一次，在主世界上。`Commands::tick` 里有两件事是按世界的：

- `sweep` 把已经不在的实体忘掉。它要看全部世界的名单，不然别的世界的生物第一刻就丢了标签。`Host` 加一个方法说"别的世界里有没有这个编号"。
- `roll_chests` 和 `notice` 用 `Level` 里排着的东西，每个世界各做一次。

存档时生物和掉落物的名单按世界的次序接起来。多个世界时命令数据另记每段的维度名和两种实体的数量。读取时按存档里的分段找回本次的编号，数据包增删或换序也不会串号。缺维度、数量不符、存档序号不符时这一段不认；不根据文件中的数量分配内存。没有分段表时只认主世界。

### D7 存档

目录见 `specs/level-storage`。`VERSION` 改成 4，`world.json`、区域文件、玩家文件共用这一个数，和现在一样。

- `WorldData` 拆成两份：`WorldData`（服务器的）和 `DimensionData`（`level.json`：`LevelData`、`drops`、`mobs`、`hives`、`inhabited`、`poi`、`border`、`forceloads`、`bare`，字段名不变）。`LevelData` 里共用的 `time`、`weather`、`packs`、`maps` 收进 `SharedLevel`，写盘时挪到 `world.json` 的 `shared` 下面。内存里 `WorldData::overworld` 放着主世界的那一份，写之前拆出来，和房主的 `split` 一样。
- 后台线程的一件活带着每个维度的那一份。先备好每个维度的 `level.json` 临时文件，再发布各维度的存档、玩家文件和 `world.json`。有 `level.json` 没写成时不发布这次的玩家文件和 `world.json`，免得箱子回到上次而玩家身上的东西已经变了。区域、生成记录、群系仍各自写，没写成的按维度记，下次再写。
- `level.json` 的备份顶替正式文件时，正式文件改名 `.unfinished` 挪开，免得下次存档把对得上的备份顶掉。
- 命令数据里的标签、分数按「第几只生物」记在 `world.json`，生物在 `level.json`，写到一半断电两边会对不上。所以每次存档有一个序号，两种文件都写上：读 `level.json` 时序号和 `world.json` 的不同就看备份，备份的对得上用备份；都对不上就用正式文件，命令数据里跟着实体的那些丢掉，写一条警告。
- 每个文件照旧先写临时文件再改名，留一份 `.bak`。
- 各维度的文件夹在同一个 `lock` 下。
- 旧格式：`open` 和 `list` 在做任何写入之前只读 `version`，小于 4（或没有）就报 `Fail::Older`。它和 `Fail::Newer` 一样不去试备份、不改名。
- 去掉读旧格式的代码：`old_regions`、`EARTH_BARE`、`players` 里从 `world.json` 拆出房主的路。`Generated::legacy` 留着：`generated.json` 坏了还要用。

### D8 开世界、存世界、关世界

`session::prepare`、`Prepared::restore`、`save`、`close` 里对每个世界做一遍，主世界最先。`share_ids` 在放东西进去之前调。`Level::brief_mobs` 抄一次，让生物在第一刻之前就知道自己在哪个维度。结构、存档记录、模组的群系标签都按世界给。

`fire_load`、`LevelSave`、`LevelUnload` 用 `in_level` 对每个世界触发。Java 桥的 `bookkeeping` 和转发给 Java 的加载、保存、卸载现在只有一个世界对象，只听主世界的，别的世界的等 `level-mods`。

没有画面的 `StoreEdit` 和同线程单人的 `WorldEdit` 都持有区块仓库和光照。把别的维度的仓库和光照放在当前 `ChunkStore` 的列表里，对换时把列表留在最外面。次世界没有玩家，加载中心为空，按自己的强制加载名单收列，收完当场结算结构，不往主世界的画面和网络送。

### D9 方块电脑

`Alive` 记着维度。没人的世界停下来以后，方块实体不走，`last` 不更新；游戏刻还在加，所以下一次检查时就过时了，但检查只在那个世界自己的世界每刻事件里做。世界每刻事件在停下的世界里照样触发（原版也是），所以会关掉；要补的是：关掉时把 `waiting` 里这台电脑的任务和声音一起去掉，世界卸载时把这个维度的都关掉。

### D10 划出来的区块

`ChunkStore::reserve(from: (i32, i32), to: (i32, i32))`，可以划几片。`generate` 遇到里面的列直接给空的一列，不进后台、不问生成器、不 `mark`；按中心加载时跳过；`far_tops` 和地物、结构要问的邻居照旧，它们不会离得这么远，不管。划在哪由用的模组每次开世界时说，不存档。

Sable 的飞船从区块 10000 开始排，约 2000 万格外。引擎里方块坐标是 `i32`，区域文件名和光照都按 `i32` 算，放得下。

## Risks / Trade-offs

- [漏换一个共用的字段] → 场景「时间只走一遍」「规则在别的世界里改」；单元测试把每个共用的字段在别的世界里改掉，回主世界逐个看。
- [换世界时中途报错退出，世界没换回来] → `in_level` 用守卫换回，和 `as_player` 一样。
- [主世界没人时方块实体 300 刻后停，和现在不一样] → 照原版；有专门的场景，改动断言的测试逐个看是不是测的这件事。
- [只有一个世界时变慢] → `elsewhere` 是空的时候只多一次判断；第 3 组做完就量。
- [存档的路径在二十几个测试文件里写死] → 先加测试辅助（`dimension_dir`、`level_json`），再逐个换，断言不动。
- [生成器读数据的缓存变大] → 只在用了不同结构的世界时多一份。

## 测试手段

- 测试数据包：在临时目录写 `datapacks/rmc_test/`，放 `testkit::pack_with_dimensions`。维度用超平坦，不要官方 jar；要噪声的那一个场景用官方 jar，CI 有。
- 样本存档 `save-v2`、`save-unknown`、`save-v3-chest`、`save-authority`：测拒绝旧格式的用 `save-v3-chest` 原样。只拿样本当现成数据的测试（认不得的名字、没有新字段的生物），样本换成版本 4 的目录写法，方块和物品不变；只测旧格式的随需求删掉。
- 基准：`bench_hooks` 和同一次的 main 比，判法照 `docs/review-and-testing.md`。
- 端到端：单人默认选项和专用服务器各走一遍，带一个有别的维度的数据包，退出重进；世界列表里放一个旧格式的世界，看它写着什么。
