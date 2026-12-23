# Tasks

每组是一个功能。组内先写场景测试，再写实现和单元测试；单项测试通过后一起提交，接着做下一组。失败的场景测试不单独提交。审查记录写进本变更目录的 `review.md`。标"需用户"的任务，要先经用户同意或由用户完成。

场景测试交给子代理写：子代理只看本变更的 `specs/`、`design.md` 和接口定义，不看实现代码，可以读公共测试辅助（`crates/modtest`、`crates/client/src/testkit.rs`）；测试函数上的注释按「能力 / 需求 / 场景名」写明对应哪个场景。测试用的模组（`rmc_test_a`、`rmc_test_b` 和它们的方块、附件）由写测试的子代理按规格场景定义在测试文件里，每个测试二进制开头用 `modtest::install_mods` 装一次（design.md D3、D13）。

跑分和 main 对照时一律：`git worktree` 另外检出 main（自己的 `CARGO_TARGET_DIR`），同一次开机里交替跑，各至少 3 次，比中位数；客户端两边带同一个 `--preset 上次`，先比「分段 GPU ms」确认负载一样。数字记本变更目录的 `bench.md`，写明命令、提交号。

## 1. 设计文档和自然生成慢 3% 的排查（不写场景测试：排查只产出数字和结论；有修复时修复带自己的单元测试）

- [x] 1.1 文档（单独提交）：`docs/总纲/计划.md`「原则」加上用户已同意的模组 jar 兼容桥那条例外；「架构」第 10 节写进 design.md D14 的路线。验证：`git show --stat HEAD` 只有 `docs/总纲/计划.md`；两处文字和 design.md D14 一致。
- [x] 1.2 照 design.md D1 建两个 worktree：mod-event-bus 合并前的 main（合并提交 `0d60ae4` 的第一个父提交）和当前 main，同一次开机里交替跑 `bench_hooks` 的自然生成各 3 次以上。验证：`bench.md` 里有两边各至少 3 个数字、中位数和提交号。
- [x] 1.3 找原因：逐项回退 `docs/待办.md` 第 5.1 节列的改动（每回退一项交替跑一轮），或用 profiler 看热点。验证：`bench.md` 里每一项回退前后的数字，以及找到的原因（或者"逐项排除后没找到"的记录）。
- [x] 1.4 处理：原因能在局部修掉的，修掉（单独提交，提交说明带改前改后数字），修后自然生成和合并前的中位数比不慢超过 2%；修不掉或不值得修的，在 `bench.md` 写明理由并报告用户。`docs/待办.md` 第 5 节改成结论（修了的删掉这一节）。验证：`bench.md` 里有结论；修了的，`cargo test -p sim` 通过、新数字记进 `bench.md`；没修的，报告已发给用户。
- [x] 1.5 清理 worktree 和它们的 target 目录。验证：`git worktree list` 只剩主工作区。
  - 结果（2026-12-22）：原因是 `Mobs` 里事件用的五个字段挤散了热字段布局，收进 `Box`（`dc0d0ea`）后自然生成比合并前慢 0.7%～0.8%；sim 基准改成钉 P 核跑。数字在 `bench.md`。

## 2. 改动前的基线和测试数据（测试工具和测试数据，不写场景测试：它们是后面各组的输入）

- [x] 2.1 跑分项（单独提交，只加计时、不改行为）：`crates/bench_hooks` 加第 5 项「随机刻」（design.md D12）；client 跑分报告加 `enter_ms`（进世界：从开始打开世界到进世界后第一帧）。验证：`cargo run --release -p bench_hooks` 输出 5 项数字；`client.exe --offscreen --bench 10 --preset 上次` 的报告里有 `enter_ms`。
- [x] 2.2 量带窗户绝对线的现状：main（cherry-pick 2.1 的提交到 main 的 worktree 上编译，不提交到 main）的 release 客户端跑 3 次，记 `startup_ms`、`enter_ms`。验证：`bench.md` 里有这 6 个数字；任何一次启动到标题不少于 2000 毫秒或进世界不少于 1000 毫秒时，已报告用户，等用户定了再继续本变更的性能验收部分。
  - 结果（2026-12-22）：main 启动到第一帧 2085.5 / 1955.0 / 2021.0 ms，进世界 42.8 / 31.5 / 32.8 ms；两次不少于 2000 毫秒，已报告用户，性能验收部分等用户定（`bench.md` 第 2 节）。
