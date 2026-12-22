# Tasks

每组是一个功能。组内先写场景测试，再写实现和单元测试；单项测试通过后一起提交，接着做下一组。失败的场景测试不单独提交。审查记录写进本变更目录的 `review.md`。标"需用户"的任务，要先经用户同意或由用户完成。

场景测试交给子代理写：子代理只看本变更的 `specs/`、`design.md` 和接口定义，不看实现代码；测试函数上的注释按「能力 / 需求 / 场景名」写明对应哪个场景。

## 1. 改前基准（测试工具，不写场景测试：它只产出数字，不验证规格行为）

- [x] 1.1 按现在的接口写 `crates/sim/src/bin/bench_hooks.rs`，测三项：在填满石头的测试世界里用 `Edits::dig` 挖 10 万格的每格耗时；爆炸 1000 次的每次耗时；自然生成跑 1000 刻的每刻耗时。每项先预热，再取 5 轮的中位数。验证：`cargo run --release -p sim --bin bench_hooks` 退出码为 0，输出这三项数字。
- [x] 1.2 在动其他代码之前跑改前数字：`bench_hooks` 的三项，以及 release 客户端 `target\release\client.exe --offscreen --bench 30` 的平均帧时间和 1% 最低帧。记进 `openspec/changes/mod-event-bus/bench.md`，写明命令、机器、提交号。验证：`bench.md` 里有这些数字和对应的提交号。

## 2. 模组的定义和启动检查（能力 `mod-loading`）

- [x] 2.1 主代理写接口定义：`crates/sim/src/hooks/mod.rs` 里的 `ModDef`、`Registrar`（`on`、`rules_dir`）、`Prio`、`Hooks`（`Hooks::empty()`）、`Env`、`build(mods, env) -> Result<Hooks, String>`，函数体写 `todo!()`；新建 `crates/modapi`（重新导出这些）和 `crates/modlist`（`pub static ALL`，先为空）。验证：`cargo build --workspace` 通过。
- [x] 2.2 派子代理按 `specs/mod-loading` 写场景测试 `crates/sim/tests/scenario_mod_loading.rs`，测试用的模组定义在测试文件里。覆盖除「游戏装载的模组列表」以外的全部场景；那两个场景放到第 8 组，写在 `crates/modlist/tests/scenario_mod_loading.rs`。验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 2.3 实现 `build` 的启动检查：id 格式照 `Identifier.isValidNamespace`、不许 `minecraft`、不重复、依赖存在且在前。实现按列表顺序初始化、处理器按（优先级，模组位置，注册顺序）排序后冻结。在 `hooks/mod.rs` 里写 id 格式的单元测试，逐个对照原版允许和不允许的字符。验证：`cargo test -p sim --test scenario_mod_loading` 全部通过，`cargo test -p sim` 通过。
- [x] 2.4 文档：`README.md` 的模块表加上 `modapi`、`modlist` 两行；`crates/modapi/src/lib.rs` 开头写清楚"模组只依赖这个 crate，不够用往这里加"，并列出重新导出的清单。验证：`README.md` 里有这两行；`cargo doc -p modapi --no-deps` 退出码为 0。

## 3. client 的测试辅助（测试工具，不写场景测试：只搬现有的测试代码）

- [x] 3.1 把 `crates/client/src/interact.rs` 测试里的 `Flat` 测试世界和 `nobody()` 抽到 `crates/client/src/testkit.rs`（`#[cfg(test)]`），`interact.rs` 的测试改用它。验证：`cargo test -p client` 通过，`carry_on` 等现有测试的个数和断言都不变。

## 4. 事件总线和 sim 里的触发点（能力 `mod-events`，sim 这一层）

