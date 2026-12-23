# Tasks

每组是一个功能。组内先写接口定义（函数体 `todo!()`），派子代理写场景测试，再写实现和单元测试；单项测试通过后一起提交，接着做下一组。失败的场景测试不单独提交。审查记录写进本变更目录的 `review.md`。标"需用户"的任务，要先经用户同意或由用户完成。

本变更在三天冲刺里做，例外和几个会话同时做的规矩见 `docs/冲刺.md`（和本文件对不上时以它为准）：不排源码对照、逐组跑分、测波动；不派审查子代理，任务做完主代理自查一次；测试子代理一个只做一件事、可以同时派几个；全量测试和端到端过了不等用户确认，直接归档合回 main；锁文件（`e2e.lock`、`merge.lock`）、一律用 `origin/main`、每组开始前合 `origin/main`、数 `rustc` 进程、看 C 盘空间，都照它。

分工：本变更分给两个会话做（design.md D16）。主会话在 `C:\Users\12953\Desktop\rust-mc-wt\entities`、分支 `change/mod-entities`，做第 1～5 组、第 9～13 组和收尾（第 14 组）。帮手会话在 `C:\Users\12953\Desktop\rust-mc-wt\entities-client`、分支 `change/mod-entities-client`（从第 3 组的提交开出，3.5 建好），做第 6、7、8 组：只做这三组，做完一组在本文件里打勾并提交，不推送、不归档、不合回 main；第 8 组之前把 `change/mod-entities` 合进自己的分支（要第 4 组的提交）。主会话在第 10 组把帮手分支 `git merge --no-ff` 进来，收尾只做一次。帮手没开时，主会话按 1～14 的顺序自己做完全部，3.5 和 10.1 里和帮手有关的步骤跳过。

目标是 2026-12-25 18:00 前合回 main，最晚不超过 2026-12-25 22:00（收口）。可砍的是第 11、12、13 组：开始这三组的每一组之前看一眼时间，过了 2026-12-25 14:00 就不再开，还没开始的整组砍掉、记进 `debt.md`，直接去第 14 组；砍法见 design.md D17（从后往前，先砍 13）。第 2～10 组不砍；2026-12-25 22:00 还没进第 14 组，停下报告用户（需用户）。

场景测试交给子代理写：子代理只看本变更的 `specs/`、`design.md` 和这一组的接口定义，不看实现代码，可以读公共测试辅助（`crates/modtest`、`crates/client/src/testkit.rs`、各场景测试文件开头的辅助函数）。规格里每个场景对应一个测试，测试函数上的注释按「能力 / 需求 / 场景名」写。测试模组和测试类型写在测试文件里（design.md D14），不加进 `modlist::ALL`；一个子代理只写一个测试文件。子代理在后台写测试时，主代理读这一组要照的原版、NeoForge 源码和 jar 的字节码（`javap -c -p -constants`，JDK 17；jar 只读不执行），不改子代理会编译到的文件。

单项测试的命令点名测试程序，cargo 用 PowerShell 跑：sim 用 `cargo test -p sim --lib --test <文件名>`；modapi 用 `cargo test -p modapi --test scenario_entity_rendering`；client 的场景测试是 `#[cfg(test)]` 模块，用 `cargo test -p client --bins <模块名>`；Waddles 用 `cargo test -p waddles`。一组提交前跑这一组改过的每个 crate 的全部测试。

全程守住：不为了让测试通过而削弱测试；没有模组注册实体类型、没有模组登记渲染器时，原有 23 种生物的数值、行为、存档、画面逐项不变；存档格式不动；`crates/gfx` 不改；只在自己的 worktree 里写（`reference/` 从主工作区只读）；Waddles 的每个数值以 jar 字节码为准，规格和 jar 对不上时先改规格（单独提交）再写代码，jar 里的 bug 和失效的地方照搬、写注释、不修；测试只结束自己启动的进程（按 PID），测试世界和临时目录用 `rmc-test-` 前缀；新代码放新文件，几个会话都会改的文件里只在末尾加必须的几行（design.md D15）。

## 1. 准备