- [x] 2.3 导出改动前的全部名字（design.md D13）：在 main 的 worktree 里导出每个方块状态的 `full_name`、属性和值，每个物品的名字和最大堆叠数，存成 `crates/world/tests/data/names-v2.tsv`（单独提交，只有本项目的名字）。验证：文件行数等于 main 上方块状态数加物品数；`git show --stat HEAD` 只有这个文件。
- [x] 2.4 版本 2 的旧存档样本（design.md D13）：在 main 的 worktree 里用一次性的测试代码建 `rmc-test-` 世界（原版带属性的方块、`ie_workbench`、装着 `cookery_tomato` 的箱子、玩家物品栏、一个下落方块），保存，连同读回来的结果 `expect.json` 一起放进 `crates/client/tests/data/save-v2/`（单独提交，一次性代码不提交）。验证：`world.json` 里 `version` 是 2；`expect.json` 列出的每一格、每一格物品都在；临时世界已删。
- [x] 2.5 手写认不得名字的存档样本 `crates/client/tests/data/save-unknown/`：区域文件名表含 `minecraft:not_a_block`（用在 (0,64,0)）、`minecraft:stone`（(1,64,0)）、`mcwwindows:oak_window`；`world.json` 玩家物品栏第 0 格 `rmc_test_missing:thing`、第 1 格 1 个 `minecraft:stone`；世界附件里有 `rmc_test_a:counter`（单独提交）。验证：用 main 的程序读它不崩（名字认不得的变成空气或丢掉）。
- [x] 2.6 窗户 jar（需用户）：用户把 `mcw-windows-2.4.3-mc26.3neoforge.jar` 放进 `run/mods/`，或同意主代理把已经下载的那份（sha1 `24c3cf603bba458f2b8dc06e3739cb9dc755b6cf`）复制进去；`.gitignore` 加上 `/run/mods/`，jar 不进仓库。验证：`run/mods/` 里有这个文件，sha1 和上面一样；`git status` 里没有它。
  - 结果（2026-12-22）：用户让主代理放。原来的 `.gitignore` 只忽略 `run/` 下的几个子目录，先加了 `/run/mods/`（94e1a16），再复制 jar；sha1 一致，`git check-ignore` 确认被忽略。

## 3. 名字的写法（能力 `content-registry` 的「名字的写法」）

- [x] 3.1 主代理写接口定义：`crates/world/src/id.rs` 的 `Identifier`（`parse`、`try_parse`、`of`、`namespace`、`path`、`Display`）和 `IdError`，函数体写 `todo!()`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 3.2 派子代理写场景测试 `crates/world/tests/scenario_content_registry.rs`，本组覆盖「名字的写法」4 个场景；其余场景按后面各组的任务分配。验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 3.3 实现 `Identifier`（照 26.3 `Identifier.java` 逐条），`sim::hooks` 的模组 id 检查改用它的命名空间检查。单元测试逐个对照原版允许和不允许的字符、`..`、空路径。验证：`cargo test -p world --test scenario_content_registry` 本组场景通过；`cargo test -p world`、`cargo test -p sim --test scenario_mod_loading` 通过。

## 4. 注册、冻结和别名（能力 `content-registry` 的注册部分，`mod-loading` 的「按列表顺序各初始化一次」）

