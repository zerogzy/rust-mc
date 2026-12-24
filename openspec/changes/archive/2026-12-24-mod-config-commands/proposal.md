# Proposal

## Why

模组现在没有配置文件，也不能加指令。AppleSkin、Waddles、Mouse Tweaks、Carry On 的配置项在移植时都写死成了默认值，玩家改不了；Carry On 的 `/carryon` 指令没有地方注册。后面不管是手工移植还是兼容桥直接加载 jar，几乎每个模组都要用这两样。

这是三天冲刺第二波（`docs/冲刺.md`）的变更之一，最晚 2026-12-25 02:00 合回 main。

## What Changes

- 模组配置，照 NeoForge 26.3 的 `ModConfigSpec`、`ModContainer.registerConfig` 和 FML 的 `ConfigTracker`：
  - 模组在 `init` 里声明配置项：类型、默认值、范围或允许的值、注释、分类。
  - 文件是 toml，放 `run/config/`，文件名 `<模组 id>-<类型>.toml` 或模组自己起的名字；格式和原件写出来的一样。
  - 启动时读。没有文件就按默认值生成；值不合法、缺项、多出不认识的项时先备份再改正；整个文件读不懂时备份后重建。
- 模组可以挂一个"配置目录好了"的回调，自己读写不是 toml 的配置文件（Mouse Tweaks 用）。
- 模组指令，照 NeoForge 的 `RegisterCommandsEvent` 和 Brigadier：字面量、参数、执行函数、权限等级、补全。聊天栏的分发和补全接上模组指令，`/help` 末尾列出它们。现有写死的那套指令不动，重名时写死的优先。
- 试点：
  - AppleSkin、Waddles 改成读 `appleskin-client.toml`、`waddles-local.toml`。
  - Mouse Tweaks 改成读它自己格式的 `MouseTweaks.cfg`。
  - Carry On 改成读 `carryon-client.toml`、`carryon-common.toml`；引擎里写死的搬运数值从配置取。
  - Carry On 的 `/carryon debug`、`/carryon clear`、`/carryon place`。
- 客户端加命令行参数 `--config <目录>`，换掉 `run/config/`，端到端测试用。

默认配置下游戏行为不变。不做的（文件改了自动重读、配置界面、按世界覆盖、联机同步、指令的重定向和选择器条件、Carry On 里引擎没有对应逻辑的配置项等）见 design.md 的 Non-Goals，实施时记进 `debt.md`。

## Capabilities

### New Capabilities

- `mod-config`：模组声明配置、配置文件的生成、读取和改正；四个试点模组的配置文件和配置项的效果。
- `mod-commands`：模组注册指令、解析和报错、权限、补全、聊天栏接入；`/carryon`。

### Modified Capabilities

（没有。）

## Impact

- `crates/sim`：新文件 `src/hooks/config.rs`、`src/hooks/config/toml.rs`、`src/hooks/command.rs`、`src/hooks/command/reader.rs`；`hooks/mod.rs` 加模块声明、重新导出和两个遗留命令 `Cmd::LegacyCarryClear`、`Cmd::LegacyCarryPlace`；`haul.rs` 的写死数值改成规则结构；`EntityClass::should_drop_loot` 能给函数。依赖加 `toml_edit`（只用解析；`Cargo.lock` 里已有，不下载新包）。
- `crates/modapi`：重新导出。`crates/modtest`：临时配置目录。
- `crates/client`：`paths.rs`、`hooks.rs`、`essentials.rs`、`interact.rs`、`camera.rs`、`main.rs` 各加几行；新的场景测试模块和测试视图。
- `mods/appleskin`、`mods/waddles`、`mods/mousetweaks`、`mods/carryon`。
- `.gitignore` 加 `/run/config/`。
- 存档格式不变。