- [x] 1.1 确认本 worktree：主会话在 `C:\Users\12953\Desktop\rust-mc-wt\entities`、分支 `change/mod-entities`；帮手会话在 `C:\Users\12953\Desktop\rust-mc-wt\entities-client`、分支 `change/mod-entities-client`。`git status` 干净。验证：`git branch --show-current` 是自己的分支。
- [x] 1.2 合进最新的 main：`git fetch origin`，`git merge origin/main`（不用 rebase）。验证：`git log --oneline -3` 看得到最新的 main，`openspec list` 里有本变更。
- [x] 1.3 读 `CLAUDE.md`、`docs/冲刺.md`、`docs/review-and-testing.md` 和本变更的 proposal.md、design.md、三份 `specs/`。验证：说得出三个能力、每一组对应哪些需求、两个会话各做哪几组、砍组的规矩和收尾的顺序。
- [x] 1.4 确认不进 git 的运行文件都在本 worktree 里：`run/presets/上次.json`、`shaders/vanilla/`、`run/mods/`（窗户的 jar 和 `Waddles-neoforge-26.3-0.15.0.jar`；别的变更合回 main 以后本机那一半测试要的试点 jar 从 `C:\Users\12953\Desktop\rust-mc-wt\jars\` 复制）。缺的从主工作区或 jar 暂存目录复制（只复制，不改原件）。验证：三处都有；Waddles 的 jar 是 332324 字节，SHA-256 是 `fae271009ded5d1729cba2f01a4c6b7d7cf924ac0d3b9496337c57c1d96ccc3b`。
- [x] 1.5 确认能编：照 `docs/冲刺.md` 先看锁、数 `rustc` 进程、看 C 盘空间，再 `cargo build --workspace`。验证：输出里有 `Finished`。
- [x] 1.6 对照合进来以后的代码，看 design.md「Context」写的现状还对不对：`kind.rs` 的 `Kind`、`Spec`、`SPECS`，`mob/mod.rs` 的 `spawn_egg`、`loot_table`、`group`，`brain.rs` 的 `think`、`mate`，`touch.rs` 的 `interact`，`save.rs` 的 `MobData`，`client/src/mobs.rs` 的 `Herd::load`、`frame`、`look`、`animate`，`interact.rs` 的 `release`。对不上的先改 design.md（单独提交），不改要求的直接改，要删场景或放宽的停下报告用户（需用户）。验证：对过的结论写进 `review.md` 开头，一行一处。
- [x] 1.7 看扩展槽在不在（`crates/sim/src/hooks/mod.rs` 里有没有 `Registrar::ext`，`crates/modapi/src/client.rs` 在不在）。在就往下走。不在：`change/mod-client-ui` 分支上已经有了就 `git merge change/mod-client-ui`（合过它的分支，要等它合回 main 以后才能做 14.4 起的几项）；分支上也没有，先做第 2 组，做完再看一次；到第 3 组开始时还没有，照 `mod-client-ui` design.md D1 的签名自己在 `hooks/mod.rs` 加那四个方法、新建只有两行 `pub mod` 的 `crates/modapi/src/client.rs`（单独提交，说明里写明是照它加的，以后合并时两边留一份）。验证：结论写进 `review.md`；`Registrar::ext` 能用。

## 2. `Kind` 改成运行时编号（能力 `entity-types`，不改行为）

- [x] 2.1 先搜出要改的地方，记进 `review.md`：`crates mods` 里穷举 `Kind` 的 `match`（design.md 列了 4 处）、`kind as usize` 和 `Kind::X as`、`use …Kind::*`、`kind::ALL` 的用处、写死的 23。别的会话合进 main 的新代码里有没有新增的，一起列。验证：清单里每一处有文件和行号。
- [x] 2.2 派子代理写场景测试 `crates/sim/tests/scenario_entity_types_builtin.rs`：规格 `entity-types`「不注册实体类型时原有生物不变」的 4 个场景，照 design.md D1 的接口（`Kind::index`、`Kind::count`、`Kind::all`、`kind::ALL`）写；这个文件不装任何带实体类型的模组。验证：4 个场景各有一个测试。
- [x] 2.3 实现（design.md D1）：`Kind` 改成 `struct Kind(u16)` 加 23 个关联常量和 `pub mod names`；`spec()`、`named()`、`ALL`、编译期断言；2.1 清单里的每一处照改；`count_alive` 和计数表的长度用 `Kind::count()`。这一组不加模组类型表，`Kind::count()` 先固定返回 23。验证：`cargo build --workspace` 有 `Finished`，输出里没有新增的 `unreachable pattern`、`unused variable` 警告（有就是裸名字变成了绑定，逐条查）；`cargo test -p sim`、`cargo test -p client`、`cargo test -p incontrol`、`cargo test -p modtest`、`cargo test -p mcwwindows` 全过；`cargo test -p sim --test scenario_entity_types_builtin` 全过；`git diff` 里已有测试的改动只有 `as usize` 换 `.index()` 和 `% 23` 这类机械替换，断言没变。
- [x] 2.4 提交前自查并提交：`git diff --stat` 行数对得上（没有整文件换行变化）；没有改已有测试的断言；`cargo build --workspace` 有 `Finished`。提交说明照 `CLAUDE.md` 的格式，关联写 `mod-entities` 第 2 组。验证：`git status` 干净。

## 3. 两侧的接口定义一次写全

- [x] 3.1 sim 侧接口定义，函数体 `todo!()`（design.md D2～D6、D11、D12）：新文件 `crates/sim/src/mob/types.rs`（`EntityTypeBuilder`、`MobCategory`、`EntityClass`、`Goal`、`MobView`、`AttributeSupplier`、`Attribute`、`Sounds`、`EntityKey`、`SpawnerData`、`SpawnCtx`、`BiomeLookup`、类型表）；新文件 `crates/sim/src/hooks/entity.rs`（`Registrar` 的 `entity_type`、`entity_attributes`、`spawn_egg_item`、`creative_tab_accept`、`biome_modifier_serializer`、`spawn_placement`）；`hooks/mod.rs` 加字段和 `Built` 里装表的几行；`Spec` 加 `mate`（`BASE` 里 1.0）、`Voice` 加 `baby_idle`（现有的都是空串）；`Mob` 加 `doing()`、`pace()`；`Kind::of_spawn_egg`；`crates/modapi/src/lib.rs` 末尾加导出；`crates/modtest` 加 `install_test_mods_with`；`crates/client/src/testkit.rs` 加 `with_mods`。验证：`cargo build --workspace` 有 `Finished`；`cargo test -p sim`、`cargo test -p modtest` 全过（没人调到 `todo!()`）。
- [x] 3.2 客户端侧接口定义，函数体 `todo!()`（design.md D9、D10）：新文件 `crates/modapi/src/client/model.rs`、`crates/modapi/src/client/entity.rs`，`crates/modapi/src/client.rs` 加两行 `pub mod`；新文件 `crates/client/src/modmobs.rs`（空壳）；`Herd::load` 加参数，两个调用点传 `hooks::shared().ext()` 取到的内容（没有模组登记时走原来的路，不碰 `todo!()`）。验证：`cargo build --workspace` 有 `Finished`；`cargo test -p client` 没有新的失败。
- [x] 3.3 `mods/waddles` 的骨架：`Cargo.toml`（只依赖 `modapi`，dev 依赖 `modtest`）、`src/lib.rs`（`MOD`、`init` 调 `entity::register` 和 `client::register`）、`src/entity.rs`、`src/client.rs`、`src/spawn.rs`（三个文件里的函数体 `todo!()`，文件头写明照抄自 jar 的哪些类）；根 `Cargo.toml` 的成员加上它。这时不加进 `crates/modlist`（`init` 还是 `todo!()`）。验证：`cargo build --workspace` 有 `Finished`。
- [x] 3.4 提交前自查并提交：同 2.4，关联写第 3 组。验证：`git status` 干净，`git log -1 --stat` 里只有这一组的文件。
- [x] 3.5 给帮手建 worktree（帮手没开就跳过）：在本 worktree 里 `git worktree add ..\entities-client -b change/mod-entities-client`（从刚才的提交开出），把 `run/presets/上次.json`、`run/mods/`、`shaders/vanilla/` 复制过去。然后接着做第 4 组，不等帮手。验证：`git worktree list` 里有 `entities-client`，它的 `git log -1` 是 3.4 的提交，三处运行文件都在。

## 4. 实体类型、属性、实体类（能力 `entity-types`，主会话）

- [x] 4.1 同时派两个子代理写场景测试：`crates/sim/tests/scenario_entity_types.rs`（「注册实体类型」「默认属性」的 9 个场景）；`crates/sim/tests/scenario_entity_goals.rs`（「实体类里的 Goal」「动物的喂食和繁殖」「掉落」的 15 个场景）。验证：24 个场景各有一个测试；能编译；现在失败（`todo!()`）。
- [x] 4.2 实现和单元测试（design.md D2～D5、D8）：类型表和装表、编号、`build` 结束时的检查；属性进 `Spec`；Goal 清单换算（D4 的表），`brain.rs` 受惊取速度和 `mate()` 走向配偶各改一处；`Mob::scale()` 读幼体倍数；`loot_table` 的通配分支；换算不了的 Goal、要掉落的类型写警告。实现前对照原版 `EntityType.Builder`、`Animal.createAnimalAttributes`、`Attributes`、`PanicGoal`、`BreedGoal`、`TemptGoal`、`FollowParentGoal`、`RandomStrollGoal` 和 NeoForge `EntityAttributeCreationEvent`。验证：`cargo test -p sim --lib --test scenario_entity_types --test scenario_entity_goals --test scenario_entity_types_builtin` 全过；`cargo test -p sim`、`cargo test -p modtest`、`cargo test -p client` 没有新的失败。
- [x] 4.3 提交前自查并提交：同 2.4；另外确认没有注册类型时 `brain.rs` 走的路和原来逐行一样（两处改动对原有种类取到的值不变）。关联写第 4 组。验证：`git status` 干净。

## 5. 刷怪蛋、物品页、存档里的名字（能力 `entity-types`，主会话）

- [x] 5.1 派子代理写场景测试：client 的 `#[cfg(test)]` 模块 `scenario_entity_types`（新文件 `crates/client/src/scenario_entity_types.rs`），「刷怪蛋和物品页」「存档里的名字」的 9 个场景，用 `testkit::with_mods` 在子进程里装测试模组。验证：9 个场景各有一个测试；能编译；除"原有的照旧写短名"外现在失败。
- [x] 5.2 实现和单元测试（design.md D6、D7）：`spawn_egg_item` 和蛋到种类的表；`Kind::of_spawn_egg`，`interact.rs` 的 `release` 和 `touch.rs` 各换一行；`world::blocks::Builder` 加"往已有的页末尾加物品"，`creative_tab_accept` 只认 `minecraft:spawn_eggs`；`save.rs` 读到没注册的名字时计数、写警告。实现前对照原版 `SpawnEggItem`、`Item.Properties.spawnEgg` 和 NeoForge `BuildCreativeModeTabContentsEvent`。验证：`cargo test -p client --bins scenario_entity_types` 全过；`cargo test -p sim`、`cargo test -p world`、`cargo test -p client` 没有新的失败（原有的刷怪蛋照常能用）。
- [x] 5.3 提交前自查并提交：同 2.4；确认存档格式没变（`MobData` 的字段没动）。关联写第 5 组。验证：`git status` 干净。

