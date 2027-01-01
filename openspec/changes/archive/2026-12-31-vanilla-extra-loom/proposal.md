# 原版扩展模组：织布机

## 为什么

旗帜和十种旗帜图案已经在了，图案只能用命令写。织布机的方块在（`vanilla-extra-workstations`），右键没有界面。牧羊人的工作方块也是它。

## 改什么

装着 `vanilla_extra` 时，照原版 26.3：

- 右键织布机开界面：旗帜、染料、旗帜图案三格，出一面多一层图案的旗。
- 不放旗帜图案时 32 种基本图案任选，放了就是它带的那种；最多 6 层。
- 界面：4×4 的图案按钮、滚动条、右边的预览、满 6 层的红叉。

引擎补一处：界面按按钮时可以换一种声音（`MenuClick::ButtonWith`）。

## 不做

- 数据包加的图案、改过的 `banner_pattern` 标签：图案在代码里是一张表（`vanilla-extra-banners` 的 `debt.md`）。
- 统计 `interact_with_loom`：引擎没有统计。

## 影响

- 规格：新建 `vanilla-extra-loom`；改 `vanilla-extra-workstations`（织布机从"没有界面的"里去掉；制图台、酿造台那几条线也改这一条，谁后合谁照 main 的来改）。
- 代码：`mods/vanilla_extra`、`crates/modapi`、`crates/client`。用 `vanilla-extra-cartography` 的 `BlockMenu`，等它合回 main 再做。
- 存档、协议都不变。
