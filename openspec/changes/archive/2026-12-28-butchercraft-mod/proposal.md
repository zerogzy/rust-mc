# 屠宰工艺（Butchercraft）搬成模组

## Why

屠宰工艺不是原版的东西，肉钩、屠宰台、绞肉机、动物头、衣服、四种沾血的效果写死在引擎里，和另外五个食物模组共用一份数据文件。用户 2026-12-26 定了底层里不是原版的都搬成模组。六个食物模组里它和别的牵连最少，先搬它，顺便把共用的数据文件拆出它那一份。

## What Changes

- 新模组 `mods/butchercraft`（id 照原模组 jar）：方块、物品、配方、掉落表、效果、衣服和头的画法都搬进去，默认不装，玩起来和搬之前一样。
- `food.bin`、`food_rules.json`、`food_recipes.json` 里它的那份挪进模组自己的目录，导出脚本分开写。
- 引擎去掉它的方块种类、五种效果、`outfit.rs` 里的画法、屠宰刀和小牛双胞胎的特例。
- **BREAKING**：旧存档里它的方块和物品读不出来（开发阶段允许）。

## Capabilities

### New Capabilities

- `butchercraft`：装上以后的肉钩、屠宰台、绞肉机、屠宰刀、衣服和效果。

### Modified Capabilities

- `mod-item-actions`：物品能登记成用的时候不出声、手不动，行为能每刻做点事（肥皂要）。

## Impact

- `crates/sim`（`food`、`level`、`place`、`redstone`、`mob`、`vitals`、`rules`）、`crates/world`（`old`）、`crates/assets`、`crates/game`（`tick`、`step`）、`crates/client`（`live`、`outfit`、`curio`、`things`、`main`）、`crates/modlist`、`tools/食物导出`。