- [x] 4.1 主代理写接口定义：10 个事件类型，`MobSpawn` 的原因（自然生成 / 刷怪蛋），`Actor`，`Ctx`（世界信息、随机数、命令、层数），`Cmd`，`Hooks` 的各个触发函数，`Level::set_hooks` / `Mobs::set_hooks`，`Level` 新增的 `clock` / `census` / `hook_rng`，`Mobs::spawn_egg`，`Edits::dig` 改为接收 `&Actor`（调用方跟着改成传 `Actor`）。函数体写 `todo!()`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 4.2 派子代理写 sim 这一层的场景测试 `crates/sim/tests/scenario_mod_events.rs`，照 `machines.rs` 的写法实现 `View`。
  - 放在这一层的场景：处理器的调用顺序（2 个）；取消挡住后面的处理器；掉落列表的修改往后传；换方块；扔出物品；连锁拆方块停在第 8 层；同种子同操作结果一样；事件上下文里的世界信息（4 个，测试里自己调用 client 每刻会调的写 `clock`、`census` 的函数）；事件里的玩家信息；爆炸不触发；掉落事件（5 个）；方块被破坏事件（2 个）；刷怪蛋带原因；改血量和不会消失；自然生成带原因；生物掉落事件（2 个）。
  - 放到第 5 组 client 层的场景：取消后命令照样执行；给玩家物品，放不下的掉在脚下；扣血、着火、药水效果、提示；不装模组挖石头；取消挖掘；放置事件（2 个）；左键（2 个）；右键（2 个）；使用物品（2 个）；取消刷怪蛋；玩家每刻（2 个）。
  验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 4.3 实现 `Hooks` 的触发：按序调用、取消即停、命令按顺序执行、层数上限 8（超过丢掉，每次操作只警告一次）、`hook_rng` 拷进拷出；`SetBlock` / `Break` / `Drop` 在 `Edits` 里执行，玩家命令放进 `lv.events`。写单元测试：排序、层数上限、没有处理器时不分配内存。验证：`cargo test -p sim --lib hooks` 通过。
- [x] 4.4 在 `Edits::dig`、`Edits::destroy`、爆炸的掉落和移除处、`Edits::place` 接上 `BreakBlock` / `BlockDrops` / `BlockBroken` / `PlaceBlock`，位置照 design.md D7。验证：4.2 里挖、掉落、放置、爆炸相关的场景测试通过。
- [x] 4.5 `Mobs`：`populate` 和新的 `spawn_egg` 触发 `MobSpawn`（上下文的数量按当前列表现数）；`loot` 改成先收集列表、触发 `MobDrops`、再按列表掉出，并把 `View` 传给 `loot`；加从 `Mobs` 数出每种生物数量、写进 `Level.census` 的函数。InControl 的旧钩子暂时照旧调用，第 8 组再拆。验证：4.2 里生物相关的场景测试通过。
- [x] 4.6 验证：本组 sim 层的全部场景测试通过（`cargo test -p sim --test scenario_mod_events`），`cargo test -p sim` 的已有测试全部通过，`cargo check --workspace --all-targets` 通过。

## 5. client 的触发点和玩家命令执行（能力 `mod-events`，client 这一层）

- [x] 5.1 主代理写接口定义：`crates/client/src/hooks.rs` 里执行玩家命令的函数，以及左键、右键、使用物品、玩家每刻的触发调用点，函数体写 `todo!()`。验证：`cargo check -p client --all-targets` 通过。
- [x] 5.2 派子代理写 client 层的场景测试 `crates/client/src/scenario_mod_events.rs`（`#[cfg(test)]` 挂进 `main.rs`，用 `testkit.rs`），覆盖 4.2 里分到第 5 组的全部场景。验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 5.3 实现：
  - 玩家命令的执行，由 `client/src/control.rs` 的 `apply` 改写到 `hooks.rs`；每刻取出 `lv.events` 里的玩家命令执行；
  - 在 `start_destroy`、右键流程开头、没指着方块的右键使用处、`camera.rs` 玩家每刻处触发事件；
  - `destroy()` 按 `dig` 的结果决定扣不扣耐久、加不加疲劳；刷怪蛋改走 `Mobs::spawn_egg`，取消时不扣；
  - 每刻写 `Level.clock` 和 `Level.census`；
  - 启动时用 `modlist::ALL` 调 `build`，失败时打印信息并以非 0 退出码退出；进世界时（`open_world`）给 `Level` 和 `Mobs` `set_hooks`。
  验证：本组 client 层的全部场景测试通过（`cargo test -p client scenario_mod_events`），`cargo test -p client` 的已有测试全部通过。

## 6. 瞬间熔炼和草帽（能力 `kaleidoscope-drops`）

