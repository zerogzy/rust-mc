# 自己对照一遍

照冲刺的做法不派审查子代理。

## 场景和测试

`mods_folder` 在 `crates/modload/tests/scenario/`，`dedicated_server` 在 `crates/server/tests/scenario/`。

| 场景 | 测试 |
|---|---|
| 放了原 jar | `mods_folder::放了原_jar_就装_拿走就没有` |
| 放了开关文件 | `mods_folder::放了开关文件就装_删掉就没有` |
| 名字和 jar 不同 | `mods_folder::名字和_jar_不同的也认得`、`对照表里的移植版都在列表里` |
| 一个 jar 几个模组 | `mods_folder::一个_jar_里的每个模组都算` |
| 空目录 | `mods_folder::空目录是原版` |
| 开关文件写错了 | `mods_folder::写错的开关文件只警告` |
| 目录里少一个 | `mods_folder::目录里少了依赖` |
| 命令行少一个 | `mods_folder::命令行少了依赖` |
| 目录里有别的（带 `--mods`） | `mods_folder::给了_mods_就不看目录` |
| 不带参数时用移植版 | `mods_folder::有移植版的_jar_不走桥`、`没有移植版的_jar_走桥` |
| 专用服务器按目录装 | `dedicated_server::mods_folder_picks_the_mods` |

其余场景是现行规格里原来就有的，测试没动。

## 端到端发现的老问题

- 创造模式物品栏翻到模组自己的页就数组越界退出，v0.1.0 也有，引入 `a4e19de3e`。`6889aa060` 修，测试 `gui::screen::tests::mod_tab_opens_on_the_second_page`。
- 农夫乐事煎锅的摆放种子在 dev 编译里整数溢出，release 不受影响，引入 `218d3c458`。`b597095d1` 修，没有单独的测试。

## 跑过的

- 变异检查，一次一处，都有测试败：`--mods` 时也看目录（2 条）、去掉 modId 对照（2 条）、兼容桥只看 jar 的第一个 modId（1 条）、去掉物品页的修复（1 条）。
- 全量测试在 `b597095d1` 上：CI `52346039232` 两个任务都过；本机那半 434 条通过、0 条失败。这之后只有文档和归档的提交。
- 端到端用这次 CI 编的 release 客户端，不带 `--mods`，图自己看过：
  - 放农夫乐事的 jar，第 2 页的物品页和厨房都在；空目录只有原版的页；
  - `trees.rmcmod` 放和不放，树是两种样子；
  - 只放玉米乐事的 jar，启动报错写明缺农夫乐事、补哪个文件，退出码 1。
- 没有手动启动 release 的 `server.exe`，专用服务器只有场景测试。

## 知道的不足

- `diorama` 没有声明依赖 `real_earth`，只放它的开关文件时不会提示。
- `mcwwindows`、`ls_spooky_foods`、`mcwfurnitures`、`appleskin`、`waddles`、`carryon` 的贴图和文字从原 jar 读，只用开关文件装会缺。