- [x] 4.1 主代理写接口定义（design.md D3、D4）：`world::blocks` 的 `Builder`、`install`、`OnceLock` 版的 `reg()`；`Registrar::block`、`item`、`block_item`、`alias`、`creative_tab`，`BlockProps`、`ItemProps`、属性声明、`BlockKey`、`ItemKey`；`sim::behavior::BlockBehaviour` 里本组要用的形状三个方法（其余方法第 7 组加）；`modtest::install_mods`。函数体写 `todo!()`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 4.2 派子代理写场景测试 `crates/sim/tests/scenario_content_registry.rs`：「模组的内容挂在自己的命名空间下」（2 个）、「重复注册报错」、「注册顺序和编号」的"模组按列表顺序排"、「注册表冻结」、「别名」（6 个）、「按名字查方块状态」（2 个）；`crates/sim/tests/scenario_mod_loading.rs` 加「按列表顺序各初始化一次」的"初始化时注册的内容在冻结后查得到"（附件类型那半句等第 8 组接口有了再补断言，本组先断言方块）。"装模组不改原版和老模块的编号"放第 10 组。验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 4.3 实现 `Builder`：原版和老模块按现在的顺序 `append`（编号不变），模组按列表顺序；每个状态的形状在建表时算一次；短名表、完整 id 表、别名表（照 `BaseMappedRegistry#addAlias` / `resolve`）；`install` 第二次报"冻结"。单元测试：编号和改动前一致（对照 `names-v2.tsv` 的顺序）、别名链、查找不分配内存。验证：`cargo test -p world` 通过。
- [x] 4.4 实现 `Registrar` 的注册方法和 `hooks::build` 里的建表、冻结；`modtest::install_mods`。验证：4.2 的场景测试通过，`cargo test -p sim`、`cargo test -p modtest` 通过。
- [x] 4.5 client 启动顺序（design.md D3）：新增 `modlist::start(only, env)`（按 `--mods` 过滤 → `build` → `install`），`main.rs` 最先调它，`map::tool::run` 挪到它后面；`install` 失败时报错写明先碰注册表的调用栈。在 `crates/modlist/tests/startup.rs`（独立的测试二进制）里走一遍 `start`，确认 `install` 成功。验证：`cargo test -p modlist` 通过；`client.exe --offscreen --ui-test shot --out <临时文件> --preset 上次` 退出码为 0、截图存上了（`--ui-test title` 配 `--out` 停在标题页不会自己截图退出：截图要等世界加载完，main.rs `load_done`）。

## 5. 老模块的新名字（能力 `content-registry` 的「老模块的内容挂回原模组」「项目自己的内容」「标签按命名空间」）

- [x] 5.1 新增 `tools/方块导出/legacy_ids.py`，生成 `crates/world/data/legacy_ids.tsv`（design.md D5；只读 `MC-1.21.1-底层改写\` 下的 jar，不在那里写东西）；消歧表每条写理由；顺带用 Better Animals Plus 原 jar 的 `neoforge.mods.toml` 确认它的 modid。验证：脚本退出码为 0；表的行数等于 `names-v2.tsv` 里老模块的名字数；没有未消歧的名字。
- [x] 5.2 派子代理在 `crates/world/tests/scenario_content_registry.rs` 加：「老模块的内容挂回原模组」（3 个，"旧名字一个不少"按 `names-v2.tsv` 逐个查）、「项目自己的内容」（2 个）、「标签按命名空间」。验证：测试能编译，新加的场景因为还没实现而失败。
- [x] 5.3 实现：`Block` / `Item` 加 `id: Identifier`，各 `append` 按 `legacy_ids.tsv` 填 id、登记别名 `minecraft:<旧名字>`；合并过的名字照 design.md D5 登记别名；标签名换成 `Identifier`，家具标签补回命名空间。InControl 读规则不再去掉 `minecraft:`（`rules.rs` 三处）。验证：本组场景测试通过；`cargo test -p world`、`cargo test -p sim`、`cargo test -p incontrol`、`cargo test -p client` 通过。

## 6. 存档写全名和旧存档（能力 `content-registry` 的「存档写全名」「旧存档能读」「认不得的名字」）

- [x] 6.1 派子代理写 client 层场景测试 `crates/client/src/scenario_content_registry.rs`（`#[cfg(test)]` 挂进 `main.rs`），用第 2 组的 `save-v2`、`save-unknown` 样本，世界目录用系统临时目录下的 `rmc-test-*`。覆盖「存档写全名」（4 个）、「旧存档能读」（3 个）、「认不得的名字」的"认不得的方块""认不得的物品"；"模组没装时它的方块"用 `save-unknown` 里的 `mcwwindows:oak_window` 测（这个测试二进制不装窗户模组）。日志警告用测试里装的日志收集器断言。验证：测试能编译，运行时失败。
- [x] 6.2 实现：`VERSION = 3`；方块名表、物品 `id`、下落 / 推动 / 搬运的方块名、`options.json` 里的物品名都写完整 id；读时按名字解析和别名找，认不得的写警告。验证：本组场景测试通过（`cargo test -p client scenario_content_registry`）；`cargo test -p client` 的存档测试全部通过（写进去读回来一样）。

