# 设计

## Context

动机见 proposal.md。现状：

- `Level::new(seed)` 不带身份；维度类型只有 id 和高度（`crates/world/src/generator.rs`），在 `Terrain::stem()` 里。
- `Mobs`、`Drops`、`object::Keys` 各有自己的 `next_id`，从 1 数起。
- 附件的持有者是世界、玩家、方块实体、生物。改世界的代码手里只有 `Edits`（里面有 `&mut Level`），够不着 `Game`。
- 后面的 `level-set` 照定好的做法：`Game` 里放着正在走的那个世界，别的换进换出。

别的线在动 `level.rs`：`item-data-accessors` 改读写物品数据的写法，`item-data-ownership` 去掉 `Level::packs`。本变更不碰 `packs`。

## Goals / Non-Goals

**Goals:** 加字段、加方法，现有函数的签名不变，别的线不用跟着改。

**Non-Goals:** 天气、时间、游戏规则、难度这些服务器共用的字段留在 `Level` 原处，`level-set` 再挪进 D3 的 `Shared`：现在挪要改几百处，只有一个世界时没有好处。

## Decisions

### D1 维度类型照 26.3 `DimensionType`

对照 `net/minecraft/world/level/dimension/DimensionType.java` 的 `createDirectCodec`、构造函数里的校验、`MonsterSettings.CODEC`、`Skybox`，以及 `CardinalLighting.Type`。

- `DimensionType::from_json(id, &Value)` 读数据包的写法；`DimensionType::new(id, min_y, height)` 留着，别的字段取原版主世界的值，`rmc:tall` 和测试用它。
- `monster_spawn_light_level` 用 `levelgen` 里已有的 `IntProvider`（26.3 的 8 种都认，带范围检查），给它加一个公开的读法。
- `infiniburn`、`timelines` 存成写着的那几个名字（`#标签` 或 id），用到时再查。`attributes` 原样存 JSON，`dimension-look`、`dimension-rules` 用到哪项解析哪项。
- 类型不再是 `Copy`（有 JSON 和列表），`Level` 里放 `Arc<DimensionType>`。
- 有意不照搬：总高上限 2048（列最多 128 个区段，现有的限制）。
- 存档照旧只记维度类型的 id 和高度。读档时 `minecraft:overworld`、`rmc:tall` 都走 `new`，得到同一份字段；数据包的维度类型由 `level-set` 按 id 从注册表取。

### D2 `Level` 的身份是两个字段

`Level::dimension: Identifier`、`Level::kind: Arc<DimensionType>`，默认是主世界，`Prepared::restore` 按 `terrain.stem()` 设 `kind`。不改 `Level::new` 的参数：测试和工具里有几百处调用。

事件上下文的 `hooks::World`（时间、天气）加 `dimension`，默认主世界；生物那边由 `Level::brief_mobs` 每刻抄进 `Mobs::dimension`（和规则、世界边界一样），`world_of` 再抄过去，不加进 `Env`：十来个测试写全了它的字段。放在 `World` 里而不是 `Sources` 里：生物的事件没有 `Level`，`World` 是每条路都给的。`incontrol` 单元测试里 3 处写全字段的 `World` 补上 `..Default::default()`，断言不变。

`Ctx`、`CommandSource` 加 `dimension()`；`LevelTick`、`TaskCx`、`EditCx`、`LevelCtx`、`BlockCtx`、`BlockView` 从 `edits.lv` 取。

世界出生点的包照旧写主世界：26.3 的出生点是整个服务器一份，自己带着维度（`MinecraftServer.getRespawnData`），不是玩家所在的维度。让它能在别的维度留给 `level-switch`。

命令里写死的主世界（`execute if dimension`、`forceload`、`setworldspawn`）留给 `level-commands`。

### D3 服务器共用的数据：`Level::shared: Box<Shared>`

```rust
/// 几个世界共用的，跟着正在走的那个世界。
pub struct Shared { pub attachments: Attachments }
```

- 换世界时 `Level::pass_shared(&mut self, to: &mut Level)` 交换两个指针。
- 考虑过放在 `Game` 里：模组手里只有 `Edits`，要给几十处上下文加参数。考虑过 `Arc<Mutex<_>>`：每次读都要上锁，而且拿着锁再调进引擎会卡死。
- `Holder::Server`、`Ctx::data`、`Cmd::SetData` 认它；`BlockCtx::server_data`、`LevelCtx::server_data`、`CommandSource::server_data` 照对应的 `level_data`。`DamageBus` 和世界的附件一样抄一份，只在有人订阅时。
- 客户端手里的影子世界有自己的一份空的，和世界上的附件现在的情况一样；不发给客户端。
- 存在 `WorldData` 顶层的 `server_data`，可缺省，没有就不写。

### D4 编号：可以共用的计数器

`sim::ids::Ids` 是 `Arc<AtomicU32>` 的包装，`next()` 给下一个。`Mobs`（生物、投射物各一个）、`Drops`、`object::Keys` 用它代替自己的数字；`Mobs::share_ids(&Mobs)` 等把计数器换成对方的那个，在放东西进去之前调。倒下的树的 `Level::next_timber` 不换：它只在一个世界里分得清就行，对外的编号由 `Keys` 发。

- 不用全局的 `static`（原版的 `ENTITY_COUNTER` 是）：一个进程里有几个服务器和几百个测试，全局的会让编号不确定，也违反 `global-state` 规格。
- 三类编号不合成一套：协议和命令里本来就分着，合起来要改协议。
- `Mobs::restore` 靠编号连续来还原"拴在第几只身上"。世界一个接一个走，放回来的中间没有别的世界插进来，仍然连续；场景"读档放回来的也不重"守着。

### D5 三个模组搬到服务器上

- 精妙背包：`StoreKey` 的读写从世界换成服务器。原模组的 `BackpackStorage` 固定放在主世界的 `getDataStorage()` 里，整个服务器一份。
- FTB Essentials：`warps`、`kits` 换成服务器（原模组的 `FTBEWorldData.instance` 按 `MinecraftServer` 建，整个服务器一份）。
- 方块电脑（原模组的 `ServerComputerRegistry` 在 `ServerContext` 里，整个服务器一份）：`Alive` 记下所在的维度。世界每刻只看自己的电脑过没过时；电脑线程的时钟只在主世界走一次；线程要办的活按电脑所在的维度排队，轮到那个世界时办，声音也一样。

别的挂在世界上的附件（`farmers_dislikes`、`refurbished_furniture`、`incontrol`、`pointblank`）是按位置的或本来就属于那个世界，留着。

## Risks / Trade-offs

- [漏了交换 `Shared`，另一个世界看到空的背包] → 只有 `pass_shared` 一个入口，`level-set` 在换世界的函数里调；场景"换一个世界还是同一份"守着。
- [原子计数比普通加法慢] → 只在生成实体时用，一次一个；用 `bench_hooks` 的自然生成、挖方块和改之前比。
- [`Ctx` 多带一个 id] → 多抄十几个字节，同一次基准里看。
- [和物品数据那条线冲突] → 改 `level.rs`、`mob/mod.rs` 之前在留言板说；加的字段放在结构体末尾。

## 测试手段

- 两个世界的场景：直接建两个 `Level`、`Mobs`、`Drops`，用 `share_ids`、`pass_shared`。不需要第二个世界能走刻。
- 官方 jar 的维度类型：`assets::find_jar`，CI 有这个 jar，找不到就失败，不进本机清单。
- 玩家看不出区别，没有新的截图视图；收尾跑一次单人默认选项的客户端和专用服务器，确认能进世界、背包和传送点能用。
