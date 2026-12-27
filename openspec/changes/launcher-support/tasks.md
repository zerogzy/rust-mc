# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」和续期各条。每组是一个功能：先写场景测试，再写实现和单元测试，点名测试通过后本地提交，推 `change/launcher-support-ci` 跑整组测试，过了再推正式分支。cargo 命令都经 `demo\plan\cargo-slot.ps1` 排队。场景测试由子代理写。审查记录写进 `review.md`，没做的写进 `debt.md`。

第一次编译之前，把 `run/presets/上次.json`、`run/mods/`、`shaders/vanilla/`、`run/java-home.txt` 从主工作区复制过来（只复制，不改原件）。

## 1. 游戏目录和自带数据

- [ ] 1.1 `paths.rs` 写接口：`Dirs`、`Dirs::new`、各位置的方法、`paths::init`，函数体 `todo!()`（design.md D1、D2）。验证：`cargo check -p client` 通过。
- [ ] 1.2 场景测试 `crates/client/src/scenario_game_directory.rs`：「指定游戏目录」四个场景、「漏写目录」、「单独指定的目录优先」、「程序自带的数据」两个场景，都直接调 `Dirs::new`，「目录还没有」调建目录的那一步。验证：能编译，因为没实现而失败。
- [ ] 1.3 实现 `Dirs`；`paths.rs` 的自由函数、`packswap.rs`、`shaderpacks.rs` 三处、`modconfig.rs` 改成从它取；`main.rs` 的 `client()` 最前面调 `paths::init`，`parse_args` 跳过 `--game-dir` 的值；天空贴图写不进去时写日志。验证：1.2 全部通过，`scenario_mod_config` 照旧通过。
- [ ] 1.4 单元测试（守门）：`crates/client/src` 里除 `paths.rs` 和测试外没有自己拼 `run` 的代码。验证：通过；把一处改回旧写法时失败。
- [ ] 1.5 `--log`（design.md D9）：`logfile.rs`，`main()` 最前面调。场景测试 `scenario_log_file.rs` 写「输出写进文件」三个场景。验证：先因为没实现而失败，实现后通过。
- [ ] 1.6 自查、提交。验证：CI 在这个提交上通过。

## 2. 兼容桥的 Java

- [ ] 2.1 场景测试「游戏目录里写了 Java」，放 `crates/jvmbridge/tests/scenario_compat_bridge.rs`；断言了旧文字 `run/java-home.txt`、`run/jre` 的测试按 design.md D3 一起改，改了哪几条写进提交说明。验证：因为没实现而失败。
- [ ] 2.2 改 `java_home::places`、`Options`、`build.rs`、客户端和专用服务器的调用。验证：`cargo test -p jvmbridge` 通过；`cargo test -p server --test scenario -- server_mods::` 通过（专用服务器找 Java 的地方不变）；编译时没有"没有找到 JDK 25"的警告。
- [ ] 2.3 自查、提交。验证：CI 在这个提交上通过。

## 3. 启动器交账号

- [ ] 3.1 场景测试「启动器交账号」三个场景，放 `crates/account/tests/scenario/launcher_account.rs`，账号服务器用现有的测试服务器；`account.json` 由测试按规格手写，不用 `Login::save` 生成。不改实现，应当直接通过；不通过说明规格和客户端对不上，先改规格。验证：`cargo test -p account --test scenario -- launcher_account::` 通过。
- [ ] 3.2 自查、提交。验证：CI 在这个提交上通过。

## 4. 四个文件的测试

- [ ] 4.1 `jar_carryon`、`jar_mousetweaks`（design.md D7），登记进 `tools/ci/test.ps1`。验证：本机点名跑通过；把 jar 挪开时失败，不是跳过。
- [ ] 4.2 `jar_shaderpack_verified`：BSL、Complementary，登记进 `test.ps1`。验证：同上。过不了的包记进 `debt.md`，第 5 组不收它。
- [ ] 4.3 自查、提交。验证：CI 在这个提交上通过（这几条不在 CI 上跑）。

## 5. 兼容清单

- [ ] 5.1 `tools/compat/entry.ps1`：给文件和类别，按 sha512 查 Modrinth，打印一项。不写场景测试（工具脚本）。验证：对 AppleSkin 的 jar 打印出项目 `EsAfCjCV`、版本 `6vok7cLb`；给一个 Modrinth 上没有的文件时非 0 退出。
- [ ] 5.2 场景测试（CI）`crates/modtest/tests/scenario/verified_content.rs`：「清单的内容」两个场景、「装到哪」的后缀、「有测试才进清单」两个场景。验证：因为没有清单而失败。
- [ ] 5.3 场景测试（本机）`crates/modtest/tests/integration/jar_verified_files.rs`：「文件对得上」两个场景、「装好以后客户端读得到」，登记进 `test.ps1`。验证：因为没有清单而失败。
- [ ] 5.4 `compat/verified.json`（有测试的 15 个，加第 4 组过了的）和 `compat/README.md`；编号、哈希都用 5.1 的脚本取。验证：5.2、5.3 全部通过。
- [ ] 5.5 自查、提交。验证：CI 在这个提交上通过。

## 6. 收尾

- [ ] 6.1 变异检查 3 处，用 Edit 改，一次一处：`--game-dir` 漏写时不报错；`shaders`、`rules` 只有一个也用 exe 旁边的；清单里改一个字的哈希。验证：各有对应的测试失败，记进 `review.md`。
- [ ] 6.2 主代理自查一次（「临时例外」第 2 条）：场景对照表、通读 `git diff origin/main...HEAD`。验证：`review.md` 写完，要返工的已改完。
- [ ] 6.3 端到端，先拿 `e2e.lock`：把 debug `client.exe` 和 `shaders\`、`rules\` 复制到 `rmc-test-` 临时目录，用 `--game-dir` 指到另一个 `rmc-test-` 目录，`--offscreen` 进默认世界截一张；BSL、Complementary 各截一张 `shaderpack:<包>`。验证：退出码 0，画面正常，临时游戏目录里有客户端写的文件，worktree 的 `run\` 没有新文件。临时目录用完删掉。
- [ ] 6.4 性能没有热路径，不跑分，写进 `debt.md`。
- [ ] 6.5 合最新的 origin/main、归档，本机 `tools/ci/test.ps1 -Local` 和 CI 在同一个提交上通过（成批合回时由最上层跑），留言板报头：分支、完整哈希、CI 运行编号。