## 6. 模型层定义和烘焙（能力 `entity-rendering`，帮手会话）

- [x] 6.1 派子代理写场景测试 `crates/modapi/tests/scenario_entity_rendering.rs`：「模型层定义」的 6 个场景。验证：6 个场景各有一个测试；能编译；现在失败。
- [x] 6.2 实现和单元测试（design.md D9）：`model.rs` 的建造者、`BabyModelTransform`、`LayerDefinition::bake`（方块转面照 `ModelPart.Cube`，可以对着 `tools/生物导出/导出.py` 的 `cube` 看，面的字节格式和 `mobs.bin` 一样）、`ModelPart`、`mth_cos`/`mth_sin`。实现前对照原版 `client/model/geom/**`、`BabyModelTransform.java`、`util/Mth.java`。验证：`cargo test -p modapi` 全过。
- [x] 6.3 提交前自查并提交：同 2.4，关联写第 6 组；在本文件里把 6.1～6.3 打勾。验证：`git status` 干净。

## 7. 企鹅的模型和动作（能力 `waddles`，帮手会话）

- [x] 7.1 派子代理写场景测试 `mods/waddles/tests/scenario_waddles_model.rs`：规格 `waddles`「模型」的前 2 个场景（成体的 8 个零件、幼体的层）、「动作」的 4 个场景、「贴图」的"成体和幼体的贴图"，共 7 个。纯逻辑，不读 jar。验证：7 个场景各有一个测试；能编译；现在失败。
- [x] 7.2 实现（design.md D13）：`mods/waddles/src/client.rs` 照 jar 字节码移植 `ClientHelper`（两个层的名字）、`PenguinModel`（`create_body_layer`、`BABY_TRANSFORMER`、`setup_anim`）、`PenguinRenderer`（`AgeableMobRenderer`、4 张贴图、`get_texture_location` 连同按名字选贴图的分支；`rotation_flipper` 是常量 0，写注释）、`ClientHandler`（登记两个层和渲染器）。移植时逐个数值对照 `javap` 的输出。验证：`cargo test -p waddles --test scenario_waddles_model` 全过。
- [x] 7.3 提交前自查并提交：同 2.4，关联写第 7 组；在本文件里打勾。验证：`git status` 干净。

