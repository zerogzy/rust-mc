# Design

## Context

五件事互不相干，各改各的，查到的原件位置在 `proposal.md` 的表里。照 `docs/冲刺.md`「2026-12-25 当天的做法」做。

## Goals / Non-Goals

**Goals**：五处的行为和原版 26.3、NeoForge 26.3 一样。

旧存档不是验收条件（用户 2026-12-25：开发阶段存档变化很正常，不能用就不能用）：顺手能读的照读，不为兼容多写代码和测试。

**Non-Goals**：相邻区块的地物、坏数据包、`client-extensions` 和新接口重叠的三处、模组 jar 函数的开关、“对局域网开放”里临时开作弊。

## Decisions

### D1 按键的重复标记

`modkeys::clash` 里，上下文不重叠时只看键一样不一样；重叠时的规则不动。内置动作算“只在游戏里”，和“只在界面里”的模组按键绑同一个键时也标。内置动作之间的标法不变。

### D2 隐藏界面时的层

`walk_hud` 里 `hidden` 不再跳过层，每一层照样发画之前、画之后：

- 原版的层：只有 `sleep_overlay` 还画。
- 新方法插的层：照样调用。
- 旧方法插的层：不调用。`client-extensions` 的规格写明了隐藏时不调用旧方法的层，那份规格这次不动。`ClientContent` 加一个方法，说一个层是不是旧方法插的。

`screen_effects` 画两样东西：细雪的冰霜在原版属于 `camera_overlays`，眼前的火在 `ScreenEffectRenderer` 里。F1 时冰霜不画、火照画，有没有模组订阅都一样。

开镜瞄准现在按隐藏算。原版的望远镜不隐藏相机叠加，所以 `HudState` 把 F1 和开镜分开，开镜时冰霜照画，别的层和 F1 一样不画。

准星：隐藏时标记仍然是关的。

### D3 “允许作弊”

- `Game` 加 `allow_commands: bool`，`Game::new` 按游戏模式给初值（创造是真）。它是权威状态，以后归服务端。
- `commands.rs` 的常量 `LEVEL` 换成 `level(&Game)`：开着是 `Owners`，关着是 `All`。执行、模组指令的来源、补全都用它。
- 关着时，要权限的命令当作没有：回应 `command.unknown.command` 和指出位置的那一行，补全里不列。0 级就能用的（`/help`、`/me`、`/random` 掷点等）照常。
- 写死的 FTB Essentials 指令（`/heal`、`/god`、`/fly` 等）不看开关：`mod-commands` 的规格写着它们照旧，那份规格这次不动。记进 `debt.md`，由用户定。
- `mod-commands` 的规格里还有一句“单人游戏里玩家是 4 级”。开关打开时仍然成立；关着时以本变更为准，收尾说明里写明。
- 存档：`WorldData.allow_commands: Option<bool>`，没有时看 `player.mode` 是不是创造。保存时总是写。
- 界面：`Menu.cheats: Option<bool>`，`None` 是没动过。按钮在游戏模式下面 28 格处。按一下变成现在显示的反面。重新创建时带上原来世界的值。
- 世界列表：开着的在游戏模式后面加“，允许命令”（`selectWorld.commands`）。

### D4 虚空

`Column::get` 在最低高度以下返回空气。靠“读到基岩”的地方逐个这样处理：

| 地方 | 现在 | 改成 |
|---|---|---|
| `mesh.rs` `mesh_one` 的 `deep` | 最底下的区段全埋着时没有网格 | 最底下的区段总有朝下的面，不跳过 |
| `mesh.rs` 边框 | 下面一格是基岩 | 是空气，朝下的面出得来 |
| `stream.rs` `light_at` | 最低以下是全黑 | 用最低一层那一格的光（原版 `SkyLightSectionStorage` 往上找最近的一层） |
| `light.rs` `ColumnLight::get` | 存的范围以下是全黑的暗格 | 世界最低以下同上，实心地底仍然是暗格 |
| `lod.rs` | 最低以下当基岩，远景没有底面 | 不变。远景在视距外，从虚空里往上看时缺底面，记进 `debt.md` |
| `ships.rs` `Cols::section` | 最低以下是整块基岩 | 空气；掉出世界的船拆掉 |
| 石油、流体、红石、长东西的（`petroleum.rs`、`fluid.rs`、`level.rs`、`grow.rs`、`food/`、`place.rs`） | 先查 `min_y` 再读 | 已经自己挡住的不动，没挡的照原版读到空气 |

掉出世界（`y < min_y − 64`，`LevelHeight::void`）：

- 玩家：`Player` 每刻已经有这段，创造也受伤，不用改。
- 生物：`Mobs::tick` 最后现在直接移除；改成对每只活着的打 `hurt_from(4.0, Cause::Void)`，受伤冷却照旧管用。稻草人不吃一般伤害，直接移除。
- 掉落物、落下的方块、矿车、抛射物等：直接移除。已经有的（盔甲架、奶桶、抛射物）不动，写死 `-64` 的换成按世界高度算。
- 所在的列没加载的不动，免得读档时掉没。

### D5 种子

- 新文件 `crates/world/src/seed.rs`：`parse(&str) -> Option<i64>`（空的是 `None`）和 `random() -> i64`。放 `world` 里是因为界面和以后的服务端都要用。
- `trim` 去掉两头小于等于 U+0020 的字符，和 Rust 的 `str::trim` 不同（全角空格不去）。
- `Long.parseLong` 认 `+5`、`-5` 和各种文字的十进制数字（全角“１２”），逐个 UTF-16 单元判断，所以基本平面以外的数字不认。十进制数字的零点表从 Java 25 的 `Character.digit` 导出。
- 界面、`NewWorld`、`Config`、`Opened`、`Info`、`WorldData`、`GeneratorData::terrain` 的种子都是 `i64`。`Level::new`、`Mobs::new` 收 `u64`，用 `seed as u64`。
- 老存档的种子是 0～2³²−1。以前 `u32 as i64`、`u32 as u64` 都是补零，读成 `i64` 以后再转，数一样，不用写兼容代码。
- 真实地球和超平坦的地形不看种子。
- `--seed` 也收 64 位。

### D6 对照数据

- `parseSeed`：在 `tools/种子导出/` 用官方 jar 跑，写到 `crates/world/tests/data/seed/seeds.tsv`，每行是输入（逐个 UTF-16 单元的十六进制）和结果。
- 超过 32 位的种子：`tools/地形导出` 导出过种子 −4172144997902289642 的九个区块（`crates/levelgen/tests/data/chunks.zip`），直接用。

### D7 试玩视图

新文件 `crates/client/src/parity_play.rs`，都走真实的按键和点击：

- `parity:create`：点开新建世界界面，点作弊开关，在世界页的种子框里打超过 32 位的数，再换成一串字。
- `parity:keys`：装一个有两个同键按键的演示模组，打开按键设置页。
- `parity:f1`：演示模组插一层，按 F1，截图。
- `parity:void`：临时存档里的超平坦世界，挖穿最底下一层，掉下去直到死。

## Risks / Trade-offs

- 生存模式的老存档打开以后没有命令权限，界面上改不了，因为原版也只能在“对局域网开放”或新建时开。引擎没有局域网，记进 `debt.md` 由用户定。
- 每列多一个最底下的区段网格 → 收尾跑一次 `--bench`；慢到 1.5 倍以上就在相机高于地底时剔掉。
- 和 `earth-mod` 撞同一批代码 → 种子放最后做，开工前先合 main。
