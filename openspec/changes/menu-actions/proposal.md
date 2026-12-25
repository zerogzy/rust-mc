# 容器和界面的动作

## Why

`game-crate` 之后，挖、放、用、打都是先产生动作、再交给权威一侧处理。界面还不是：点格子、摆配方、整理背包、按机器按钮，都是界面代码直接改 `Inventory` 和 `Level`，点击规则也写在画界面的 `gui/screen.rs` 里。服务端要能自己处理点击，界面就不能再直接写。这是 `联机拆分清单.md` ② 的第二块，玩家看不到变化。

## What Changes

- 点格子的规则（`AbstractContainerMenu.doClick`、`quickMoveStack`、`removed` 那些）从 `gui/screen.rs` 搬进 `crates/game`，只留一份。界面只算出点了第几格、哪个键、哪种点法，发动作。
- `Action` 加容器这一类，名字和字段照 26.3 的上行包：点格子、关界面、按钮、摆配方、改名、合成器停用格子、创造模式放格子、换快捷栏。
- 方块里的东西改成按格读写，不再整箱抄出来、处理完整箱写回去。
- 精妙背包的点击规则也搬过去。
- 家具和机器的按钮、改枪、投影仪、成片放置以外的老界面走一个通用的界面动作，`design.md` 里列表写明以后换成哪个包。
- 丢东西、换手、换快捷栏、告示牌、工具箱这些在 `main.rs` 里直接改背包和世界的，同样改成动作。
- 动作当场处理，位置就是现在直接改的位置，点一下同一帧看到结果。

不变的：玩法、画面、存档格式；`sim/src/menu.rs`、`modapi/src/client/menu.rs` 的接口；`mod-menus`、`mod-screens` 的规格。

和范围（`第五波范围.md`）不同的地方：
- 机器面板的格子规则（收什么、最多几个、Shift 往哪搬、哪些是幽灵格）一起搬。点击规则每一步都要问它们，不搬就成了权威一侧反过来问界面。面板的画图和按钮留下。
- 界面手里留一份容器状态的副本，只用来画和判断鼠标。原版客户端自己也有一份 `containerMenu`；以后走网络时这一份由下行包更新，画界面的代码不用再改。
- 枪的界面（改枪、打印机）只换成动作，规则留在 `client`：它们要用枪的代码，枪是单独一块。

## Capabilities

### New Capabilities

无。

### Modified Capabilities
- `game-authority`：加四条需求：容器的点击由动作驱动；背包界面由动作驱动；其余界面经过渡动作；界面代码不直接改背包和世界。

## Impact

- 代码：`crates/game`（新的 `menu/`、`action`），`crates/client` 的 `main.rs`、`gui/`、`home/`、`backpack/`、`guns/ui.rs`、`projector.rs`。
- 和 `compat-bridge-3` 都动 `gui/screen.rs`、`gui/screen/modmenu.rs`：谁后合回谁适配。它的 `MenuLogic` 接在权威一侧的容器里。
- 不加新依赖。