## 7. 方块行为（能力 `block-behavior`）

- [x] 7.1 主代理写接口定义（design.md D6）：`BlockBehaviour` 的其余方法、`InteractionResult`、`BlockCtx`、`PlaceCtx`、`BlockView`、`Hit`，`Kind::Mod`，行为表的安装；`modtest::Game` 补 `right_click`（走完整个右键）、`sneak`、`tick(n)`、`fill_section`（design.md D13）。函数体写 `todo!()`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 7.2 派子代理写场景测试 `crates/sim/tests/scenario_block_behavior.rs`，覆盖「右键模组方块」（5 个）、「放置模组方块」（4 个）、「邻居变化」（3 个）、「放下和移除」（2 个）、「行为方法直接改世界」（2 个）、「随机刻」（2 个）、「计划刻」的前 2 个、「外形、遮挡和挡光在注册时定下」的 3 个走路场景；"不遮挡的方块不剔除邻居的面"放 `crates/world/tests/scenario_block_behavior.rs`（网格化）；"计划刻随存档"放 `crates/client/src/scenario_block_behavior.rs`。验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 7.3 实现派发：右键（照 `ServerPlayerGameMode#useItemOn`）、放置、`Edits::set` 之后的形状更新和邻居变化、`on_place` / `affect_neighbors_after_removal`、随机刻、计划刻；`BlockCtx` 的读写、计划刻、声音、扔物品。单元测试：原版方块走不到 `Kind::Mod` 分支。验证：sim 层本组场景测试通过；`cargo test -p sim` 通过。
- [x] 7.4 实现注册时的外形、遮挡、挡光（挡光默认照 26.3 `getLightDampening`）。验证：本能力的全部场景测试通过（sim、world、client 三处）；`cargo test -p world`、`cargo test -p phys` 通过。

## 8. 数据附件（能力 `mod-attachments`，`mod-events` 的「处理器通过命令改动世界」）

- [x] 8.1 主代理写接口定义（design.md D7）：`AttachmentType` 和 builder、`AttachData`、`AttachKey`、`Attachments`、`Holder`、`Registrar::attachment`、`Cmd::SetData`、上下文的 `data` / `has_data`。函数体写 `todo!()`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 8.2 派子代理写场景测试：`crates/sim/tests/scenario_mod_attachments.rs` 覆盖「注册附件类型」「第一次取时建默认值」「能挂附件的地方」（2 个）「处理器通过命令改附件」（2 个）；`crates/client/src/scenario_mod_attachments.rs` 覆盖「附件随存档保存」（4 个）「玩家死后的附件」；`crates/sim/tests/scenario_mod_events.rs` 加"改玩家的附件"；第 4 组"初始化时注册的内容在冻结后查得到"补上附件类型的断言。验证：测试能编译，运行时失败。
- [x] 8.3 实现：三种持有者的附件、`SetData` 的执行（方块实体不在时警告）、重生时去掉不保留的、`world.json` 的 `attachments`（只有附件的方块实体也保存，认不得的警告跳过）。验证：本能力的全部场景测试通过；`cargo test -p sim`、`cargo test -p client` 通过。

## 9. 世界事件（能力 `mod-events` 的「世界加载事件」「世界保存事件」「世界卸载事件」）

- [x] 9.1 把 `main.rs` 的 `start_world`、`save_world`、`close_world` 和退出时保存里不依赖窗口和 GPU 的部分搬进 `crates/client/src/session.rs`（design.md D8），一个函数一个提交，只搬不改行为；回到标题和退出两条路都调 `session::close`。验证：每个提交 `cargo test -p client` 通过；`client.exe --offscreen --world rmc-test-session --bench 5 --preset 上次` 退出码为 0，存档目录里有 `world.json`，测完删掉这个世界。
- [x] 9.2 主代理写接口定义：`LevelLoad`、`LevelSave`、`LevelUnload` 三个事件类型和 `session` 里的触发点，函数体写 `todo!()`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 9.3 派子代理在 `crates/client/src/scenario_mod_events.rs` 加三个需求的 6 个场景，用 `session` 的函数在 `rmc-test-*` 临时世界里打开、保存、关闭。验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 9.4 实现触发：`open` 恢复完以后、第一刻之前触发加载；`save` 在 `capture` 之后触发保存；`close` 最后一次保存以后触发卸载、丢掉命令。验证：本组场景测试通过；`cargo test -p client` 通过。

