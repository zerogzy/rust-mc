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