- [x] 6.1 主代理写接口定义：`crates/sim/src/hooks/legacy.rs` 的 `register(&mut Registrar)`，函数体写 `todo!()`；`build` 在所有模组之前调用它。文件开头写遗留标注：属于森罗厨房 / 森罗烧烤，迁食物模组时搬进 `mods/`，别照抄这种注册方式。验证：`cargo check --workspace --all-targets` 通过。
- [x] 6.2 派子代理按 `specs/kaleidoscope-drops` 写场景测试 `crates/sim/tests/scenario_kaleidoscope_drops.rs`，覆盖全部场景；玩家的效果和头盔格通过 `Actor` 给。验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 6.3 实现两个 `BlockDrops` 处理器（瞬间熔炼照 `InstantSmeltingEffect.onGetDrops`，把 `smelted` 挪过来；草帽照 `CropDropHandler.onBlockBreak`）；删掉 `Edits.smelt`、`Edits.hat`，以及 `client/src/interact.rs` 里给它们赋值的代码。验证：`cargo test -p sim --test scenario_kaleidoscope_drops` 全部通过，`cargo test -p sim` 和 `cargo test -p client` 通过。

## 7. 模组的测试辅助 `crates/modtest`（测试工具，不写场景测试：它是给第 8 组用的工具）

- [x] 7.1 新建 `crates/modtest`（只给 `mods/*` 做 dev-dependency），内容照 design.md D13：测试世界、用一组 `ModDef` 和规则目录建 `Level` + `Mobs` + `Hooks`、挖 / 放 / 爆炸 / 刷怪蛋 / 杀生物的辅助函数、直接触发 client 那几个事件并返回"是否取消 + 交出的命令"、临时规则目录 `rmc-test-<进程号>-<序号>-rules`（系统临时目录下，测完自动删除）。写单元测试：临时目录在 drop 后不存在；用空模组列表挖石头掉 1 个圆石。验证：`cargo test -p modtest` 通过。

## 8. InControl 成为第一个模组（能力 `incontrol-rules`，以及 `mod-loading` 的「游戏装载的模组列表」）

