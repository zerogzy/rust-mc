# Tasks

1. 每组先写接口定义（函数体 `todo!()`），派子代理写场景测试，再写实现和单元测试，单项测试过了提交。失败的场景测试不单独提交。
2. 自查记录写在本变更目录的 `review.md`。
3. 标“需用户”的任务要先经用户同意；用户不在时停下那一项，接着做别的，在收尾说明里提出来。

照 `docs/冲刺.md` 的临时例外：不派审查子代理，任务做完主代理自查一次；不逐组跑分；全量测试和端到端过了直接归档合回。最晚 2026-12-25 02:00 合回。

**砍线**：来不及时先砍第 5 组（渲染器），再砍第 4 组里投掷器和按方块登记那几个场景。砍了的从规格里拿掉、记进 `debt.md`，收尾说明里写明。第 1 到 3 组不砍。2026-12-25 00:30 还没进第 6 组就开始砍。

每组开始前：`git fetch origin`，main 有新合并就 `git merge origin/main`；看 C 盘空闲（不到 60 GB 停下告诉用户）；看 `e2e.lock` 是不是 `跑分`（是就等）。cargo 用 PowerShell 跑。

场景测试的子代理只看 `specs/`、`design.md`、接口定义和公共测试辅助，不看实现；每个场景一个测试，函数上方注释写「能力 / 需求 / 场景名」；只写测试文件。

## 1. 菜单类型和界面（`mod-menus`）

- [ ] 1.1 接口定义：`crates/sim/src/menu.rs`（D1）、`Registrar::menu_type`、`Menu::Mod`、`BlockCtx::open_menu`（D2）、`crates/modapi/src/client/menu.rs`（D3）、`crates/client/src/gui/screen/modmenu.rs`；`crates/modtest/src/testmenu.rs` 加 `bin`、`no_screen` 和三个注册失败的模组。验证：`cargo check --workspace --all-targets` 有 `Finished`。
- [ ] 1.2 派子代理写测试：注册的场景放 `crates/sim/tests/scenario_mod_menus.rs`，界面的场景放 `crates/client/src/scenario_mod_menus.rs`。验证：需求「注册菜单类型」「方块打开自己的菜单」「格子的规则」「Shift 点击按菜单的搬法」「注册界面」共 16 个场景各有一个测试，能编译，现在是失败的。
- [ ] 1.3 实现和单元测试。先读 26.3 的 `AbstractContainerMenu.doClick`、`AbstractContainerScreen`。验证：`cargo test -p sim --lib --test scenario_mod_menus`、`cargo test -p client --bins scenario_mod_menus`、`cargo test -p modapi` 全过。
- [ ] 1.4 提交前自查（`git diff --stat` 行数对得上，没改已有测试的断言，新代码在新文件）并提交。验证：`cargo test -p sim`、`-p modapi`、`-p modtest`、`-p client` 全过，`git status` 干净。

## 2. 方块实体的每刻、数据、名字（`mod-menus`）

- [ ] 2.1 读 `docs/review-and-testing.md` 的「稳定性能审查必查项」。接口定义：`BlockEntityData`、`BlockEntityType` 的 `data`、`ticker`、`copies_name`，`BlockEntity.extra`，`BlockCtx::data`、`items`、`set_item`（D4、D5、D6）；`bin` 用上它们。验证：`cargo check --workspace --all-targets` 有 `Finished`。
- [ ] 2.2 派子代理写测试：每刻和掉落的场景放 `crates/sim/tests/scenario_mod_block_entity.rs`，存档和标题的场景放 `crates/client/src/scenario_mod_block_entity.rs`。验证：需求「方块实体每刻回调」「方块实体自己的数据随存档」「自定义名字」共 10 个场景各有一个测试，能编译，现在是失败的。
- [ ] 2.3 实现和单元测试。验证：上面两个测试程序全过；第一波的 `scenario_block_entity`（sim 和 client）全过；存档版本号没变。
- [ ] 2.4 提交前自查同 1.4，提交。验证：改过的 crate 的测试全过，`git status` 干净。

## 3. 漏斗、处理器、比较器（`mod-capabilities`）

