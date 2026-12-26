# 集成测试合成一两个程序：审查记录

分支 `fix/scenario-binaries`，2026-12-26。每个 crate 的集成测试原来一个文件编一个 exe，现在合成 `scenario`、`integration` 一两个。
只挪测试的位置和它们怎么编成程序，断言、容差、时限、`#[ignore]` 都没有动。按 `docs/冲刺.md` 的做法自查一次，没有派审查子代理。

## 布局

- `crates/<crate>/tests/scenario/main.rs` 加 `<能力>.rs`：场景测试。`mods/<模组>/` 下同样。
- `tests/integration/main.rs` 加 `<名字>.rs`：别的集成测试。sim 另有 `integration_mods/`：装了测试模组的注册表和没装的不能在一个进程里。
- `tests/common/` 在 `main.rs` 里用 `#[path]` 声明一次，模块里 `use crate::common`。
- 必须单独成程序的留在 `tests/` 顶层，文件头写 `//! 单独成一个程序：<原因>`。
- 守门测试 `tools/ci/test_layout.rs`，每个 crate 都引入：顶层有没写原因的文件就失败；模块文件没在 `main.rs` 里声明也失败（不声明就不编译，测试会悄悄不跑）。

## 和要求不同的三处

1. 单项测试写成两条命令：`cargo test -p <crate> --lib` 和 `cargo test -p <crate> --test scenario -- <能力>::`。合成一条的话过滤串对 `--lib` 也生效，单元测试一条都不跑，还显示通过。
2. 守门测试不是见到 `scenario_*.rs` 就失败，写了原因行的放过，否则下面这些也过不了。
3. sim 的集成测试分成 `integration` 和 `integration_mods` 两个，原因见上。

## 单独留成程序的 29 个

| crate | 文件 | 原因 |
|---|---|---|
| sim | `scenario_entity_goals`、`_sounds`、`_spawns`、`_types` | 注册表一个进程只能装一次，各装一份同 id、内容不同的 `rmc_test_e` |
| sim | `scenario_entity_types_builtin` | 要没有任何模组注册实体的注册表 |
| sim | `scenario_entity_inside`、`scenario_multi_player`、`scenario_mod_entity_ai`、`scenario_mod_events` | 各装自带的测试模组 |
| sim | `scenario_mod_loading` | 测的就是装载，自己装注册表 |
| sim | `scenario_mod_block_entity_name`、`scenario_mod_loot`、`_loot_entities`、`_loot_modifiers`、`scenario_mod_recipes`、`scenario_world_rules_mobs` | 模组 jar 表、规则表一个进程只建一次，各要不同的内容 |
| sim | `scenario_mod_resources`、`jar_recipes_loot` | 要装真模组 jar 的注册表 |
| jvmbridge | `scenario_compat_bridge`、`_events`、`_items`、`_menus` | JVM 和注册表一个进程只能装一次，各装不同的测试模组 |
| world | `scenario_block_behavior` | 要装带 `rmc_test_a:watcher` 的注册表 |
| world | `scenario_shaderpack_mesh` | `mesh::set_split` 是全局开关，打开时别的网格测试结果会变 |
| net | `scenario_net_channels`、`scenario_net_limits` | 断言时限，见下一节 |
| mcwfurnitures | `jar_menu_texture`、`scenario_mod_menus_pilot` | 一个要真 jar，一个要没有 jar |
| waddles | `scenario_waddles_spawn` | 要装自己拼的假 jar |

## 合并以后出过的失败

- **`mod_worldgen` 19 条失败**：`testgen::build` 自己写死一份模组列表另建注册表，和全局装上的对不上，方块编号错开。改成共用 `modtest::OWN_MODS`，全过。已记 `docs/lessons.md`。
- **`net` 的 QUIC 测试超时**：合成一个程序跑时失败过 3 条。和空转进程一起钉在 8 个小核上复现：
  - 合成的程序 11 轮里 5 轮有失败；改前分开的程序 8 轮全过；拆开以后的程序跑了 3 轮，`net_channels` 全过，`net_limits` 有 2 轮失败。
  - 各次的背景负载不一样，这几个比例不能直接比。能确定的只有：`net_limits` 的 `fast_despite_loss`、`reliable_over_bad_network` 单独跑也会在重载下失败，不是合并引起的。这两条只放长了客户端的握手时限，服务端还是默认 5 秒，这可能是原因，没有验证。
  - 处理：两个文件单独留，运行条件和改前一样；时限不动，这个老问题留给联机那条线。
