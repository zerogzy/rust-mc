# 多态合成搬成模组，模组能自带资源

## Why

一种摆法能合出好几样时挑一样，是模组「多态合成」（`polymorph`）的，写死在 `gui/screen.rs`，叠在原版界面上；原版只给第一样。

它的六张小图在 `crates/client/data/`。要搬出去的模组大多有自己的贴图和文字，多数没有 26.3 的 jar，现在的接口只能从 `run/mods/` 的 jar 里读，得先有"模组自带资源"的口子。

## What Changes

- 模组可以自带资源文件（放在 `mods/<id>/assets/`，编进程序），读法和 jar 里的一样，按命名空间。只有装了这个模组才读得到。
- 模组接口加：容器界面画完以后的事件、画物品和物品提示框、问合成格能合出哪几样、选其中一样。
- 新模组 `mods/polymorph`：按钮、展开的选择条、点选搬进去，加进 `modlist::OPTIONAL`，默认不装（用户 2026-12-26 定）。
- 底层没有这个按钮了，合成格照原版给第一样；用配方书、JEI 摆的照原版给指定的那样。

## Capabilities

### New Capabilities

- `mod-bundled-resources`：模组自带的资源。
- `container-render`：模组在容器界面上画东西、挑合成结果。
- `polymorph`：多态合成的玩法。

## Impact

`crates/modjar`、`crates/modapi/src/client.rs`、`crates/modtest/src/client.rs`、`crates/modlist`、`crates/client/src/{hooks,session,main}.rs`、`crates/client/src/gui/{screen,modscreen,modgfx,mod}.rs`、`mods/polymorph`。