## 8. 渲染器、贴图、接进生物绘制（能力 `entity-rendering`，帮手会话）

- [x] 8.1 把主会话的分支合进来：`git merge change/mod-entities`，要里面有第 4 组的提交（`git log change/mod-entities --oneline` 里看得到）。还没有就等，每 10 分钟看一次，等的时候读 `client/src/mobs.rs` 的 `Herd::load`、`frame` 和 `crates/gfx/src/mobs.rs`。验证：合完 `cargo build --workspace` 有 `Finished`。
- [x] 8.2 同时派两个子代理写场景测试：client 的 `#[cfg(test)]` 模块 `scenario_entity_rendering`（「没有模组登记时原有生物的画法不变」「登记模型层和渲染器」「贴图从模组 jar 读」的 12 个场景）和 `scenario_entity_pose`（「渲染状态和摆姿势」的 8 个场景）。测试 jar 在 `rmc-test-` 开头的临时目录里用 `zip` 现场拼。验证：20 个场景各有一个测试；能编译；除「没有模组登记时原有生物的画法不变」的 2 个场景外现在失败。
- [x] 8.3 实现和单元测试（design.md D9、D10）：`entity.rs` 的 `AgeableMobRenderer`、`EntityRendererContext`、登记；`modmobs.rs`（烘焙结果接进顶点数组、贴图贴到图集下面、渲染状态、零件矩阵）；`mobs.rs` 里 `Herd::load` 末尾的调用和 `frame` 循环里的分支。实现前对照原版 `LivingEntityRenderer`（`extractRenderState`、`submit`、`setupRotations`）、`AgeableMobRenderer`、`ModelPart.translateAndRotate`、`EntityRenderers` 和 NeoForge `EntityRenderersEvent`、`ClientHooks.registerLayerDefinition`。验证：`cargo test -p client --bins scenario_entity_rendering`、`cargo test -p client --bins scenario_entity_pose` 全过；`cargo test -p client`（含 `every_look_exists`）、`cargo test -p modapi` 没有新的失败。
- [x] 8.4 提交前自查并提交：同 2.4；另外确认 `crates/gfx` 没有改动，`look()`、`animate()` 对原有种类的分支一行没动。关联写第 8 组；在本文件里打勾。帮手到这里做完，停下。验证：`git status` 干净，`git diff change/mod-entities...HEAD --stat` 里没有 `crates/gfx`。

