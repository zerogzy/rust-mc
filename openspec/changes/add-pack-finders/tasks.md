# 任务

每组是一个功能：先写场景测试，再写实现和单元测试，单项测试通过后一起提交，接着做下一组。审查记录写进本目录的 `review.md`，欠下的写进 `debt.md`。

- 每个任务末尾的「Horizon」是 `reference/horizon/crates/`（commit `833aa39ae`）里先看、能搬就搬的文件；和 26.3 不一样的以 26.3 为准（差别列在 design.md D8），搬了的文件头写来源。
- 这个变更的测试都不读 `run/mods/`，不进 `tools/ci/test.ps1` 的清单。`mod-resources` 的场景测试文件叫 `mod_resources_packs.rs`，不写进 `mod_resources.rs`（那个模块整个归本机，CI 不跑）。
- 动 `rules.rs`、`rules/jar.rs`、`loot.rs` 之前先在留言板问 `world-recipes` 那条线合没合。

## 1. 包的内容可以不在磁盘上

- [x] 1.1 定下提案留的三个问题：规划会话定，2027-01-02，第 1 条 A、第 2 条 B、第 3 条 A，记在 design.md「决定记录」，欠下的在 `debt.md`。验证：每条下面写着定了什么、谁定的、日期。Horizon：没有合适的，是本项目的取舍。
- [ ] 1.2 先读 `docs/review-and-testing.md`「审查循环」的稳定性能审查必查项（动结构的缓存键和地形指纹，关系到两端地形一不一样）。写接口：`structure` 的 `PackFiles`、`PackAt`，`modjar/src/finders.rs` 的 `JarDir`、`GeneratedPack`，函数体写 `todo!()`。验证：`cargo check --workspace --all-targets` 通过。Horizon：`horizon-assets/src/resource_source.rs`（`ResourceSource::indexed`、`subdirectory`）。
- [ ] 1.3 列出断言了旧形状的测试和调用处：传 `&[PathBuf]` 当包列表的（`sim/tests/scenario/{commands_structure,commands_terrain_edit}.rs`、`world/tests/integration/jar_vanilla_structures.rs`、`world/tests/scenario/{vanilla_structures,vanilla_structures_data,vanilla_structures_save,structure_search}.rs`、`world/src/bin/bench_structures.rs`、`game/tests/scenario/vanilla_spawn.rs`、`mods/vanilla_extra/tests/scenario/{jar_structure_sets,villages_jar}.rs`、`client/src/bench_view.rs`、`stems.rs` 和 `recipe.rs` 的单元测试）；动 `jars.jars` 的（`modjar/src/lib.rs`、`modload/src/lib.rs`、`jvmbridge/src/lib.rs`、`sim/tests/jar_recipes_loot.rs`）。再搜一遍 `crates mods` 补全，只改写法、不改断言。验证：清单在 `review.md` 里；`git diff` 的测试文件里没有改掉的期望值。Horizon：没有合适的，是本仓库的调用处。
- [ ] 1.4 实现 design.md D1、D2：三个读包的地方各加一种来源，`PathBuf` 换成 `PackAt`，`Jars.jars` 换成 `Arc<ModJar>`。本组没有规格场景，不写场景测试：只换读法，行为由现有的场景守着。单元测试：
  - `packs/a` 不含 `packs/ab/`，末尾几个斜杠一样，jar 里没有这个目录时是空的；
  - 目录名 `packs//a`、`./packs/a`、`packs/x/../a` 和 `packs/a` 读出来一样，`../a` 是空的、有警告；
  - 叠加层从 jar 的根目录读，`GeneratedPack` 的叠加层从自己的根目录读；`names_overlay` 列出来的每个名字 `read_overlay` 都读得到，jar 里 `packs/a/layer/` 下面的不在里面；
  - 不合格的名字（`..`、空段、`\`、`:`）不收；
  - 同样内容的目录、zip、`GeneratedPack` 读出来一样，地形指纹一样，改一个字节就不一样；
  - 两个内容相同的 `GeneratedPack` 是同一个缓存键，改了内容的不是；同样的包开两次，结构只读一次。

  验证：`cargo test -p structure --lib`、`-p modjar --lib`、`-p assets --lib`、`-p world --lib`、`-p server --lib` 通过。Horizon：`horizon-assets/src/resource_source.rs`（`indexed`、`subdirectory`、`stays_inside`、`namespaces`）。
- [ ] 1.5 提交前自查，按必查项过一遍。验证：`cargo test -p structure -p modjar -p assets -p world -p server -p sim -p game -p jvmbridge -p modload -p vanilla_extra --no-fail-fast`、`cargo test -p client --bins` 通过；`cargo test --workspace --no-run` 通过。这些包里有的测试要读 `run/mods/`，先照 CLAUDE.md 把运行文件复制进 worktree。Horizon：没有合适的，是本仓库的检查。
- [ ] 1.6 源码对照：派只读子代理对照 `JarContentsPackResources.java`。验证：`review.md` 有意见和处理。Horizon：没有合适的，对照的是 NeoForge。

## 2. 登记和列包

- [ ] 2.1 写接口（design.md D3）：`PackType`（带这一种的现在的格式和最后一个没有小号的格式）、`pack.mcmeta` 的读法（从 `assets::packs` 挪到 `modjar`，多一个 `PackType` 参数，资源包的结果不变）、`PackSource`、`Position`、`SelectionConfig`、`LocationInfo`、`ModPack`、`PackError`、`RepositorySource`（交出的是 `Result<ModPack, PackError>`）、`AddPackFinders`、`Finders`（`discover` 返回 `Result`）、`Registrar::add_pack_finders`，`modapi` 转手导出。测试模组 `modtest/src/testpacks.rs`：`MOD`（`rmc_test_p`）、`with(finder, f)`、现场拼 jar 的 `Jar`、按次数换内容的来源（前几次好、以后坏），它不登记内容、不进 `OWN_MODS`。测试模组是工具，不写场景测试。验证：`cargo check --workspace --all-targets` 通过；`testpacks` 有一条单元测试，两个线程各登记各的，互不影响。Horizon：`horizon-mod-vocab/src/client/pack_finders.rs`、`horizon-mod-vocab/src/hooks/add_pack_finders.rs`。
- [ ] 2.2 派子代理按 `specs/mod-resources`「模组往包的列表里加包」和「模组加的包坏了就报错」的「启动时有坏的数据包」「怎样算坏」「jar 里没有那个目录」「来源自己挑掉」写场景测试（这一条的另外两个场景放第 4 组），放 `crates/modtest/tests/scenario/mod_resources_packs.rs`（`main.rs` 加 `mod mod_resources_packs;`）。用 `testpacks::{with, Jar}`、`GeneratedPack`、`build_all_in`、`world::log::Capture`，直接问 `Finders::discover`，都在集成这一层。「每次列包都重新问」这里问两次来源，走 `reload` 的一半和「编号相同」里 `vanilla` 还是引擎自己的一半放到第 4 组。验证：能编译，因为没有实现而失败。Horizon：`horizon-client/src/game/modding/pack_finders/tests.rs`（看它测了哪些情况）。
- [ ] 2.3 实现和单元测试。`build_all_in` 在全部 `init` 之后先列一遍数据包，这一组只看列不列得出来，列出来的内容第 3 组才用：
  - `Position::insert` 四种组合（上下、正反）各带固定和不固定的邻居；
  - 缺的必选包逐个补上的次序；
  - 一个来源里按编号排、来源之间按先后；
  - 引擎自己的编号（`vanilla`、`mod_data`、特性包、`file/` 开头）不收；
  - `PackSource` 五个常量的语言键和自动启用；
  - 格式的两个数按种类给：叠加层只写 `"formats": [48, 81]` 的数据包是好的，同样的 `pack.mcmeta` 当资源包是 `Err`；只写 `[48, 82]` 的数据包是 `Err`；
  - 坏包（design.md D9）：好包、坏包、好包依次交出时整个是 `Err`；两个模组都登记时，报错写的是交出坏包的那个；坏的是资源包时数据包照列；编号是 `vanilla` 的坏包也是 `Err`，不当成撞编号；
  - `build_all_in` 碰到坏包、碰到命名空间不对的都返回 `Err`，没有装上任何全局的表。

  验证：`cargo test -p modjar --lib`、`cargo test -p sim --lib` 通过；`cargo test -p modtest --test scenario -- mod_resources_packs::` 通过（本组全部场景）；`cargo test -p assets --test scenario -- resource_packs::` 通过（读法挪了地方，资源包原有的场景不变）。Horizon：`horizon-client/src/game/modding/pack_finders/mod.rs`（`add_pack_finders`、`discover`），`horizon-client-render/src/packs/selection.rs`（`Position`、`insert`、`rebuild`）。
- [ ] 2.4 提交前自查：每个场景有测试，注释写着「能力 / 需求 / 场景名」，没有改弱的断言。验证：`cargo test -p modjar -p assets -p sim -p modtest -p modapi --no-fail-fast` 通过；`cargo test -p sim --test scenario -- global_state::` 通过。Horizon：没有合适的，是本仓库的检查。
- [ ] 2.5 源码对照：派只读子代理对照 `AddPackFindersEvent.java`、`ResourcePackLoader.populatePackRepository`、`Pack.java`（`readMetaAndCreate`、`Position.insert`）、`PackRepository.discoverAvailable`（连 NeoForge 的补丁）、`PackSource.java`、`PackFormat.java`、`OverlayMetadataSection.java`（两种包各用哪两个数）、`FolderRepositorySource.java`（玩家的坏包为什么不失败），并把 design.md D9 第一张表逐行核对一遍。验证：`review.md` 有意见和处理，有意不照搬的对得上 design.md D7、D9。Horizon：没有合适的，对照的是 26.3 和 NeoForge。

## 3. 启动时的表读一直启用的包

- [ ] 3.1 写接口（design.md D4）：`modjar::Data`、`modjar::data()`、`Built` 里的两层、`sim::rules::build(impl Into<Data>)`。先搜 `data_files`、`rules::build`、`Built {` 的全部用处，列出断言了"同一路径两条都在"的测试，按新规格改。验证：`cargo check --workspace --all-targets` 通过；清单在 `review.md` 里。Horizon：`horizon-mod-vocab/src/hooks/data_pack_files.rs`、`horizon-client-render/src/datapack/selection.rs`（`layered_pack_files`）。
- [ ] 3.2 派子代理按 `specs/mod-resources`「一直启用的数据包在启动时读」写场景测试，接着写进 `crates/modtest/tests/scenario/mod_resources_packs.rs`。标签、生成名单、地物用 `build_all_in` 看 `Built`，配方和战利品表用 `sim::rules::build`；「每一类都读得到」要地物类型和实体类型，和 `testgen::MOD` 一起装。都在集成这一层。验证：能编译，因为没有实现而失败。Horizon：没有合适的，它的规则表不是启动时冻住的。
- [ ] 3.3 实现 `Data::data_files` 和 `run` 里列包的时机（全部 `init` 之后、`entity::finish` 之前），`Built::install` 装进全局。单元测试：
  - 三层的次序、标签每层都留、别的同一路径只留最上面的；两个 jar 有同一条配方时只加载后一个的；
  - 放最下的包：官方 jar 有的文件不用（非标签），没有的用；读不到官方 jar 时 `minecraft` 命名空间的不用、有警告；它的 `"replace": true` 不清官方的标签；
  - 没有模组登记时，`data_files` 的结果和改之前逐项一样（没有同一路径的 jar）。

  验证：`cargo test -p modjar --lib`、`cargo test -p sim --lib` 通过。Horizon：`horizon-client-render/src/datapack/selection.rs`（`layered_pack_files`）、`horizon-assets/src/resource_source.rs`（`overlaid`）。
- [ ] 3.4 把 design.md「读取路径」数据表里标（3）的每一处改成读 `Data`，含 `has_loot_table`、`item_tags` 开头的提前返回、`rules/jar.rs::official` 的同 id 跳过、`jvmbridge/src/native.rs`；能停用的包写警告。单元测试：模组生物的战利品表只在必选包里时不写"没有战利品表"的警告；没有 jar、只有必选包时物品标签照样读；官方目录的配方和包里的同 id 时只有包里那条。验证：`cargo test -p modtest --test scenario -- mod_resources_packs::` 通过（到这一组为止的全部场景）；`git grep "modjar::get()" -- crates/sim crates/jvmbridge` 剩下的每一处在 `review.md` 里写明为什么不用改。Horizon：没有合适的，读这些表的代码是本引擎的。
- [ ] 3.5 提交前自查。验证：`cargo test -p modjar -p sim -p modtest -p modload -p jvmbridge -p vanilla_extra --no-fail-fast` 通过；没有改弱的断言。Horizon：没有合适的，是本仓库的检查。
- [ ] 3.6 源码对照：派只读子代理对照 `FallbackResourceManager.java`（`listResources`、`listResourceStacks`）、`TagLoader.java`。验证：`review.md` 有意见和处理。Horizon：没有合适的，对照的是 26.3。

## 4. 一个世界的数据包

- [ ] 4.1 先读稳定性能审查必查项（动存档里的名单和地形指纹）。写接口：`Packs::open(dir, saved, finders)`、有次序的 `available`，`open`、`scan`、`discover`、`Commands::reload` 返回 `Result`，`session::check_new` 多一个 `Finders`；测试辅助 `CommandGame::with_finders`。`Packs::open` 的 12 处调用都传 `Finders`（产品里是 `server/src/world/session.rs`、`client/src/replica/generator.rs`、`client/src/vanilla_commands.rs`、`sim/src/commands/mod.rs`，别的是测试）。先搜 `Commands::reload`、`.discover()`、`.scan()`、`check_new` 的全部调用处，每处写明 `Err` 往哪传，不许丢掉或者只写日志。验证：`cargo check --workspace --all-targets` 通过。Horizon：`horizon-client-render/src/datapack/selection.rs`（`select_packs`、`selected_split`）。
- [ ] 4.2 派子代理写场景测试：
  - `specs/commands-chat`「数据包的启用和停用」新加的 7 个场景，放 `crates/sim/tests/scenario/datapacks.rs`，原有 5 个不动；第 2 组留下的 `reload` 和 `vanilla` 两半也放这里；
  - `specs/mod-resources`「模组加的数据包里的结构和维度」放 `crates/server/tests/scenario/mod_resources_packs.rs`（`main.rs` 加一行 `mod`）：维度照 `level_set.rs` 的写法；结构要官方 jar，由 CI 跑；「地形的指纹」用 `Here::fingerprint` 比；
  - `specs/mod-resources`「模组加的包坏了就报错」的「打开世界时才坏」「玩家放的坏包」放同一个文件：走 `DedicatedServer::start`（专用服务器，照 `level_storage.rs` 里旧格式的世界起不来那条）和 `IntegratedServer::start`（单人，照 `integrated_server.rs` 里坏的存档打不开那条），`dedicated::level` 是 crate 内部的，场景测试够不着。两条路都测，「打开世界时才坏」每条路都测已有的世界和新建的世界。

  都在集成这一层。验证：能编译，因为没有实现而失败。Horizon：没有合适的，场景照 26.3 写。
- [ ] 4.3 实现名单（design.md D5）和单元测试：
  - 旧存档（名单里没有模组的包）能读，原来的次序和停用的不变；存了再读一样；没有模组包的世界存出来的名单和现在逐字相同；
  - 和新世界一样时不存名单，`save()` 不再问来源（数来源被问了几次）；
  - 新来的一个放最上、一个放最下同时出现时的次序；停用过的放最下的包不会自己回来；
  - 缺的必选包有几个时的次序；
  - `scan`、`discover` 是 `Err` 时，`available`、启用和停用的名单、存出来的名单都和之前一样。

  验证：`cargo test -p sim --lib`、`cargo test -p sim --test scenario -- datapacks::` 通过。Horizon：`horizon-client-render/src/datapack/selection.rs`（`select_packs`）、`horizon-client/src/game/modding/pack_finders/mod.rs`（`data_repository`）。
- [ ] 4.4 实现命令那一半（`datapack enable` 的默认位置、`link` 的来源、`list` 重新问来源）和 `load()`、`paths()`。坏包（design.md D9）：`reload` 改成先列包、成了才报成功；`reload` 和 `datapack list` 的三种写法列不出来时报 `command.failed`，下一行写原因，日志也写一条；`enable`、`disable` 不重新列。单元测试：来源变坏以后 `datapack enable`、`disable` 照样能用。验证：`cargo test -p sim --test scenario -- datapacks::` 通过。Horizon：`horizon-client/src/game/administration/functions.rs`（`pack_stack`）、`functions/datapack_cmds.rs`、`functions/pack_load.rs`。
- [ ] 4.5 接上开世界、维度、结构、地形指纹和客户端那一份。坏包（design.md D9）：`session::prepare` 用 `?` 往外传；`check_new` 在建存档目录之前先列一遍数据包；`dedicated/level.rs::open` 末尾换成只重读、不再列包；`replica/generator.rs::installed` 返回 `Result`，`Err` 走 `State::Refused`。单元测试：本机的来源变坏时，客户端不自己算地形、`refused()` 里写着模组和包、没有断开；客户端从菜单打不开世界时 `failed_loading` 的说明里有模组和包。验证：`cargo test -p server --lib`、`cargo test -p server --test scenario -- mod_resources_packs::`、`cargo test -p client --bins -- scenario_gen_handshake::` 通过；4.2 的全部场景通过。Horizon：`horizon-client-render/src/datapack/selection.rs`（`dimension_stems`）；指纹没有合适的，它没有按种子在客户端生成地形。
- [ ] 4.6 提交前自查，按必查项过一遍。验证：`cargo test -p sim -p server -p game -p modtest -p vanilla_extra --no-fail-fast`、`cargo test -p client --bins` 通过；没有改弱的断言。Horizon：没有合适的，是本仓库的检查。
- [ ] 4.7 源码对照：派只读子代理对照 `PackRepository.java`、`MinecraftServer.configurePackRepository` 和它的 NeoForge 补丁、`ReloadCommand.java` 和补丁、`ResourcePackLoader.reorderNewlyDiscoveredPacks`、`DataPackCommand.java`，坏包那几行对照 `WorldOpenFlows.java`、`CreateWorldScreen.java`、`server/Main.java`、`Commands.performCommand`。验证：`review.md` 有意见和处理。Horizon：没有合适的，对照的是 26.3 和 NeoForge。

## 5. 资源包

- [ ] 5.1 写接口（design.md D6）：`assets::packs::Pack` 的 `config`、`source_key`、文本组件的标题，`packswap::{found, select, fallback}`（`found` 返回 `Result`，`fallback` 返回 `Next::{Try, Quit, Title, Keep}`），界面的 `Packs::open`、`reload` 返回 `Result`，报错退出用的新 `Cmd`，`Choice` 的新签名。先搜断言了旧形状的测试（`Pack { … }` 的字面量、`title` 当字符串用的、`Choice::new`、`packs::Packs::open`），在同一组里改写法。验证：`cargo check --workspace --all-targets` 通过；清单在 `review.md` 里。Horizon：`horizon-client-render/src/packs/selection.rs`（`Selectable`、`SelectionModel`）、`horizon-client-render/src/pack_screen.rs`（`PackInfo`）。
- [ ] 5.2 派子代理按 `specs/resource-packs` 写场景测试：
  - 「模组加的资源包」里「新命名空间的语言文件」放 `crates/assets/tests/scenario/resource_packs.rs`；别的五个要看设置和名单，放 `crates/client/src/gui/menu/scenario_resource_packs.rs`，用 `packswap::select` 得到 `Selection`，官方那一层给一个假的读法，不要原版 jar；
  - 「选择界面」新加的 4 个、「当场换上」新加的 2 个放 `scenario_resource_packs.rs`，不开窗口、不要显卡：「换不成时留着必选的」测 `packswap::fallback`；「开着世界换包再换回来」原来就在端到端，模组包的那一遍放到 6.1；
  - 「模组的资源包坏了或装不上」的 5 个也放 `scenario_resource_packs.rs`：「启动时有坏的资源包」走 `hooks::load` 末尾列包的那个函数；「打开界面时才坏」看界面交出了报错退出的 `Cmd`，存盘和退出码放到 6.1；「只有必选的包装不上」「去掉别的以后还是装不上」测 `packswap::fallback` 给的是 `Quit` 还是 `Title`、说明里的字和设置。

  验证：能编译，因为没有实现而失败；原有场景没动。Horizon：`horizon-client-render/src/packs/tests_selection.rs`（看它测了哪些情况）。
- [ ] 5.3 实现 `assets` 那一半：新来源、标题、`Selection::lang` 按包自己的命名空间，包的根目录和用得上的叠加层取并集，叠加层里的文件用 `PackFiles::names_overlay` 列（design.md D6），不从 `names()` 推。单元测试：没有叠加层时，列命名空间文件夹、zip、jar 目录、内存里的包结果一样；只在叠加层里有的命名空间，四种包都读得到它的语言文件，jar 目录的放在 jar 根目录的 `layer/` 下，放在 `packs/a/layer/` 下的不算；用不上的叠加层不算；直接放在 `assets/` 下的文件、不合格的命名空间不算。验证：`cargo test -p assets --lib`、`cargo test -p assets --test scenario -- resource_packs::` 通过。Horizon：`horizon-assets/src/resource_source.rs`（`namespaces`）、`horizon-client-render/src/packs.rs`（`pack_for`、`read_meta`）。
- [ ] 5.4 实现名单和界面：`found`、`at_start`、`store`、`check`、`Choice`、`draw_row`。单元测试：设置里没有必选包时补在哪、`store` 没动过不写、固定位置的邻居挡住上移下移。坏包（design.md D9）：打开界面、重读文件夹、点"完成"、进出要资源包的服务器四处，`found` 是 `Err` 时都交出报错退出的 `Cmd`（或者直接设 `self.error`、`el.exit()`），设置不改；文件夹里的坏包四处都照旧。客户端 `hooks::load` 末尾列一遍资源包，列不出来（坏包、命名空间不对）就返回 `Err`，`packswap::at_start` 也往外传；单元测试：登记资源包 `nothing_here:a` 时 `hooks::load` 报错。验证：`cargo test -p client --bins -- scenario_resource_packs::` 里除了测 `fallback` 的三个都通过。Horizon：`horizon-client-render/src/packs/selection.rs`（`SelectionModel::{rebuild, can_unselect, can_move_up, can_move_down, toggle, commit}`）、`horizon-client-render/src/pack_screen.rs`（`extended_description`）。
- [ ] 5.5 实现换不成时的退回（design.md D6 的表）：`fallback` 接进 `first_bake`、`packs_frame`、`main.rs` 启动后清设置的那一处。`Quit` 存好世界、退出码 1；`Title` 走 `close_world` 再 `Menu::say`；启动时 `first_bake` 把 `Quit`、`Title` 的说明带回主线程，开窗口时报错退出。单元测试：服务器的包装不上时先去掉它，玩家选的和必选的都留着（现有行为），接着只剩必选的又失败是 `Title`；没有必选包时和现在一样退到一个也不选，再失败是 `Keep`；说明里写着全部必选包的编号和模组；找不到官方 jar 时有必选包也不退出。验证：`cargo test -p client --bins -- scenario_resource_packs::` 通过（本能力在客户端的全部场景）。Horizon：没有合适的，它没有"只剩必选的再试一次"。
- [ ] 5.6 `bones.rs::file`、`modmobs.rs::read_texture` 改走 `packs::active().read`；单元测试：资源包里有同名贴图时读到包里的，没有时读 jar 的。验证：`cargo test -p client --bins` 通过。Horizon：没有合适的，是本引擎的读法。
- [ ] 5.7 提交前自查。验证：`cargo test -p assets --no-fail-fast`、`cargo test -p client --bins` 通过；没有改弱的断言；design.md「读取路径」两张表逐行核对过，写"到"的每一行在 `review.md` 里对着一个测试；design.md D9 第二张表引擎那两列逐格核对过，每格在 `review.md` 里对着一个测试或者 6.1 的视图。Horizon：没有合适的，是本仓库的检查。
- [ ] 5.8 源码对照：派只读子代理对照 `PackSelectionModel.java`、`PackSelectionScreen.java`、`Options.java`（`updateResourcePacks`、`loadSelectedResourcePacks`）、`Minecraft.java`（`rollbackResourcePacks` 连 NeoForge 的补丁、`clearResourcePacksOnError`、`abortResourcePackRecovery`、`reloadResourcePacks`）。验证：`review.md` 有意见和处理。Horizon：没有合适的，对照的是 26.3。

## 6. 收尾

- [ ] 6.1 派子代理写端到端视图 `packs:mod`（design.md「测试手段」），放 `crates/client/src/packs_view.rs`，测试模组只在命令行是这个视图时装；它另外给一个能停用、现场生成的数据包 `p:view`，里面有函数 `p:hi`（`say rmc-hi`），给 6.4 的试玩用。视图自己断言：进世界时泥土墙是红的；界面右列是「红、默认」、左列有蓝的；选上蓝的、点"完成"以后墙是蓝的；取消以后又是红的；不一样时以非 0 退出。另外两个坏包的视图不截图：`packs:broken` 一启动来源就给坏的资源包 `p:bad`；`packs:breaks` 带 `--world rmc-test-breaks`，进世界放一个方块，来源从这时起给坏包，再打开资源包界面。验证：debug 客户端带 `--offscreen --preset 原版 --ui-test packs:mod` 跑得完、退出码 0、出四张图；`packs:broken` 退出码 1，没开窗口，打印的字里有测试模组的 id 和 `p:bad`；`packs:breaks` 退出码 1，打印的字里有模组和包，再打开 `rmc-test-breaks` 那个方块还在，跑完删掉这个世界。Horizon：没有合适的，视图是本项目的。
- [ ] 6.2 统一审查：功能、稳定性能各一个只读子代理，改动从提案提交算起（`git diff <提案提交>..HEAD`）。验证：本轮没有采纳的意见，或者采纳的都不改实现。Horizon：没有合适的，审的是本仓库的改动。
- [ ] 6.3 用 merge 合最新的 main，跑全量：CI 两个 job，本机 `pwsh tools/ci/test.ps1 -Local`。验证：两半都过；CI 的日志里搜得到 `mod_resources_packs::` 的测试名。Horizon：没有合适的，是测试流程。
- [ ] 6.4 端到端，用被测提交的 release 客户端。先写下 26.3 在每张图里该显示什么，再逐条核对。
  - `packs:mod` 四张图；`packs:screen`、`packs:swap` 重拍，和 main 的比，没有模组包时界面和画面一样；
  - `packs:broken`、`packs:breaks` 各跑一次，照 6.1 核对退出码、打印的字和世界存没存；
  - 试玩：单人默认选项（服务端在自己的线程上），世界名 `rmc-test-` 开头，用 `packs:mod` 的测试模组，走真实输入在聊天栏执行 `datapack list`、`function p:hi`，停用 `p:view` 再执行一次函数，存盘重进再看名单，每步截一张。专用服务器装不了测试模组，不在这里跑：名单、指纹两端对不对由 4.2、4.5 的测试守着，这次也没有改包和实体；
  - 启动到标题画面的时间，装着全部模组，和 main 交替各 3 次。

  验证：截图的视图退出码 0，两个坏包的是 1；截图符合规格；启动时间的中位数不超过 main 的 1.05 倍（`mod-loading` 现有的线）；看了哪些、每张核对的点写在 `review.md` 里。Horizon：没有合适的，是验收。
- [ ] 6.5 收尾：把 design.md「决定记录」的三条、D9 里和 NeoForge 不一样的几处、没做的几条读取路径写进报告；实施中欠下的补进 `debt.md`，并进 `docs/待办.md`；`openspec validate add-pack-finders --strict` 通过后归档，`git merge --no-ff` 合回 main。合并说明写明变更名、功能、全量和端到端的结果、审查记录在哪、旧存档照读。验证：`openspec validate --specs --strict` 通过；`origin/main` 的顶端是这个合并提交。Horizon：没有合适的，是流程。
