# 任务

每组是一个功能：先写场景测试，再写实现和单元测试，单项测试通过后一起提交，接着做下一组。审查记录写进本目录的 `review.md`。没有标「需用户」的任务。场景测试函数的注释写「能力 / 需求 / 场景名」。搬哪些 Horizon 文件见 design.md 的对照表，任务里只写名字。

## 1. 登记和默认组件

- [ ] 1.1 写接口（D1、D7）：`crates/world/src/blocks/builder.rs` 的 `ItemProps` 加三个字段和 `fire_resistant`、`enchantable`、`repairable`（方法体 `todo!()`），加 `RepairItems`；`crates/world/src/blocks.rs` 的 `Item` 加同样三个字段，四处 `Item { … }` 字面量补上默认值。Horizon：没有注册接口，不搬。验证：`cargo check --workspace --all-targets` 通过。
- [ ] 1.2 派子代理写场景测试。注册出错、后面的模组、标签不存在的四条放 `crates/sim/tests/scenario/content_registry.rs`，用本文件的 `built`、`build_err` 和自己的 `ModDef`，看 `Built.registry`；查默认组件的三条也放这里，先 `modtest::install_test_mods()`。`item-data`「物品自己的组件盖过默认的」两条放 `crates/sim/tests/scenario/item_data.rs`。测试物品按 D7 写在新文件 `crates/modtest/src/testprops.rs`，在 `init_a` 最后登记。验证：能编译，新场景因为 `todo!()` 失败（测试物品一登记就会 panic，所以只编译、不跑别的测试）。
- [ ] 1.3 实现：`Builder::item` 检查附魔值；`Builder::finish` 照 `remainders` 的做法解析单个修理物品，别名换成真正的 id；`crates/sim/src/components.rs` 的 `default_of` 在 `own.is_none()` 时给出三个组件（D2）。单元测试：`builder.rs` 里 `"#a:b"`、`"a:b"` 各存成哪一种，写法不对时 panic，写别名时存的是真正的 id；`components.rs` 里给 `minecraft:` 的原版物品写了别的附魔值时仍以导出的表为准。验证：`cargo test -p world --lib`、`cargo test -p sim --lib`、`cargo test -p sim --test scenario -- content_registry::`、`-- item_data::` 通过。
- [ ] 1.4 提交前自查：1.2 的场景全部有测试，报错文字里的 id 都断言了。跑 `cargo test -p world`、`-p sim`、`-p modtest`，再跑 `cargo test --workspace --no-run`。验证：全部通过，提交。

## 2. 引擎的规则看组件

- [ ] 2.1 写接口：`components::can_be_hurt_by(&Stack, Cause) -> bool`、`anvil::is_valid_repair_item(&Stack, &Stack) -> bool`（`todo!()`）；`anvil::materials` 的参数改成 `&Stack`，同时改 `crates/client/src/gui/overlay.rs` 的调用。先搜断言旧写法的测试：`shields.rs`、`shields_jar.rs`、`combat_numbers.rs` 的 `挨打掉盔甲的耐久`、`cauldrons.rs` 的 `岩浆锅烧掉掉落物`、`screen.rs` 的 `anvil_names`，它们的断言都不该变。验证：`cargo check --workspace --all-targets` 通过。
- [ ] 2.2 派子代理写场景测试，验证：能编译，新场景因为没有实现而失败；「原来修得了的照旧」「不是材料的修不了」这类对照在没改的代码上先记下过不过。
  - `crates/sim/tests/scenario/item_data.rs`：铁砧的「用登记的物品修」「用标签里的物品修」「不是材料的修不了」「命令改过的修理材料」「四分之一不到一点」「材料先于合起来」，直接调 `sim::anvil::forge`。
  - `crates/game/tests/scenario/item_data.rs`：「从结果格拿走」，掉落物三条，穿着的装备两条，「战利品表按等级附魔」。都在 `alone` 的子进程里先 `modtest::install_test_mods()`。掉落物照 `cauldrons.rs` 的 `岩浆锅烧掉掉落物`：人站远，免得捡走。每次受伤前把 `vitals.cooldown` 清零、血量加满。附魔的数据包照 `experience_orbs.rs` 的 `mending_game` 写，不读官方 jar。
  - `mods/vanilla_extra/tests/scenario/item_data.rs`（新文件，在 `main.rs` 里登记）：「原来修不了的原版盔甲」「原来修得了的照旧」。
  - `crates/client/src/scenario_jei.rs`：「配方窗口的铁砧页」，在子进程里装 `vanilla_extra`，查 `RecipeSource::anvil` 的结果。
