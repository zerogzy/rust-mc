# WarBorn Renewed 搬成模组

## Why

WarBorn 的护甲、夜视仪、望远镜、电子战背包不是原版的东西，物品表、数值、画法、按键、屏幕效果都写死在引擎里。用户 2026-12-26 定了底层里不是原版的都搬成模组。

## What Changes

- 新模组 `mods/warbornrenewed`：物品、数值、配方、模型贴图声音、穿在身上的画法、夜视仪和电子战背包的按键、望远镜、提示文字都搬进去，默认不装，要和 `curios` 一起装；玩起来和搬之前一样。
- 模组接口补几个口子：画 GeckoLib 模型；物品登记成护甲（穿哪格、数值、穿上的声音）；人和盔甲架身上穿着的东西由模组画；换了护甲的事件；算视野的事件；整屏效果；举着望远镜的用法。
- 引擎去掉 `world::warborn`、`client::warborn`、`vision.wgsl`、`UiAct::NightVision`、`UiAct::Jammer` 和按物品名认 WarBorn 的分支。草帽、屠宰工艺的衣服、彩灯串还没搬，留在引擎里，改用同一套护甲接口的数据。
- **BREAKING**：联机协议去掉两个界面动作，协议版本加一。

## Capabilities

### New Capabilities

- `warbornrenewed`：装上以后的护甲、夜视仪、望远镜和电子战背包。
- `mod-geo-models`：模组登记和画 GeckoLib 模型。
- `mod-armor`：模组的护甲：穿哪格、数值、事件、画法。

### Modified Capabilities

- `mod-client-frame`：加算视野的事件和整屏效果。
- `mod-recipes`：认 `crafting_transmute`（换迷彩用）。

## Impact

- `crates/world`（`warborn`、`blocks`、`old`）、`crates/sim`（`rules`、`things`、`vitals`）、`crates/game`（`wear`、`gear`、`interact`、`menu/act`、`guns/bench`）、`crates/server`（动作编号）、`crates/client`（`warborn`、`guns/look`、`guns/view`、`hand`、`player_model`、`things`、`camera`、`curio`、`options`、`main`、`gui/screen`、`sound`）、`crates/gfx`（`post`）、`crates/assets`、`crates/modapi`、`crates/modlist`。
- 枪以后也搬，画枪用的 `guns/look.rs` 照旧，GeckoLib 模型的接口和它共用显存里那一份。
