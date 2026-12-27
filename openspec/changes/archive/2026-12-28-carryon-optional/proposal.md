# Carry On 默认不装

## Why

用户 2026-12-28 定：不带 `--mods` 启动就是原版，照 jar 移植的模组也和搬出底层的一样默认不装。Carry On 还是默认就装的。

## What Changes

- `carryon` 进 `modlist::OPTIONAL`：默认不装，`--mods` 写上才装；不装时两手空着潜行右键箱子就是打开箱子。
- 靠默认装着它的测试改成明写装上；截图视图 `carry:*`、`interaction-play:carry`、`config-commands:*` 要带 `--mods carryon`。

## Capabilities

### Modified Capabilities

- `mod-loading`：默认不装的模组里加上照 jar 移植的。
- `carryon`：默认不装。
- `verified-content`：移植版不再都是默认就装的。

## Impact

- `crates/modlist`、`crates/modtest`、`crates/client`（测试和视图的说明）、`mods/carryon`（测试）、`README.md`。
