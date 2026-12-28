# 模组做成单独的 dll，随时装卸

## Why

移植好的模组都编在 `client.exe`、`server.exe` 里，mods 文件夹只是开关。用户要的是模组不进可执行文件，一个模组一个文件，放进去就有、删掉就没有（用户 2026-12-29："模组我要随时添加，然后删除啊，不能给我编译进运行文件里面""主要做DLL模组方案"）。

## What Changes

- `mods/` 下每个模组编成一个 `<id>.dll`。放进模组目录，下次启动就有；删掉，下次启动就没有。可执行文件里不再有它们的代码。
- 引擎里带全局状态的部分（`sim`、`world`、`modapi`……）装进 `engine.dll`，和标准库的 `std-<哈希>.dll` 一起放在可执行文件旁边。
- 模组 dll 只能配同一次编译出来的游戏：对不上的不装，日志写明是哪个文件，不崩。
- `mods/` 下的模组不再认开关文件 `<id>.rmcmod`，有原 jar 也不再自动装移植版。原 jar 只提供资源（六个模组的贴图和文字在 jar 里）。
- 只放了原 jar、没放它的 dll 时交给兼容桥；桥跑不了就不装，日志写明放哪个 dll（用户 2026-12-29 定）。
- 还写在引擎里的四个科技模组不变：原 jar 或者 `<id>.rmcmod`。
- `--mods` 照旧只装它列的；dll 先在模组目录里找，再到可执行文件旁边找。
- 专用服务器看 `<目录>/mods/`，规则一样。

## Capabilities

### Modified Capabilities

- `mod-loading`：模组目录决定装哪些、少了依赖时的报错、`--mods` 在哪里找；新增模组文件和游戏要是同一次编译的。
- `compat-bridge`：放了模组文件的才用移植版，没放的 jar 走桥。
- `dedicated-server`：按目录装换成模组文件。

## Impact

- 代码：新增 `crates/engine`、每个模组的 `mods/<id>/dll/`；`crates/modapi`（模组文件的入口和说明书）、`crates/modload`（挑、装）、`crates/modlist`（只给测试用）；`client`、`server` 连 `engine.dll`；`modtest` 不再带窗户和企鹅的代码。
- 编译：release 不再做跨 crate 的 thin LTO。
- 发布和 CI：可执行文件旁边多两个 dll，模组 dll 单独给。
- 模组目录里放着 `.rmcmod` 或原 jar 的，要换成放 dll。