- [ ] 2.3 实现抗伤害（D3、D4）：`crates/sim/src/blocking.rs` 的 `listed` 改成 `pub(crate)`；写 `can_be_hurt_by`；`crates/sim/src/enchantment_helper.rs` 的 `wears_when_hurt` 用它；`crates/game/src/tick.rs` 烧掉掉落物的判断用它，删掉 `netherite`、`ancient_debris`。单元测试：搬 Horizon `damage_resistant_tests.rs` 的「六种物品 × 五种伤害」表，引擎没有的下界合金剑和下界之星换成 `stack` 加补丁，在测试里写明来源；再加组件写坏的三种（没有 `types`、`types` 是数字、整个是字符串）都当作没有。验证：`cargo test -p sim --lib` 通过，`cargo test -p game --test scenario -- item_data::`、`-- cauldrons::`、`-- combat_numbers::` 里除铁砧以外的都通过。
- [ ] 2.4 实现铁砧（D5、D6）：`crates/sim/src/commands/function.rs` 把 `TagBook::item` 的后半段提成一个函数，`TagBook::load` 时先建好 `vanilla_item_tags()`；`commands/args.rs` 的 `Members` 加列出成员的方法；`crates/sim/src/anvil.rs` 搬 Horizon 的 `repairable`、`item_matches`、`is_valid_repair_item`（文件头写来源），删掉 `material`，`repair` 换成原版的次序，`materials` 按组件列出。`mods/vanilla_extra/src/armor.rs` 文件头的「改动」去掉附魔能力、修理材料。单元测试：`Members` 列成员两次的次序一样；标签、单个、一列、写坏的 `items`。验证：本能力的全部场景测试通过；`cargo test -p sim --lib`、`-p sim --test scenario -- item_data::`、`-p game --test scenario -- item_data::`、`-p vanilla_extra --test scenario -- item_data::`、`-- shields::`，`-p client --bins -- scenario_jei::`、`-- anvil_names` 通过。
- [ ] 2.5 提交前自查。在 `crates mods` 里搜 `material(`、`starts_with("netherite")`、`"ancient_debris"`，规则里没有剩下的。变异检查，一次只改一处：岩浆去掉 `InFire`、岩浆去掉 `Lava`、铁砧次序换回去、步长是 0 时不返回、`wears_when_hurt` 换回只认 `is_fire`，各自有对应的场景失败，记进 `review.md`。跑 `cargo test -p sim`、`-p game`、`-p client`、`-p vanilla_extra`，再跑 `cargo test --workspace --no-run`。验证：全部通过，提交。
- [ ] 2.6 派只读子代理对照源码：照 design.md 的对照表，把 `repair`、`can_be_hurt_by`、掉落物和磨损的每个条件和 26.3 逐条对。验证：结果写进 `review.md`，不一样的要么改掉，要么已经写在「和原版不一样的地方」。

## 3. 收尾

- [ ] 3.1 在 `docs/待办.md` 加一条（取下一个空号）：已经搬过来的模组的护甲、工具还没写附魔值、修理材料和防火（`farmersdelight`、`farmers_dislikes`、`kaleidoscope_cookery`、`butchercraft`、`refurbished_furniture`、`warbornrenewed`），再动到那个模组时照它的 jar 补。验证：单独提交。
- [ ] 3.2 写场景对照表进 `review.md`，统一审查：功能、稳定和性能各派一个只读子代理，看 `git diff <提案提交>..HEAD`。验证：本轮没有采纳的意见，或采纳的都不改实现。
- [ ] 3.3 合最新的 main，先跑 `cargo check --workspace --all-targets`，再全量测试：推分支跑 CI 两个 job，本机跑 `pwsh tools/ci/test.ps1 -Local`。新场景都不读模组 jar，不进本机清单。验证：两半都通过，在 CI 的输出里搜到新场景的名字。
- [ ] 3.4 端到端试玩，release 客户端 `--offscreen --size 1280x720 --mods vanilla_extra,jei --ui-test script:<本目录的 play.json>`，走默认的单人路径（服务端在自己的线程上）。脚本：放铁砧，右键打开，用鼠标放进掉了 40 点的皮革头盔和皮革，拍结果格，拿走，再拍；站在岩浆边按丢弃键，扔出普通木棍和 `stick[damage_resistant={types:"#minecraft:is_fire"}]`，连拍 6 张；打开配方窗口的铁砧页，拍皮革头盔那一条。没改同步和协议，不另跑专用服务器。先写下原版该显示什么，再逐张看。验证：退出码 0；头盔的耐久条变长、皮革少 1 个；普通木棍没了、防火的还在；逐条记进 `review.md`。
- [ ] 3.5 归档，写合车交接（`demo/plan/handoff/merge-item-properties.md`）、发 merge_ready（合回 main 由合车会话做），并在留言板告诉模组线 `create-registry` 可以用这三个方法。验证：`openspec validate --all --strict` 通过，交接里的头和 CI 编号一致。
