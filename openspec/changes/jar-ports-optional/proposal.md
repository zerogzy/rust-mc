# 照 jar 移植的模组都默认不装

## Why

用户 2026-12-28 定：照 jar 移植的模组也默认不装，不带 `--mods` 启动就是原版。`carryon-optional` 先改了 Carry On，还剩 7 个默认就装着：InControl、Macaw's Windows、Macaw's Furniture、Spooky Foods、AppleSkin、Mouse Tweaks、Waddles。

## What Changes

- 新的列表 `modlist::PORTS`：照 jar 移植的 8 个（含 Carry On），都默认不装。默认装着的模组从此是空的，测试断言它是空的，以后加的模组忘了登记会失败。
- 靠默认装着它们的测试、视图、联机验收改成明写装上。
- 不装 InControl 时自然生成不再经它的规则，不装 AppleSkin、Mouse Tweaks 时物品栏和饥饿条照原版。

## Capabilities

### Modified Capabilities

- `mod-loading`：不带 `--mods` 时一个模组也不装。
- `verified-content`：移植版都是默认不装的。
- `ls-spooky-foods`、`mcwfurnitures`：默认不装。

## Impact

- `crates/modlist`、`crates/modload`、`crates/modtest`、`crates/client`（测试和视图的说明）、`crates/server`（`net_acceptance`）、`mods/mousetweaks`（测试）、`tools/模组接口`、`README.md`。
- 带这些 jar 玩的，启动时要写上 `--mods`；启动器和 `run.ps1` 由别的会话改。
