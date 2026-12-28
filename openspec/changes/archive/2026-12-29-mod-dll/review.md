# 自己对照一遍

照冲刺的做法不派审查子代理。

## 场景和测试

`mods_folder` 在 `crates/modload/tests/scenario/`，`dedicated_server` 在 `crates/server/tests/scenario/`。

| 场景 | 测试 |
|---|---|
| 放了模组文件 | `mods_folder::放了模组文件就装_删掉就没有` |
| 只有原 jar | `mods_folder::只有原_jar_不装移植版` |
| 同一个模组两个文件 | `mods_folder::同一个模组两个文件只装一个` |
| 还写在引擎里的 | `mods_folder::还写在引擎里的看_jar_和开关文件` |
| 名字和 jar 不同 | `mods_folder::名字和_jar_不同的也认得` |
| 一个 jar 几个模组 | `mods_folder::一个_jar_里的每个模组都算` |
| 空目录 | `mods_folder::空目录是原版` |
| 开关文件写错了 | `mods_folder::写错的开关文件只警告` |
| 别的版本的 | `mods_folder::别的版本的模组文件不装`；真的 dll：`dedicated_server::mods_folder_picks_the_mods` |
| 不是模组文件 | `mods_folder::不是模组文件的_dll_不装` |
| 连着的模组文件是别的版本的 | `mods_folder::连着的模组文件要是同一次编译的`；带 `--mods` 的：`点名的模组文件也要是同一次编译的` |
| 目录里有别的（带 `--mods`） | `mods_folder::给了_mods_就不看目录` |
| 不在游戏列表里的模组文件 | `mods_folder::不在列表里的模组文件也能点名` |
| 目录里少一个、命令行少一个 | `mods_folder::目录里少了依赖`、`命令行少了依赖` |
| 不带参数时用移植版 | `mods_folder::有移植版的_jar_不走桥` |
| 没放模组文件的走桥 | `mods_folder::没放模组文件的_jar_走桥` |
| 专用服务器按目录装 | `dedicated_server::mods_folder_picks_the_mods` |

其余场景是现行规格里原来就有的，断言没动。

## 自己看出来的

- `--mods` 点名的两个 dll 可以一个来自模组目录、一个来自可执行文件旁边，原来没有比它们是不是同一次编译的，会把对不上的装进来。补了检查和测试。
- `jar_carryon`、`jar_mousetweaks` 照游戏的路启动，却没有把模组静态连上，本机那一半全量测试时败了 5 条。补了 `modlist::link()`，断言没动。搜过 `modload::load`、`pick`、`start` 的全部调用处，要用移植版的测试只有这两处漏了。

## 变异检查

一次一处，用 Edit 改，查完还原。

| 去掉的 | 败的测试 |
|---|---|
| 比引擎编号 | 1 条 |
| 比连着的模组的编号 | 2 条 |
| 桥跑不了时写模组文件名 | 1 条 |
| 给了 `--mods` 就不看目录 | 1 条 |

## 端到端

CI 编的 release（`ecfd95819`），图自己看过。

- 客户端：`farmersdelight.dll` 加 `corn_delight.dll`，创造栏的标签页放了就有、不放就没有；`mcwwindows.dll` 加它的 jar 有标签页，只有 jar 时没有，日志写着缺 `mcwwindows.dll`；`trees.dll` 放和不放，树叶明显不同；只放 `corn_delight.dll` 启动失败，写着缺 `farmersdelight.dll`。
- `ai-play:chase` 带 `--mods waddles,rmc_test_ai` 跑完，没有错误。
- 专用服务器：放了 `betteranimalsplus.dll` 能召唤它的鹿，没放就不认。

## 没做的、没查清的

- 跑分用 `server_bench` 代替了任务里写的 `crowd_bench`：最多量到 10 个人，更多人没量。
- 装着规则时挖方块有两种速度，原因没查到，用户 2026-12-29 接受。
- 服务器 1 个人时一刻多约 8 微秒，原因没查，规划会话 2026-12-29 定为接受（`bench.md`）。
