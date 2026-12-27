# 自查

照 `docs/冲刺.md` 只自查一次，没有派审查子代理。场景测试由子代理写。

## 看过的

- 规格 `game-directory`、`verified-content` 的每个场景都有对应的测试，测试上方的注释写着场景名。
- 游戏目录只在 `paths.rs` 里拼；守门测试 `only_paths_builds_run` 查别的文件有没有自己拼 `run`，合进 I 车以后还过。
- `paths::init` 在读模组、写任何文件之前调；没调过的（测试、工具）用默认的 `run`。
- `--log` 的两个输出共用一个文件句柄，写的位置是同一个，不会互相盖掉。
- 专用服务器找 Java 的地方没变，还是 `<目录>/run`。
- 令牌：`--log` 和错误文字里没有打印 `account.json` 的内容。

## 端到端

release `client.exe`，持 `e2e.lock`，游戏目录都是 `rmc-test-` 临时目录。

- 从启动器启动：主菜单 → 建世界 → 进世界 → 正常退出，返回值 0；存档落在指定的游戏目录，worktree 的 `run\` 没有新文件。
- 打包的样子（exe、`shaders\`、`rules\` 复制到临时目录）：`--game-dir` 指到另一个目录，`--offscreen` 截 `shaderpack:BSL_v10.1.10.zip`、`shaderpack:ComplementaryReimagined_r5.10.1.zip`，退出码 0，两张图都看过，正常。
- 没装 jar 的移植版会画成缺失贴图（904 条警告）；启动器用 `--mods` 只启用装了 jar 的，降到 0。写进 `debt.md`。

## 变异检查

挑这三处，因为错了玩家的文件会写到别处，或者会给玩家没验证过的文件。

| 改哪 | 改成 | 失败的测试 |
| --- | --- | --- |
| 清单第一项的 sha512 | 改一个字 | `jar_verified_files::files_match_the_manifest` |
| `--game-dir` 后面漏了目录 | 不报错，用默认的 `run` | `game_dir_without_value_fails` |
| exe 旁边 `shaders`、`rules` 只有一个 | 也用 exe 旁边的 | `incomplete_data_falls_back_to_the_repo` |

每处各只败对应的那一条，做完已还原。

## 测试

合进 main `25d4afef` 以后点名跑：`verified_content` 7 过，`jar_verified_files` 3 过，client 的游戏目录、日志、模组配置、联机电脑四个文件 21 过。各组提交时跑的写在提交说明里。本机整组 `-Local` 没跑，由车上最上层跑。

CI `52121651934` 跑在 `278a0bdc` 上，各组合在一起跑的，没有逐组单独跑。release 一次过；测试那一半第一次 1277 过 1 败（`scenario_payloads_net::联机开火`，牛没掉血），同一个提交重跑全过。这条是偶发的，这个变更没改枪、生物和联机，原因由 `fix/net-fire-flake` 查。