## 10. 窗户模组的方块和物品（`mcwwindows` 的注册部分，`mod-loading` 的「游戏装载的模组列表」「测试时只装一部分模组」）

- [x] 10.1 新建 `mods/mcwwindows`（只依赖 `modapi`），照 26.3 jar 的 `BlockInit` / `ItemInit` 注册 346 个方块（属性、硬度、抗爆、声音、地图颜色、每个状态的形状）、351 个物品、创造模式物品页；`modlist::ALL` 加上它；`README.md` 目录表加 `mods\mcwwindows`、`run\mods\`。文件头写来源。验证：`cargo build --workspace` 通过；`README.md` 里有这两行。
- [x] 10.2 派子代理写场景测试：`crates/modlist/tests/scenario_mod_loading.rs` 加"列表里有窗户"、「测试时只装一部分模组」（2 个）；`mods/mcwwindows/tests/scenario_content_registry.rs` 写"装模组不改原版和老模块的编号"；`mods/mcwwindows/tests/scenario_mcwwindows.rs` 写 `specs/mcwwindows` 里只靠注册就能验证的场景（「方块和物品」的"数量"，「平开窗的外形」的两个走路场景），"创造模式物品页"放 `crates/client/src/scenario_mcwwindows.rs`（`#[cfg(test)]`，第 11 组有了语言文件才能通过，到时一起提交），其余场景在第 12 组写。验证：测试能编译，运行时失败。
- [x] 10.3 实现 `--mods` 参数和 `modlist::start` 的过滤；补齐注册表里窗户方块的形状和属性。验证：本组场景测试通过；`cargo test -p modlist`、`cargo test -p mcwwindows` 通过。

## 11. 模组 jar 的资源和数据（能力 `mod-resources`）

- [x] 11.1 主代理写接口定义（design.md D9）：新建 `crates/modjar`（扫目录、`neoforge.mods.toml`、按命名空间找 jar、读条目、全局装一次），`Registrar::resources_from_jar`，`paths.rs` 的 `mods()`；`assets`、`audio`、`world`（标签）、`sim`（配方、战利品表）里读模组资源的入口；`modtest::windows_jar()`。函数体写 `todo!()`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 11.2 派子代理写场景测试：`crates/modjar/tests/scenario_mod_resources.rs`（「找模组 jar」「不能用的 jar」「jar 缺了或者版本不对」，坏 jar 在 `rmc-test-*` 临时目录里用 `zip` 现场拼）、`crates/assets/tests/scenario_mod_resources.rs`（「按命名空间读资源」「方块状态和模型的写法」「物品模型」「语言」）、`crates/audio/tests/scenario_mod_resources.rs`（「声音」）、`crates/world/tests/scenario_mod_resources.rs`（「标签合并」）、`crates/sim/tests/scenario_mod_resources.rs`（「合成配方」第 1 个、「方块战利品表」）、`crates/client/src/scenario_mod_resources.rs`（"配方查看界面里有它"）、`crates/modtest/tests/scenario_mod_resources.rs`（「不随程序分发」）。验证：测试能编译，运行时失败。
  - 补勾（2026-12-23，归档前核对时发现漏勾）：7 个文件都在 `74a6937` 里加的（子代理写），之后的 11.3～11.7 照它们实现到全部通过。
