# 任务

每组是一个功能：先写场景测试，再写实现和单元测试，单项测试通过后一起提交，接着做下一组。审查记录写进本目录的 `review.md`。没有标"需用户"的任务（旧存档打不开，用户已经同意）。

改 `level.rs`、`mob/mod.rs`、`step.rs`、`tick.rs` 之前先在留言板说一声。

## 1. 存档的目录和旧格式

- [x] 1.1 先读 `docs/review-and-testing.md` 的稳定性能审查必查项（动存档）。写接口：`DimensionData`、`Fail::Older`、按维度的 `Job`，测试辅助 `dimension_dir`、`level_json`。用 `git grep` 列出直接读写 `world.json` 里生物、掉落物、方块实体和 `regions/` 的测试，清单写进 `review.md`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 1.2 派子代理按 `specs/level-storage` 写场景测试：「旧格式的世界不打开」四个、「存在哪」「一个维度的文件写不了」「一个维度的 `level.json` 坏了」、「写到一半断电」两个。放 `crates/server/tests/scenario/level_storage.rs`，世界列表的也在这里（`save::list`）。要两个世界的「存了再开」「命令数据认得别的世界的生物」留到第 4 组。验证：能编译，因为没有实现而失败。
- [x] 1.3 派子代理按改掉的需求（`block-entity`、`content-registry`、`game-authority`、`world-generator`）改或删对应的测试，1.1 清单里别的测试只换路径。验证：`git diff` 里删掉的断言都对得上 REMOVED 的场景。
- [x] 1.4 实现（design.md D7）和单元测试，样本存档换写法。验证：1.2 的场景通过；`cargo test -p server`、`-p client`、`-p world`、`-p vanilla_extra` 通过。
- [x] 1.5 提交前自查，按稳定性能审查必查项过一遍。验证：每个场景有测试；中途断电（只写了一部分文件）时上一次的存档读得出来，有单元测试。

## 2. 有哪些世界

- [x] 2.1 写接口：`stems`、`WorldPreset::dimensions`、`WorldData::dimensions`、测试辅助 `pack_with_dimensions`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 2.2 派子代理按 `specs/level-set` 前两条需求写场景测试，放 `crates/server/tests/scenario/level_set.rs`：只看名单、类型和生成器的在这一组；「数据包加一个维度」里看方块的一半、「数据包拿掉了」里看方块和存档目录的一半、「两个世界的地形」留到第 4 组。验证：能编译，因为没有实现而失败。
- [x] 2.3 实现（design.md D4、D5）和单元测试：包之间谁盖谁、类型写 id 和直接写、名字不合法。验证：2.2 的场景通过；`cargo test -p world`、`-p server` 通过，原有的地形对照全过。
- [x] 2.4 提交前自查。验证：同 1.5 的前一半，`git diff` 的测试文件里没有改弱的断言。
- [x] 2.5 源码对照：派只读子代理对照 `WorldDimensions.java`、`LevelStem.java`、`WorldGenSettings.java` 和 NeoForge 的 `LenientUnboundedMapCodec.java`。验证：`review.md` 有意见和处理。

## 3. 几个世界轮流走

- [x] 3.1 写接口：`Parked`、`Game::elsewhere`、`Game::in_level`、`EditWorld::turn_to`、`Level::can_have_weather`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 3.2 派子代理按 `specs/level-set` 的「几个世界每刻轮流走」「整个服务器共用的状态」「天气」「没人的世界停下来」、「世界事件每个世界一次」的「每刻」「处理器改方块」写场景测试，放 `crates/game/tests/scenario/level_set.rs`，用内存里的平地世界；天气的放 `crates/sim/tests/scenario/level_set.rs`。验证：能编译，因为没有实现而失败。
- [x] 3.3 实现（design.md D1～D3、D6）和单元测试：每个共用的字段换得过去、嵌套的 `in_level`、中途 panic 换得回来、别的世界的生物标签不丢、别的世界里漏斗碰到的战利品箱照样掷。验证：3.2 的场景通过；`cargo test -p sim`、`-p game` 通过。
- [x] 3.4 提交前自查，按稳定性能审查必查项过一遍。验证：同 2.4。
- [x] 3.5 用 `bench_hooks` 量挖方块、爆炸、自然生成、随机刻，和 `227b81a75` 比。验证：`bench.md` 有两边的提交号和数字，差别在 4% 以内，超过的查明原因。
- [x] 3.6 源码对照：派只读子代理对照 `MinecraftServer.tickChildren`、`ServerLevel.tick`、`advanceWeatherCycle`、`tickTime`、`Level.canHaveWeather`。验证：`review.md` 有意见和处理。

## 4. 服务器开、存、关几个世界

- [x] 4.1 派子代理写余下的场景测试：1.2、2.2 留下来的，「开和关」「是不是超平坦看主世界」，放 `crates/server/tests/scenario/level_set.rs` 和 `level_storage.rs`；「世界停下来」放 `mods/cc_system_devices` 的场景测试。验证：能编译，因为没有实现而失败。
- [x] 4.2 实现（design.md D8）：`session.rs`、`dedicated/level.rs`、`StoreEdit::turn_to`，Java 桥只听主世界的。验证：4.1 除了电脑的场景通过；`cargo test -p server`、`-p jvmbridge` 通过（桥要本机 jar 的归本机那一半）。
- [x] 4.3 改方块电脑（design.md D9）。验证：「世界停下来」通过；`cargo test -p cc_system_devices` 通过。
- [x] 4.4 提交前自查，按稳定性能审查必查项过一遍（存档、关世界）。验证：同 1.5。

## 5. 划出来的区块

- [x] 5.1 写接口 `ChunkStore::reserve`；派子代理按 `specs/reserved-chunks` 写场景测试：前两个和「没有生成记录」放 `crates/world/tests/scenario/reserved_chunks.rs`，「改动存得下」放 `crates/server/tests/scenario/level_storage.rs`。验证：能编译，因为没有实现而失败。
- [x] 5.2 实现（design.md D10）和单元测试：边上的列、几片、负坐标。验证：5.1 的场景通过；`cargo test -p world`、`-p server` 通过。
- [x] 5.3 提交前自查。验证：同 2.4。

## 6. 收尾

- [x] 6.1 统一审查：功能、稳定性能各一个只读子代理，改动从提案提交算起。验证：本轮没有采纳的意见，或采纳的都不改实现。
- [x] 6.2 合最新的 main，全量测试（CI 两个 job、本机那一半）。合入 `11c046e29` 并分配协议 53.8 后，`f8b5b2fa2` 的 CI 53233362250 两个 job 通过，本机 209 个测试通过。
- [x] 6.3 端到端：release 客户端单人默认选项，世界带一个有 `rmc_test:cave` 的数据包，新建、走动、放箱子和东西、退出重进；专用服务器同样走一遍；世界列表里放一个旧格式的世界，点它。验证：`review.md` 列出每张截图和核对的点；重进后东西都在；旧格式的那一项写着原因，文件没有动。
- [x] 6.4 归档，合回 main，在留言板报提交号，合并说明写明以前的世界打不开。合并前 `openspec validate --specs --strict` 通过 252 项。
