# 设计

## 现状

- 客户端的界面动作都是 `Port::ui(UiAct)`，进 `Game::act`；联机时影子 `Game` 把动作放进 `hands_on.outbox`，`Camera::send_actions` 用 `server::action::write` 写成包，写不出的丢掉。
- 服务端右键得到 `Event::Open(Menu)`，`action::opened` 只打开 `write_menu` 写得出的。
- 单人由客户端听同一个事件，`App::open_block` 照 `Menu` 建界面。

## D1 打开

服务端在 `action::opened` 里，`write_menu` 写不出的就看是不是页面：

- `Menu::Sign`：先发那一格的方块实体，再发 `open_sign_editor`（`ServerPlayer.openTextEdit` 先发方块更新）。
- `Paint`、`Name`、`Text`、`Config`、`Print`：发 `rmc:open_page`，内容是哪一种和位置。
- `Pack`、`Computer`、`Cc`：不理，和现在一样。

客户端收到以后得到同一个 `Menu`，走原来的 `App::open_block`，不另写一套打开的办法。

每人记一个 `page: Option<Menu>`，是服务端最近替他打开的页面。打开新的界面、离得太远、那一格换了方块时清掉。

## D2 动作

`UiAct::Sign` 写成 `sign_update`。其余写成 `rmc:ui_act`，编解码手写，和 `GunPayload` 放在一起（`payloads.rs`），每种一个编号；字符串、列表都有上限，坐标是有限数，读不出来的断开。`PackAct`、`IeVibrate`（只在本地画）不发。

`ui_act` 和别的动作包排在一条队里，按到的先后办：先点格子再按按钮，次序不能反。

## D3 服务端的检查

客户端写什么都不能信。交给 `Game::act` 之前：

| 动作 | 要满足 |
|---|---|
| 全部 | 活着，不是旁观 |
| 带位置的（`Home`、`GunPrint`） | 位置是他开着的容器或页面的位置，而且离得不远（容器照 `menu_still_valid`，页面照告示牌：方块触及距离加 4 格） |
| `Sign` | 上一条，正反面和打开时一样 |
| `PackInteract`、`PackSwap` | 在方块触及距离以内 |
| `CreativeCarried`、`CreativeClear` | 创造模式（`ui_action` 里已经查了，不重复查） |
| 其余（只动自己身上的） | 没有别的条件 |

不满足的不理，不断开：界面刚被服务端关掉时，客户端晚到的一下是正常的。

告示牌照 `SignBlockEntity.updateSignText`：打蜡的、不是他在写的不理；`handleSignUpdate` 去掉格式符号。

## D4 办完以后

`Game::ui_out` 里的东西，服务端走完动作就取走，用 `rmc:ui_out` 发给他；`Ghost`、`Upgrade`、`Switched` 也在里面。客户端收到以后放进影子的 `ui_out`，由界面照旧取。单人直接取，不经包。

物品栏、方块实体的变化由已有的同步发，这里不发。

## D5 机器面板的数

面板读的是方块实体。`block-entity-sync` 已经发方块实体，先写测试量哪几种面板的数和服务端不一样，再补。不另设 `container_set_data`。

## 风险

- `Do` 有三十多种，编解码漏一种就又成了丢掉：`match` 不写 `_`，新加的动作编不过；测试把每一种来回一遍。
- 客户端影子的 `Game` 联机时不结算 `UiAct`，界面要等一个来回才变。先这样，不预测。