- [x] 11.3 实现 `modjar`：只读 zip 目录、按需解压；找不到、版本不同、重复、坏 jar、没有实现的 jar 按规格处理。验证：`cargo test -p modjar` 通过。
- [x] 11.4 新增 `tools/方块导出/vanilla_tags.py`，从本机原版 jar 导出原版标签的原样写法到 `crates/world/data/vanilla_tags.json`（单独提交）。验证：脚本退出码为 0；文件里 `mineable/pickaxe` 含 `#minecraft:walls`。
- [x] 11.5 实现标签合并（原版原样写法 + 老模块成员表 + 模组 jar，照 `TagLoader` 展开）和配方、战利品表的读取（design.md D9）。单元测试：不装模组时展开结果和 `blocks.bin` 里的成员表逐个标签一样。验证：world、sim 两处本组场景测试通过；`cargo test -p world`、`cargo test -p sim` 通过。
- [x] 11.6 `assets`：资源按命名空间找来源，去掉写死的 `assets/minecraft/`；模型父链和贴图跨命名空间、`render_type`、物品模型定义、语言回退；数一遍贴图数组的层数（超 4096 就停下报告用户）。`audio`：读模组的 `sounds.json` 和 `.ogg`。验证：本能力的全部场景测试通过；`cargo test -p assets`、`cargo test -p audio`、`cargo test -p client` 通过；`bench.md` 里记下贴图数组用了多少层。
- [x] 11.7 用测试把窗户 jar 里每个方块状态、每个模型、每张战利品表、每个配方都解析一遍，列出不支持的写法。验证：测试通过，没有不支持的写法；有的话逐个补上或报告用户。

## 12. 窗户的行为（能力 `mcwwindows`）

- [x] 12.1 主代理写接口定义：14 个类各一个实现 `BlockBehaviour` 的结构（方法体 `todo!()`），注册时接上。验证：`cargo check --workspace --all-targets` 通过。
- [x] 12.2 派子代理在 `mods/mcwwindows/tests/scenario_mcwwindows.rs` 写 `specs/mcwwindows` 的其余全部场景（用 `modtest::Game` 和 `modtest::windows_jar()`）；要真实渲染才能看到的放进第 13 组的截图自测。验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 12.3 照 26.3 字节码逐个类移植（design.md D10），文件头写来源，和 1.21.1 源码不一样的地方写注释；在 26.3 里失效的地方照原样，代码里写明。验证：本能力的全部场景测试通过；`cargo test -p mcwwindows` 通过。

## 13. 收尾

- [x] 13.1 端到端测试：client 加测试视图 `--ui-test windows`（design.md D13），在 `tools/` 写截图检查脚本：窗户所在的格子里没有缺失贴图的品红色；再写一个脚本用 `--world rmc-test-*` 开新世界、退出，检查 `world.json` 的版本是 3、区域文件名表里没有不带 `:` 的名字，跑完删掉世界。验证：两个脚本都能运行，产出截图和检查结果。
- [x] 13.2 统一审查：按 `docs/review-and-testing.md`「审查循环」派功能审查和稳定性能审查，改动从提案提交算起；按模块拆（world 注册表、sim 行为和附件、client 存档和 session、assets / modjar、mods/mcwwindows）。稳定性能审查重点：旧存档和认不得的名字有没有丢数据或崩的路径；读 jar、读 json 时坏数据会不会崩；`Kind::Mod` 分支和 `Edits::set` 的检查是不是只多一次查表；名字查找有没有分配；注册表 `install` 的顺序。功能审查重点：每个场景都有测试，测试没被削弱；窗户的行为抽查和 26.3 字节码对不对得上。记录写进 `review.md`。验证：本轮审查没有采纳的意见。
- [x] 13.3 用 merge 把最新的 main 合进分支，跑 `cargo build --release --workspace` 和 `cargo test --workspace`。验证：全部通过。
  - 13.4 返工改了代码，重跑（2026-12-23）：先把 main（`cfc8663`）merge 进来（`4f3f449`），在 `4f3f449` 上 `cargo build --release --workspace` 通过，`cargo test --workspace` 73 个测试二进制全部通过，0 失败。
  - 13.5 加了试玩测试视图（client），再跑一次（2026-12-23，`f538330`，main 没有新提交）：`cargo build --release --workspace` 通过，`cargo test --workspace` 73 个测试二进制全部通过，0 失败。
