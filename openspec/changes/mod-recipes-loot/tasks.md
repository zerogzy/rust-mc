# Tasks

每组是一个功能。组内先写接口定义，派子代理写场景测试，再写实现和单元测试；单项测试通过后一起提交，接着做下一组。失败的场景测试不单独提交。审查记录写进本变更目录的 `review.md`。标"需用户"的任务，要先经用户同意或由用户完成（本变更没有）。

例外和几个会话同时做的规矩见 `docs/冲刺.md`（对不上时以它为准）：不派审查子代理，任务做完主代理自查一次；不逐组跑分；全量测试和端到端过了直接归档合回。worktree 是 `C:\Users\12953\Desktop\rust-mc-wt\recipes`。

砍线：最晚 2026-12-25 08:00 合回。05:00 还没开始的组整组砍掉，先砍第 5 组，再砍第 4 组，规格里对应的需求拿掉，记进 `debt.md`。

场景测试的子代理只看本变更的 `specs/`、`design.md` 和接口定义，不看实现，可以读公共测试辅助（`crates/modtest`、`scenario_mod_resources.rs` 开头的辅助）。测试注释按「能力 / 需求 / 场景名」写。一个子代理只写一个测试文件。

全程守住：不削弱测试，`scenario_mod_resources`、`mcwwindows`、`mcwfurnitures`、`waddles`、`scenario_entity_goals` 的现有断言一条不改；没有 jar、没有修改器时原版和老模块的配方、掉落不变；临时目录用 `rmc-test-` 前缀；整仓编译前先数 `rustc` 进程，多于 10 个就等。

## 1. 接口定义

- [x] 1.1 `crates/sim/src/recipes.rs`、`loot.rs`、`hooks/data.rs` 写类型和签名（函数体 `todo!()`）：`Recipe`、`RecipeType`、`RecipeHolder`、`RecipeCx`、`LootModifier`、`LootCx`、`DataTypes`，`Registrar` 的 `recipe_type`、`recipe_serializer`、`loot_modifier`，`Rules` 的 `recipes`、`recipe_for`、`recipe_by_id`、`drops_exploded`，`rules::build_with`（爆炸半径走 `Edits::explode_with`）；`modapi` 导出。验证：`cargo check -p sim -p modapi --all-targets` 通过。和第 2 组一起提交。

## 2. 配方

- [x] 2.1 派子代理写 `crates/sim/tests/scenario_mod_recipes.rs`：`mod-recipes` 的全部场景，除了「切石机界面」「配方书和配方查看界面」（放 client 的单元测试，见 2.4）和「Macaw 的 960 条」（见 6.1）。验证：能编译，因为没有实现而失败。
- [x] 2.2 实现注册、解析、查询（design.md D1）。验证：`cargo test -p sim --lib --test scenario_mod_recipes` 里这几个场景通过。
- [x] 2.3 实现切石、熔炉、营火（D2）。验证：`scenario_mod_recipes` 全部通过。
- [x] 2.4 client：配方书和配方查看界面按 `station` 分。派子代理写 `crates/client/src/scenario_mod_recipes.rs` 的「切石机界面」「配方书和配方查看界面」。验证：`cargo test -p client --bins scenario_mod_recipes` 通过。
- [x] 2.5 提交前自查和提交：场景都有测试，没有改弱断言。验证：`cargo test -p sim`、`cargo test -p client` 通过。

## 3. 战利品表

- [x] 3.1 派子代理写 `crates/sim/tests/scenario_mod_loot.rs`：需求「池和条目」「函数和数值」「条件」「旧键不起作用」的场景，除了「Macaw 的战利品表」（见 6.1）。验证：能编译，因为没有实现而失败。
- [x] 3.2 实现 `loot.rs` 的解析和掷（D3、D4），`rules/jar.rs` 的方块表改用它；单元测试：数值提供器各一条，坏 json（缺 `rolls`、`rolls` 是负数或巨大的数、条目不是对象）返回错误或不掉，不 panic、不卡死。验证：`cargo test -p sim --lib --test scenario_mod_loot --test scenario_mod_resources` 通过。
- [x] 3.3 实现爆炸半径（D5、D6）。验证：`scenario_mod_loot` 里这几条需求的场景全过。
- [x] 3.4 提交前自查和提交。验证：`cargo test -p sim -p mcwwindows -p mcwfurnitures` 通过。

## 4. 模组实体的战利品

- [x] 4.1 派子代理写 `crates/sim/tests/scenario_mod_loot_entities.rs`：需求「模组实体的战利品」。验证：能编译，因为没有实现而失败。
- [x] 4.2 实现（D7）。验证：`cargo test -p sim --lib --test scenario_mod_loot_entities --test scenario_entity_goals` 通过。
- [x] 4.3 提交前自查和提交。验证：`cargo test -p sim -p waddles` 通过。

## 5. 全局战利品修改器

- [x] 5.1 派子代理写 `crates/sim/tests/scenario_mod_loot_modifiers.rs`：需求「全局战利品修改器」。验证：能编译，因为没有实现而失败。
- [x] 5.2 实现（D8）。验证：`cargo test -p sim --lib --test scenario_mod_loot_modifiers` 通过。
- [x] 5.3 提交前自查和提交。验证：`cargo test -p sim` 通过。

## 6. 试点 jar

- [x] 6.1 主代理写 `crates/sim/tests/jar_recipes_loot.rs`：「Macaw 的 960 条」「Macaw 的战利品表」，加进 `tools/ci/test.ps1` 的本机清单；8 个 jar 从 `rust-mc-wt\jars\` 复制到 `run/mods/`。不派子代理：数量要对着 jar 核。验证：`cargo test -p sim --test jar_recipes_loot` 通过；临时挪走一个 jar 时失败，信息里有缺的文件名和 `run/mods`。提交。

## 7. 收尾

- [x] 7.1 场景对照表写进 `review.md`。验证：场景数和规格一致，每个都有测试名。
- [x] 7.2 自查一次（`docs/冲刺.md` 例外 2）：通读 `git diff origin/main...HEAD`，按 `docs/review-and-testing.md` 的稳定性能必查项看，和 26.3 源码抽查。结果写进 `review.md`。验证：三类问题都改掉了，其余在 `debt.md`。
- [x] 7.3 写 `debt.md`：Non-Goals 逐条、旧键和 `random_chance` 要用户定的两件、现有规格要改的两句。验证：都找得到。
- [x] 7.4 `docs/总纲/计划.md`「进度」的「模组接口」末尾加一行，单独提交。验证：这个文件只多一行。
- [ ] 7.5 拿 `merge.lock`，合 `origin/main`，全量测试：推分支等 CI，同时本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上。验证：都通过。
- [ ] 7.6 端到端：本机 `cargo build --release --workspace`，跑展示清单 `rust-mc-wt\demo\run.ps1`，逐张看截图。兼容桥已合回的，加拍一张放着安山岩的切石机。验证：退出码 0，截图符合规格。
- [ ] 7.7 和 main 对照跑一次性能（`bench_hooks` 四项、客户端 `--bench`），写进 `bench.md`。验证：没有一项慢到 1.5 倍；有就当场处理。
- [ ] 7.8 踩坑记录，有就单独提交。验证：`lessons.md`、`lessons-summary.md` 都改了，或者没有要记的。
- [ ] 7.9 归档，`git merge --no-ff` 合回 main，推送，删分支，删 `merge.lock`。验证：`origin/main` 含合并提交。
- [ ] 7.10 收尾说明：做了什么、砍了什么、要用户定的事。验证：三样都有。