## 9. 试点 Waddles 的 sim 侧（能力 `waddles`，主会话）

- [x] 9.1 派子代理写场景测试 `mods/waddles/tests/scenario_waddles.rs`：规格 `waddles`「实体类型和属性」3 个、「Goal 清单」7 个、「喂食和繁殖」4 个、「掉落」2 个、「刷怪蛋」的"在刷怪蛋物品页里"，共 17 个。装 `[waddles::MOD]`，不读 jar。验证：17 个场景各有一个测试；能编译；现在失败。
- [x] 9.2 实现（design.md D13）：`mods/waddles/src/entity.rs` 和 `lib.rs` 照 jar 字节码移植 `PenguinRegistry`、`Waddles`、`Waddles$Events`、`AdeliePenguinEntity`、`AdeliePenguinEntity$EntityAIExtinguishFire`，配置写成常量；`resources_from_jar("0.15.0")`。叫声、生成位置规则、群系修改器先不登记（第 11、12 组）。移植时逐个数值对照 `javap` 的输出；`moveFlipper`、战利品目录这两处照搬的失效写注释。验证：`cargo test -p waddles --test scenario_waddles` 全过。
- [x] 9.3 提交前自查并提交：同 2.4，关联写第 9 组。验证：`git status` 干净。

## 10. 合帮手分支，企鹅整只接通（能力 `waddles`，主会话）

- [x] 10.1 把帮手分支合进来（帮手没开就跳过这一条，改成自己按顺序做第 6、7、8 组）：看 `git log change/mod-entities-client --oneline`，第 6、7、8 组的提交都在了就 `git merge --no-ff change/mod-entities-client`。还没做完：先做第 11、12 组（不依赖客户端侧），每做完一组看一次；超过 1 小时帮手分支没有新提交，告诉用户。验证：合完 `cargo build --workspace` 有 `Finished`；`cargo test -p modapi`、`cargo test -p waddles`、`cargo test -p client --bins scenario_entity_rendering`、`scenario_entity_pose` 全过。
- [x] 10.2 `crates/modlist` 的 `ALL` 末尾加 `&waddles::MOD`；`tools/ci/test.ps1` 的本机清单加 `jar_waddles` 和 client 的 `scenario_waddles::` 里要读 jar 的测试。同时派三个子代理写场景测试：`mods/waddles/tests/jar_waddles.rs`（「模组和资源」的"刷怪蛋的名字从 jar 的语言文件来""刷怪蛋的图标从 jar 来"，jar 不在时测试失败、不许悄悄跳过）；`crates/modlist/tests/scenario_mod_loading.rs` 里加「模组和资源」的"在模组列表里""jar 不在"（只加测试）；client 的 `#[cfg(test)]` 模块 `scenario_waddles`（「刷怪蛋」的"用蛋放一只企鹅""蛋点在企鹅身上"、「模型」的"一共多少个面"、「贴图」的"贴图从 jar 读进图集"）。验证：8 个场景各有一个测试；`cargo test -p waddles`、`cargo test -p modlist`、`cargo test -p client --bins scenario_waddles` 全过；用几种错误输入跑一遍 `tools/ci/test.ps1`（清单里写一个不存在的测试名），确认非 0 退出。
- [x] 10.3 在 `crates/client/src/main.rs` 加测试视图（design.md D14，照 `mobs` 和 `windows-play` 的做法）：`--ui-test entities:show`（一排按住不动的企鹅：成体站着、幼体站着、成体走到一半、幼体走到一半、成体头扭向一边、成体正在倒下）和试玩视图 `--ui-test entities-play:<egg|tempt|hit>`（走真实输入）。验证：debug 客户端带 `--offscreen --preset 上次` 各跑一次能出截图（先拿 `e2e.lock`，第一行写 `截图`）；截图里企鹅的模型和贴图是对的。
- [x] 10.4 提交前自查并提交：同 2.4，关联写第 10 组（合并提交之外，模组列表和测试、试玩视图各是一个提交）。验证：`git status` 干净。