- **编译失败一次**：main 给 `commands_world.rs` 新加的 `include_str!("data/…")` 在挪动后差一层目录，git 不报冲突，CI 编译时才发现。改了路径，并核对了测试里全部 `include_*`。

## 没有削弱的证据

- 合入 main 以前，`a18f474a` 和改后各列一次 `-- --list`，去掉模块前缀后对照：原有 3409 条全部对上，个数、`ignored` 状态都不变；多出的 52 条是 26 个 crate 各 2 条守门测试。
- 合入 main 以后（`b6c457e7`），拿源码里 `tests/` 下的 `#[test]` 函数名和 origin/main 对照：两边都是 2236 个，名字一一对上，`#[ignore]` 都是 3 处。最后一次合 main 以后再对一次，结果写在合并提交里。
- 打乱顺序单线程跑：sim 的 `scenario`、`integration_mods` 和 passablefoliage 各 4 个种子，carryon、waddles、ls_spooky_foods、mcwfurnitures、assets、incontrol、modjar、mcwwindows 的 `scenario` 各 6 个种子，全过。没有靠先后顺序才过的。

## 大小

从零编一次全部 debug 测试，合入 main 以前量的：

| | 改前 | 改后 |
|---|---|---|
| 整个 `target\debug` | 15171 MB | 11212 MB |
| 全部测试程序 | 219 个 | 116 个 |
| sim：`build\sim`，集成测试程序 | 2848 MB，62 个 | 1000 MB，19 个 |
| world：同上 | 551 MB，19 个 | 274 MB，4 个 |
| jvmbridge：同上 | 1249 MB，13 个 | 615 MB，6 个 |

规划会话说的 31 GB 是用了很久的 worktree，里面有多次编译攒下的旧产物；这里是只编一次的大小，两个数不能直接比。

## 改 sim 的 lib 一行后重编的耗时

`cargo test -p sim --no-run`，同一个 worktree 里先量改前（`a18f474a`）再量改后（`59f5c919`），各改两次：

| | 第 1 次 | 第 2 次 | 别的会话的 rustc（开始时） |
|---|---|---|---|
| 改前 | 148 秒 | 116 秒 | 9 个、1 个 |
| 改后 | 225 秒 | 180 秒 | 7 个、23 个 |

改后的数字更大，但当时别的会话编译得更多，这组数比不出快慢：**没有证明重编变快，也不能排除变慢**
（合成一个大 crate 以后，几十个能力不能再分开并行编译）。原打算交替着重量并统计 CPU 时间，对照的 worktree 为腾磁盘先删了，合回以后再量。

## `tools/ci/test.ps1` 的错误输入

本机清单分两种写：合成的程序写"程序 → 模块"，单独的写程序名。跑之前先列出测试名核对每一项。
下面八种都实际跑过，全部退出码 1；六种写错的清单，报错都说出了是哪一项：
不存在的单独程序；把 `scenario` 写进单独清单；不存在的合成程序；不存在的模块；会多对上别的模块的过滤串；某个程序下没写模块；不带参数；`-Ci` 和 `-Local` 一起带。

## 自查

- CI 那一半排除的正是本机清单里的，两半合起来不漏：清单只有一份，CI 用它生成 `--skip`。
- 客户端（`crates/client`）的场景测试写在 `src` 里，本来就在一个程序里，没有动。
- 文档、脚本、注释里的旧路径和 `--test scenario_<能力>` 都改了；归档的 OpenSpec 变更和 `docs/lessons.md` 的旧记录保持原样。