- [ ] 3.1 接口定义：`crates/sim/src/capability.rs`（D7）、`Registrar::item_handler_block_entity`、`item_handler_block`，`BlockBehaviour` 的两个比较器方法和 `ComparatorCtx`（D8），`BlockEntityType::not_container`；测试模组加 `vault`、`sealed`、`shredder`。验证：`cargo check --workspace --all-targets` 有 `Finished`。
- [ ] 3.2 派子代理写测试 `crates/sim/tests/scenario_mod_capabilities.rs`。验证：`mod-capabilities` 除试点以外的 19 个场景各有一个测试，能编译，现在是失败的。
- [ ] 3.3 实现和单元测试。先读 NeoForge 的 `VanillaInventoryCodeHooks`、`ItemUtil`。验证：`cargo test -p sim --lib --test scenario_mod_capabilities` 全过。
- [ ] 3.4 提交前自查同 1.4，提交。验证：`cargo test -p sim`、`-p modtest` 全过，`git status` 干净。

## 4. 试点 Macaw 家具

- [ ] 4.1 `mods/mcwfurnitures/src/menu.rs` 照 jar 注册 `example_chest` 的菜单和界面；柜台登记物品能力、`has_analog_output_signal`（D9）。实现前用 `javap` 的结果逐个数字核对规格。验证：`cargo check --workspace --all-targets` 有 `Finished`。
- [ ] 4.2 派子代理写测试：`mods/mcwfurnitures/tests/scenario_mod_menus_pilot.rs`（6 个场景），读 jar 的那个文件加进 `tools/ci/test.ps1` 的本机清单，找不到 jar 直接失败。验证：6 个场景各有一个测试并且通过；第一波的 `scenario_mcwfurnitures`、`jar_coverage` 照旧全过。
- [ ] 4.3 提交前自查同 1.4，另看没有 jar 和从 jar 解出来的文件；提交。验证：`cargo test -p mcwfurnitures` 全过，`git status` 干净。
- [ ] 4.4 需用户：第二样带格子的家具（厨房吊柜，D9）要改现行 `mcwfurnitures` 规格里“正好 96 个”。用户同意以后再做；没答复就记进 `debt.md`、写进收尾说明。验证：两处都写了。

## 5. 方块实体渲染器（`mod-menus`）

- [ ] 5.1 接口定义 `crates/modapi/src/client/block_entity.rs`（D10）；`bin` 注册一个渲染器，把格子 0 的东西画在方块上面。验证：`cargo check --workspace --all-targets` 有 `Finished`。
- [ ] 5.2 派子代理写测试 `crates/client/src/scenario_mod_block_entity_renderer.rs`（2 个场景）。验证：能编译，现在是失败的。
- [ ] 5.3 实现、自查、提交。验证：`cargo test -p client`、`-p modapi` 全过，`git status` 干净。

## 6. 收尾

- [ ] 6.1 试玩视图：`--ui-test mod-menus-play:hopper`（柜台上放漏斗、扔进东西、打开柜台看见）走真实输入；模组菜单的画面用装了测试模组的离屏截图。验证：命令能跑完、出截图。
- [ ] 6.2 自查一次，写 `review.md`：场景对照表（规格的每个场景对应哪个测试）；通读 `git diff origin/main...HEAD` 找会崩的、坏存档的、展示看得出来的；抽查 jar 数值。查出这三类就返工，别的记 `debt.md`。验证：表里的场景数和规格一样，没有空着的。
- [ ] 6.3 写 `debt.md`：design.md 的 Non-Goals 11 条和做的时候发现的。`docs/总纲/计划.md`「进度」的「模组接口」末尾加一行，单独提交；踩坑记录有就写。验证：11 条都在。
- [ ] 6.4 拿 `merge.lock`，`git merge origin/main`，再跑全量测试两半：推分支等 CI（按完整哈希找运行），本机 `pwsh tools/ci/test.ps1 -Local`。推之前看 `git log --stat origin/main..HEAD`。验证：两半在同一个提交上都过。
- [ ] 6.5 端到端：`cargo build --release --workspace`，看 `client.exe` 的修改时间；跑 6.1 的视图和展示清单的 16 个视图（`demo\run.ps1 -Root <本 worktree> -Who mod-menus`），逐张看截图；和 main 对照跑一次 `bench_hooks` 四项和客户端 `--bench`，记进 `bench.md`。跑之前拿 `e2e.lock`。验证：截图符合规格，没有一项比 main 慢 1.5 倍以上。
- [ ] 6.6 归档（`/openspec-archive-change mod-menus`），照 `docs/冲刺.md` 的步骤合回 main、推送、删分支和 `merge.lock`。验证：`origin/main` 上有合并提交，两个新能力在 `openspec/specs/` 里。
- [ ] 6.7 收尾说明：做了什么；和冲刺文档不一样的两处；要用户定的事；怎么演示；欠的账。