## 11. 自然生成（能力 `entity-types`、`waddles`，可砍）

- [x] 11.1 先实测寒冷气候带的地表是什么方块（在测试世界或真实地图的寒冷带取 20 个点，看 `roof` 下面那一格）。全是雪块：企鹅的位置规则只认草方块，一只也刷不出来，这一组照 design.md D17 砍掉，结论写进 `debt.md` 和收尾说明。有草方块：往下做。验证：结论和取的点记在 `review.md`。
- [x] 11.2 同时派两个子代理写场景测试：`crates/sim/tests/scenario_entity_spawns.rs`（`entity-types`「自然生成的登记」的 5 个场景，测试 jar 现场拼）；`mods/waddles/tests/scenario_waddles_spawn.rs`（`waddles`「自然生成」里不读 jar 的 4 个场景），"寒冷带的名单多了企鹅"加进 `jar_waddles.rs`。验证：10 个场景各有一个测试；能编译；现在失败。
- [x] 11.3 实现和单元测试（design.md D11）：`biome_modifier_serializer`、`spawn_placement`；`build_all` 里读修改器文件和群系标签文件、展开标签、建气候带名单的表；`kind::locals` 有表时读表；`Mobs::group` 里调位置规则；`mods/waddles/src/spawn.rs` 照 `PenguinSpawn$PenguinBiomeModifier` 和 `canPenguinSpawn` 移植。实现前对照 NeoForge `BiomeModifier`、`MobSpawnSettingsBuilder`、`RegisterSpawnPlacementsEvent` 和原版 `Animal.isBrightEnoughToSpawn`。验证：`cargo test -p sim --lib --test scenario_entity_spawns --test scenario_entity_types_builtin`、`cargo test -p waddles` 全过；`cargo test -p sim`、`cargo test -p incontrol` 没有新的失败（没有模组登记时名单不变）。
- [x] 11.4 提交前自查并提交：同 2.4，关联写第 11 组。验证：`git status` 干净。

## 12. 叫声（能力 `entity-types`、`waddles`，可砍）

- [x] 12.1 同时派两个子代理写场景测试：`crates/sim/tests/scenario_entity_sounds.rs`（`entity-types`「叫声」的 4 个场景）；`mods/waddles/tests/scenario_waddles_sounds.rs`（`waddles`「叫声」的前 2 个场景），"四个声音都解得出来"照 `crates/audio/tests/scenario_mod_resources.rs` 的写法放 `crates/audio/tests/jar_waddles_sounds.rs`（读 jar，加进本机清单）。验证：7 个场景各有一个测试；能编译；现在失败。
- [x] 12.2 实现（design.md D12）：`EntityClass::sounds` 进 `Spec.voice`；`brain.rs` 取平常叫声的通配分支里用 `baby_idle`；`mods/waddles/src/entity.rs` 照 `WaddlesSounds` 和 `getAmbientSound`、`getHurtSound`、`getDeathSound` 登记。验证：`cargo test -p sim --lib --test scenario_entity_sounds`、`cargo test -p waddles`、`cargo test -p audio --test jar_waddles_sounds` 全过；`cargo test -p sim` 没有新的失败（原有种类的叫声不变）。
- [x] 12.3 提交前自查并提交：同 2.4，关联写第 12 组。验证：`git status` 干净。

## 13. 按名字换贴图（能力 `entity-types`、`waddles`，可砍）