- [x] 8.1 断开 InControl 的旧钩子（单独提交）：删掉 `interact.rs` 的 4 处检查和 `herd`，`camera.rs` 的 `set_world` / `effects` 调用，`mob/mod.rs` 的 spawn / loot 规则应用，`main.rs` 的 `sim::control::load`，`client/src/control.rs` 整个文件；`essentials.rs` 借用的 `sim::control::roll` 换成 essentials 自己的随机数。验证：`grep -rn "sim::control" crates` 没有结果，`grep -rn "crate::control" crates/sim/src` 只剩 `control.rs` 自己的；`cargo build --workspace`、`cargo test -p sim`、`cargo test -p client` 通过。
- [x] 8.2 移动文件（单独提交，只改路径和 `use`）：`git mv crates/sim/src/control.rs mods/incontrol/src/rules.rs`；新建 `mods/incontrol/Cargo.toml`（只依赖 `modapi` 和 `serde_json`）和 `src/lib.rs`；根目录 `Cargo.toml` 的 `members` 加 `"mods/*"`；sim 的 `lib.rs` 删掉 `pub mod control`；`modapi` 补上 `rules.rs` 要用的重新导出。验证：`git log --follow mods/incontrol/src/rules.rs` 能看到原来在 `sim` 里的提交；`cargo build --workspace`、`cargo test -p incontrol` 通过。
- [x] 8.3 主代理写接口定义：`incontrol::MOD` 和 `init`，函数体写 `todo!()`；把 `&incontrol::MOD` 加进 `modlist::ALL`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 8.4 派子代理写场景测试：`mods/incontrol/tests/scenario_incontrol_rules.rs` 覆盖 `specs/incontrol-rules` 的全部场景（用 `modtest`；规格里"物品栏多了""快捷栏提示"在这一层断言交出了对应的玩家命令）；`crates/modlist/tests/scenario_mod_loading.rs` 覆盖「游戏装载的模组列表」的 2 个场景。验证：测试能编译，运行时因为 `todo!()` 而失败。
- [x] 8.5 实现：`init` 从 `rules_dir` 读 7 个文件放进 `Arc<Rules>`，订阅 7 个事件；`Ask` 改由事件和 `Ctx` 构造；删掉 `RULES`、`CLOCK`、`WEATHER`、`SEED`、`set_world`、`roll`；动作按 design.md D10 换成命令；`rules.rs` 里原来的单元测试 `parse_and_match` 改用 `Ctx` 喂时间（断言不变）。验证：`cargo test -p incontrol --test scenario_incontrol_rules` 和 `cargo test -p modlist --test scenario_mod_loading` 全部通过，`cargo test -p incontrol`、`cargo test -p client` 通过。
- [x] 8.6 文档：`README.md` 的目录表加 `mods\` 一行（每个模组一个 crate，只依赖 `modapi`）。验证：`README.md` 里有这一行。

## 9. 收尾

- [x] 9.1 端到端：把 `bench_hooks` 改到新接口，加上第 4 项（生物数量快照每刻的耗时）；分三种情况跑：没有处理器、InControl 用空规则、InControl 用 10 条规则（规则放在 `rmc-test-` 临时目录）。验证：程序能运行，输出四项数字 × 三种情况。
- [x] 9.2 统一审查：按 `docs/review-and-testing.md`「审查循环」派功能审查和稳定性能审查两个子代理，改动从提案提交算起（`git diff <提案提交>..HEAD`）；sim、client、mods 改动量大时按模块拆。稳定性能审查重点看：规则 json 写坏时会不会崩，挖、爆炸、生成、每刻这些热路径上有没有分配和线性查找，`hook_rng` 和处理顺序是不是确定的，存档格式有没有被动到。记录写进 `review.md`。验证：本轮审查没有采纳的意见。
- [x] 9.3 用 merge 把最新的 main 合进分支，跑 `cargo build --release --workspace` 和 `cargo test --workspace`。验证：全部通过；有失败时按 `docs/review-and-testing.md` 用 `git worktree` 检出 main 对照（main 上已知 11 个失败，见 `docs/待办.md` 第 1 节），分支上不许多出新的失败。
- [x] 9.4 跑改后数字：`bench_hooks` 三种情况，以及 release 客户端 `--offscreen --bench 30`（参数和 1.2 一样），和 1.2 的改前数字一起记进 `bench.md`。验证：没有处理器时，挖和爆炸每格的耗时比改前慢不超过 2%；客户端平均帧时间比改前慢不超过 2%，1% 最低帧不比改前差。
- [x] 9.5 用户试玩验收（需用户）：在 `rules/breakevents.json` 写一条拒绝挖泥土并提示的规则，进游戏挖泥土；再清空规则，确认恢复正常。验证：用户确认提示出现、泥土挖不掉，清空后能挖。
  - 结果（2026-12-22）：用户让主代理代为试玩。release 客户端带 `--ui-test rmc-test-play --preset 上次`（不读写设置、存档和预设），用 SendInput 发真实的鼠标、按键，用游戏的 F2 截图。规则 `[{"block": "minecraft:dirt", "result": "deny", "message": "rmc-test：不许挖泥土"}]`：生存模式空手挖草能挖掉，按住挖泥土 2.5 秒，快捷栏上方出现「rmc-test：不许挖泥土」，泥土还在、没有掉落。规则还原成 `[]` 后重启：2.5 秒挖掉两格泥土，掉落正常，没有提示。截图看过后已删。
- [x] 9.6 收尾说明：向用户报告完成的功能、全量测试和端到端测试的结果（含 `bench.md` 的数字）、审查记录的位置、和改写前、原模组有意不同的行为（design.md D10，其中第 4、5 条要用户确认）。验证：报告已发给用户，用户回复确认。
  - 结果（2026-12-22）：报告已发。用户确认：待确认的事先不处理，记进 `docs/待办.md` 第 4 节（24c9901），归档后合回 main。

## Workflow follow-up

- 用户确认后，在分支上归档本变更（`/openspec-archive-change`），再用 `git merge --no-ff` 合回 main。合并提交写明变更名、包含的功能、全量测试和端到端测试的结果（含跑分数字）、审查记录的位置。
- 合并后删掉 `change/mod-event-bus` 分支。