- [x] 13.4 端到端：跑 13.1 的两个脚本；按本文件开头的对照方法跑 `mod-loading` 的「不装新模组时不变慢」（四项基准，客户端带 `--mods incontrol` 的跑分、启动、进世界）和「装上窗户以后的启动时间」。验证：截图检查和存档检查通过；`bench.md` 里各项数字都在规格写的范围里。
  - 结果（2026-12-23）：截图检查、存档检查通过；客户端"不装新模组"的启动、进世界、帧时间都在线内；爆炸、自然生成、随机刻不比 main 慢。挖方块比 main 慢 2.6%～2.8%，二分到 `28a994b`，修了按名字查表（`1058a65`，审查见 review.md 第 6 轮）后仍慢 2.1%～2.8%；带窗户启动三次都不少于 2000 毫秒（main 这次也有两次不少于 2000）。这两项已报告用户，等用户定（`bench.md` 第 4 节）。
  - 返工后重跑（2026-12-23，`bench.md` 第 5 节；返工 `c16b044`、`3f6a938`、`8768739`、`f71fa3e`，审查见 review.md 第 7、8 轮）：截图检查、存档检查通过；带窗户 5 次启动 1361～1487 毫秒、进世界最多 56 毫秒，通过；不装新模组的启动比 main 快 31%，平均帧、1% 低帧不比 main 差；爆炸、自然生成、随机刻不比 main 慢。没过的两项等用户定：挖方块 `8768739` 原样编的产品配置比 main 慢 2.5%～3.6%（同一份代码另一个 exe 和 main 一样，cgu1 + fat 下 +1.2%～1.3%）；`--bench` 的进世界比 main 慢 12.6%～18%（烘焙并行以后启动期间和世界生成抢 CPU，从进程启动到视距加载完成反而早约 300 毫秒）。
  - 用户定（2026-12-23）：这两项是性能问题，记进 `docs/待办.md` 第 7 节，本任务按此勾上。
- [x] 13.5 用户试玩验收（需用户）：进游戏放几种窗户，试开关、竖着连开、连体窗、百叶、护窗板、窗帘，挖下来看掉落；用一个改动前的存档进游戏，看方块和物品都在。验证：用户确认。
  - 用户定（2026-12-23）：由我自己启动客户端、截图验证。加了测试视图 `--ui-test windows-play:<place|use|dig>`（design.md D13，`95647f1`、`98c0f79`，审查见 review.md 第 9 轮），走玩家真实的放置、右键、挖掘：
    - place：竖排平开窗叠三格；连体窗一行三格自动连成 `single_r/m/l`；百叶窗、护窗板（朝北放成 `facing=east`，同场景测试「护窗板放下」）、窗帘、哥特窗都放下了，截图里贴图都对。
    - use：右键竖排中间那格，三格一起 `open_right`；右键一个百叶窗，并排两个一起 `raised`；护窗板 `open=true`；窗帘 `tied=left`；右键一个哥特窗，并排两个一起 `open=true`。
    - dig：生存模式拿铁斧挖竖排顶格、一个百叶窗、护窗板、连体窗一头，各掉 1 个自己，连体窗剩下两格重算成 `single_r/single_l`。
    - 改动前的存档：main 的客户端用 `--world rmc-test-old-* --ui-test things` 建世界（存档版本 2），复制到本分支用 `--ui-test shot` 打开（读档改过的方块 106 个），退出后存成版本 3 并留下 `.bak`。背包里没被测试视图重设的 9 格（含带烟花数据的 64 个烟花）、22 个相框、5 个盔甲架、9 只生物、两个区域文件的名表都对得上；老模块物品存成了 `warbornrenewed:*` 的完整 id（design.md D5），再读再存一次和第一次逐项一样。截图里木板墙、相框、盔甲架装备、蜂巢都在。
  - 用户看过截图，确认通过（2026-12-23）。
- [x] 13.6 收尾说明：向用户报告完成的功能、全量测试和端到端测试的结果（含 `bench.md` 的数字）、审查记录的位置，以及照原模组保留的 26.3 原样行为（design.md D10 列的几条，含哥特窗连动没有深度上限、相连太多会崩）、存档版本 3 以后旧程序打不开（要备份）。验证：报告已发给用户，用户回复确认。
  - 报告已发（2026-12-23），用户回复确认。`c16b044` 不拆。

## Workflow follow-up

- 用户确认后，在分支上归档本变更（`/openspec-archive-change`），再用 `git merge --no-ff` 合回 main。合并提交写明变更名、包含的功能、全量测试和端到端测试的结果（含跑分数字）、审查记录的位置。
- 合并后删掉 `change/mod-registry` 分支。