- [x] 13.1 【整组砍掉：用户定了命名牌进待办，需求已拿掉（8bf28d9），记在 debt.md】（需用户）这一组要往游戏里加原版物品命名牌，属于内容取舍，用户明确同意了才做；做到这里还没有用户的同意，就整组砍掉、记进 `debt.md`，不停下来等。用户同意以后：先加命名牌这个物品（引擎没有，design.md D12）：查清存档里物品按名字存还是按编号存、模组物品的编号会不会因为多一个原有物品而挪动；会坏旧存档就砍掉这一组，结论记进 `review.md`。不会坏：`crates/world/src/extra.rs` 的 `ITEMS` 末尾加 `("name_tag", 64, 5, "", "")`，`crates/world/tests/data/names-v2.tsv` 末尾补它这一行（旧行不动），`cargo test -p world` 全过，单独提交。然后写接口定义：`Mob` 加 `name`；`Mobs::interact` 多传命名牌的 `title`；`MobData` 加可以没有的 `name`。先 grep `crates mods` 里按字段构造或整个比较 `Mob`、`MobData` 的地方（含 `mod-interaction-events` 合进来的），一起补。验证：`cargo build --workspace` 有 `Finished`。
- [x] 13.2 【随 13.1 砍掉】同时派两个子代理写场景测试：client 的 `#[cfg(test)]` 模块 `scenario_entity_names`（`entity-types`「给生物起名」的 4 个场景）；`mods/waddles/tests/scenario_waddles_names.rs`（`waddles`「按名字换贴图」的前 4 个场景，纯逻辑），"起了名的企鹅画出来换了贴图"加进 client 的 `scenario_waddles`（读 jar）。验证：9 个场景各有一个测试；能编译；起名的 4 个和最后一个现在失败（按名字选贴图的 4 个在第 7 组移植时已经对了，这里补的是守着它的测试）。
- [x] 13.3 【随 13.1 砍掉】实现（design.md D12、D7）：`touch.rs` 里命名牌的分支（照原版 `NameTagItem.interactLivingEntity`）；存档读写名字；`modmobs.rs` 填渲染状态的 `custom_name`；试玩视图加 `entities-play:name`。验证：`cargo test -p client --bins scenario_entity_names`、`cargo test -p client --bins scenario_waddles`、`cargo test -p waddles` 全过；`cargo test -p sim`、`cargo test -p client` 没有新的失败（含现有的存档测试）。
- [x] 13.4 【随 13.1 砍掉】提交前自查并提交：同 2.4；确认没名字的生物存档里不多写东西、旧存档读得进。关联写第 13 组。验证：`git status` 干净。

## 14. 收尾

