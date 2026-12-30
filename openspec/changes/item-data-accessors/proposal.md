# 读写物品的数据走方法

## 为什么

下一个变更 `item-data-ownership` 要让名字、组件、烟花、科技数据跟着物品走，`Stack` 不再是 `Copy`，改到的文件有几百个，几条线都在动。先把写法换好、单独合回，真正换的那一步改动就小，别的线合进去以后新写的代码也已经是新写法。

## 改什么

- 名字、组件补丁、烟花的编号包成类型（`Name`、`Comps`、`FireworkRef`），读写走方法；科技数据走 `Stack::tech`、`Stack::with_tech`。登记编号的函数不再公开。
- 用到 `Stack`、`Slot` 的隐式复制写成 `clone()` 或借用。
- `Stack` 还是 `Copy`，表还在，存档、网络、玩家看到的都不变。

## 不做

- 换掉表、去掉 `Copy`、容器里的东西、兼容桥的句柄：`item-data-ownership`。

## 影响

- 能力：新增 `item-data`（只有这一条需求，其余由 `item-data-ownership` 加）。
- 代码：`sim`、`game`、`server`、`client`、`jvmbridge`、`modapi`、`modtest`、`bench_hooks` 和用到物品的模组。
