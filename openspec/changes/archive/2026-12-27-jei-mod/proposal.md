# 配方查看（JEI）搬成模组

## Why

容器界面旁边的物品列表、搜索、书签和配方窗口是照模组 JEI 做的，原版没有，代码、贴图、设置都写死在客户端。用户 2026-12-26 定：底层里不是原版的搬进 `mods/`，默认不装。

## What Changes

- 模组接口加「盖在容器界面上的一层」：画在容器界面旁边或整个盖住它，先收到输入，能摆配方、添燃料；加一类配方怎么摆的数据类型；画图接口补几行字的提示框、九宫格、物品名。
- 新模组 `mods/jei`：列表、搜索、书签、查询历史、配方窗口搬进去，加进 `modlist::OPTIONAL`，默认不装；从引擎里的老模组表去掉。
- 家具和武器打印机的配方分类还在引擎里，经接口交给它；这两个模组搬走时跟着走。
- **BREAKING**：开关和书签从 `options.json` 的 `jei` 挪到模组的配置 `jei.json`，以前改过的回到默认，书签要重新收藏。

## Capabilities

### New Capabilities

- `container-overlay`：盖在容器界面上的一层。
- `jei`：物品列表、搜索、书签、配方窗口、作弊模式。

### Modified Capabilities

- `content-registry`：「旧存档能读」里 JEI 书签的旧名字，读的文件换成 `jei.json`。

## Impact

`crates/modapi/src/client/{overlay,recipe_view}.rs`、`crates/client/src/gui/{overlay,screen,mod}.rs`、`crates/client/src/{main,options,uiwire}.rs`、`crates/modlist`、`crates/world/src/old.rs`、`mods/jei`。`mod-recipes`、`mod-resources` 里「配方查看界面」的场景不变，测试改查模组的配方表。