- [x] 14.1 场景对照表：把三份规格的每个场景和对应的测试名列成表，写在 `review.md` 里（1.6 的结论后面）；没有测试的场景补上，补不了的写明由端到端的哪一步覆盖。砍掉的组在这里写明，对应的需求照 design.md D17 从规格里拿掉（单独提交）。验证：表里场景数和规格一样（`entity-types` 50、`entity-rendering` 26、`waddles` 45，砍掉的除外）；`openspec validate mod-entities --strict` 通过。
- [x] 14.2 自查，只做一次，不派审查子代理（`docs/冲刺.md` 例外 2）：主代理自己通读 `git diff origin/main...HEAD`，对着 14.1 的对照表看每个场景都有测试、测试没被削弱；把规格 `waddles` 里的数值和 jar 字节码抽查一遍（类型和属性、Goal 的优先级和参数、8 个零件、`setupAnim` 的常数、贴图名）。重点看：`Kind` 改完以后有没有裸名字变成绑定的 `match`；没有模组注册时每条路径是不是和原来一样（`spec()`、受惊和求偶的速度、`locals`、`Herd::load`、`frame`）；读档遇到没注册的名字会不会崩；模组类型编号越界（类型表没装、`Kind::count()` 和计数表长度对不上）会不会崩；图集加长以后原有皮的位置；渲染器 `get_texture_location` 回答了没声明的贴图会不会崩。查了什么、查出什么记进 `review.md`。只改三类：会崩或卡死、会坏存档或丢数据、展示时看得出来。改完、单项测试通过后单独提交，不查第二遍；其余的逐条记进 `debt.md`。验证：查出的每条在 `review.md` 里都有"改了"或"记 debt"的结论；改了的都有对应的提交。
- [x] 14.3 `docs/总纲/计划.md`「进度」的「模组接口」小节末尾加一行，写本变更做了什么。不动第 10 节的路线。单独提交。验证：`git diff` 里这个文件只多了一行。
- [ ] 14.4 从这一条起照 `docs/冲刺.md` 拿 `merge.lock`。把最新的 main 合进分支：`git fetch origin`，`git merge origin/main`（不用 rebase）。和别的变更的冲突照 design.md D15：两边的新增都留着；别的变更新写的穷举 `Kind` 的 `match`、`kind as usize` 照 D1 改。合过 `change/mod-client-ui` 分支的，要等它已经合回 main。验证：`cargo build --workspace` 有 `Finished`，输出里没有新增的 `unreachable pattern`、`unused variable` 警告；三个能力的场景测试全过。
- [ ] 14.5 全量测试，两半都要过。CI 那一半：先 `git log --stat origin/main..HEAD` 看一遍要推的提交（没有 jar、存档、`run/options.json`、`run/presets/上次.json`），推分支，按刚推的提交的完整哈希找运行（`gh run list --branch change/mod-entities --commit <完整哈希> --limit 1`）等结果。本机那一半：`pwsh tools/ci/test.ps1 -Local`（别的变更的试点 jar 缺了就从 `C:\Users\12953\Desktop\rust-mc-wt\jars\` 复制到 `run/mods/`）。失败的照 `docs/review-and-testing.md` 拿 main 对照：只在分支上失败的返工，main 上也失败的告诉用户、不在这里修。验证：CI 结论是 success；本机那一半全过，其中 `jar_waddles` 和 `scenario_waddles` 不是 0.00 秒空跑。
- [ ] 14.6 端到端：`cargo build --release --workspace`（有 `Compiling client` 的看 `client.exe` 的修改时间是不是刚才），拿到 `e2e.lock`（第一行写 `截图`）再用 release 客户端带 `--offscreen --preset 上次` 跑截图自测、现有的 `--ui-test mobs`、`carry:beast`，以及 `--ui-test entities:show`、`entities-play:egg`、`entities-play:tempt`、`entities-play:hit`（第 13 组做了的加 `entities-play:name`），自己看截图。验证：原有 23 种在 `mobs` 视图里和以前一样；企鹅的模型比例、贴图、成体幼体对得上原模组（幼体头大身子小），走到一半的那只脚一前一后、身子歪着、鳍张开；刷怪蛋页里有企鹅蛋、图标不是缺失贴图，用蛋放得出企鹅；拿鳕鱼企鹅跟过来，喂两只生出小企鹅；打一下它逃开，打死倒下、什么都不掉；截图里没有缺失贴图（紫黑格子），没有用户的个人信息。
- [ ] 14.7 和 main 对照跑一次性能，只跑一次、不测波动：`bench_hooks` 四项（钉 P 核：`cmd /c start "" /affinity FFF /high /wait /b <exe>`）和客户端 `--offscreen --bench 10 --preset 上次`，只跑本分支，main 那边用 `openspec/changes/archive/` 里日期最新的那份 `bench.md` 里同样命令的数字（`..\main` 那份 worktree 是别的会话的基线，不在那里编译、不从那里跑）。拿到 `e2e.lock`（第一行写 `跑分`）再跑，跑的时候本机不编译、不跑测试，跑完删掉。数字记进本变更目录的 `bench.md`，写明命令和两边的提交号，写明这是和记录比、不是同一次开机里交替跑的。有一项慢到 1.5 倍以上，才另开 worktree 编 main 认真对照、找原因；其余只记数字。验证：`bench.md` 里每一项都有两边的数字和倍数。
- [x] 14.8 写 `debt.md`：design.md 的 Non-Goals 20 条逐条抄过来，加上"有意不照搬和做不到的地方"（Goal 的优先级由引擎的链决定、`AvoidEntityGoal` 不起作用、着火条件永远不成立、不掉经验、`TemptGoal` 只看主手、叫声间隔、群系标签用气候带代替、排除标签分不出、圆影子）、没采纳的自查意见、欠着的性能验收、砍掉的组。每条写清楚现在是什么样、以后要做什么。验证：Non-Goals 的 20 条在 `debt.md` 里都找得到。
- [ ] 14.9 踩坑记录：这次变更里用户纠正过的、走进死胡同的、全量测试里本次引入的失败，记进 `docs/lessons.md`，同一个提交里在 `docs/lessons-summary.md` 加一行。单独提交。没有就跳过。验证：有记录的话两个文件都改了。
- [ ] 14.10 归档和合回，不等用户确认（`docs/冲刺.md`）：main 在 14.5 之后又有新提交的，先重做 14.4 和 14.5。然后 `/openspec-archive-change mod-entities`；在本 worktree 里合并，不签出 main 分支：`git fetch origin`，`git switch --detach origin/main`，`git merge --no-ff change/mod-entities`（合并说明写变更名、包含的功能、全量测试和端到端的结果、审查记录的位置），`git push origin HEAD:main`；推被拒绝（main 又变了）就回到本条开头。推成功以后 `git branch -f main HEAD`（报 main 被别处签出就跳过）；删本地和远端的 `change/mod-entities`，删帮手分支 `change/mod-entities-client` 和它的 worktree（`git worktree remove ..\entities-client`，先确认帮手会话已经停了、里面没有没提交的东西）；把 Waddles 的 jar 在 `rust-mc-wt\jars\` 和 `SHA256.txt` 里确认一遍还在；删 `merge.lock`。验证：`git log --first-parent -1 origin/main` 是这个合并提交；`openspec list` 里没有这个变更；远端没有 `change/mod-entities`。
- [ ] 14.11 发收尾说明：做了哪些、砍了哪些；注册一种模组生物要写哪几样（类型、属性、实体类、刷怪蛋、层、渲染器），各照的是哪个原件；和原模组、NeoForge 不一样的地方；`debt.md` 的要点；本 worktree 现在停在哪个提交。验证：说明里这五项都有。
