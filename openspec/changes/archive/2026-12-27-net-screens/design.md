# 设计

## 现状

- 客户端的界面动作都是 `Port::ui(UiAct)`，进 `Game::act`；联机时影子 `Game` 把动作放进 `hands_on.outbox`，`Camera::send_actions` 用 `server::action::write` 写成包，写不出的丢掉。
- 服务端右键得到 `Event::Open(Menu)`，`action::opened` 只打开 `write_menu` 写得出的。
- 单人由客户端听同一个事件，`App::open_block` 照 `Menu` 建界面。

## D1 打开

服务端在 `action::opened` 里，`write_menu` 写不出的就看是不是页面：

- `Menu::Sign`：发 `open_sign_editor`。
- `Paint`、`Name`、`Text`、`Config`、`Print`：发 `rmc:open_page`，内容是哪一种和位置。它是游戏包，不是模组消息：模组消息走另一条通道，先后不定。
- `Pack`、`Computer`、`Cc`：不理，和现在一样。

原来的字要先到（`ServerPlayer.openTextEdit` 先发方块更新）：这两个包改走方块实体那条通道，在 `send_block_entities` 之后发。

客户端收到以后得到同一个 `Menu`，走原来的 `App::open_block`，不另写一套打开的办法。

每人记一个 `page`，是服务端最近替他打开的页面和那时是哪种方块。打开新的界面、离得太远、那一格换了方块时清掉，每刻看一遍；告示牌写完一次也清掉。别人正在写的告示牌打不开（`SignBlock.otherPlayerIsEditingSign`）。

## D2 动作

`UiAct::Sign` 写成 `sign_update`。其余写成 `rmc:ui_act`，和 `GunPayload` 放在一起（`payloads.rs`）：`UiAct`、`Do` 派生 `Serialize`、`Deserialize`，写成 JSON 字节，一条不超过 32 KiB，读不出来的断开。界面动作一秒只有几条，不在乎多几个字节；派生的不会漏掉新加的动作，手写要给四十多种各编一个号。物品不能这么写，`CreativeCarried` 另有一种消息 `rmc:creative_carried`，用 `stack::write`、`stack::read`。`PackAct`、`IeVibrate`（只在本地画）不发。

`View`（物品栏翻到饰品栏、创造模式那一面）也发：服务端的格子跟着多了，饰品栏的点击才对得上号。客户端发出去时自己先翻过去。

`ui_act` 和别的动作包排在一条队里，按到的先后办：先点格子再按按钮，次序不能反。

## D3 服务端的检查

客户端写什么都不能信。交给 `Game::act` 之前：

| 动作 | 要满足 |
|---|---|
| 全部 | 活着，不是旁观 |
| 带位置的（`Home`、`GunPrint`） | 位置是他开着的容器或页面的位置，而且离得不远（容器照 `menu_still_valid`，页面照告示牌：方块触及距离加 4 格） |
| `RackSwap`、`RackDeposit` | 方块触及距离加 4 格以内。厨具架的快捷界面不用打开架子 |
| `Sign` | 是打开着的那一页，正反面和打开时一样 |
| `PackInteract`、`PackSwap` | 在方块触及距离以内 |
| `CreativeCarried`、`CreativeClear` | 创造模式（`ui_action` 里已经查了，不重复查） |
| 其余（只动自己身上的） | 没有别的条件 |

不满足的不理，不断开：界面刚被服务端关掉时，客户端晚到的一下是正常的。

`Do` 还要看方块种类。`ui::home_do` 下面的函数原来只有自己的界面调，不少不查：`name_home`、`pick_recipe`、`rack_forget`、`radio_save` 不看那一格是什么，对着熔炉也会写进去；`IeBlueprint` 的第几个产物、`IeAutoWorkbench` 的第几个配方直接拿来算下标，太大会溢出；`IeCircuit` 的指令绕过了 `Instr::new` 的检查。所以加一个 `ui::fits(&Do, 方块) -> bool`，写明每种动作认哪种方块、编号最大多少，`Game` 办之前先问它。`match` 不写 `_`。单人也走它，结果不变。

告示牌照 `SignBlockEntity.updateSignText`：打蜡的、不是他在写的不理；`handleSignUpdate` 去掉格式符号。

## D4 办完以后

`Game::ui_out` 里的东西，服务端和背包一起比、一起发，用 `rmc:ui_out` 发给他；`Ghost`、`Switched` 也在里面。`Upgrade` 只有精妙背包的界面有，不发。客户端收到以后由 `App::remote_outs` 交给开着的界面，没有开着的照按键那样显示。单人直接取，不经包。

物品栏、方块实体的变化由已有的同步发。饰品栏每格藏不藏起来原来没有包带，加 `rmc:curios_hidden`。

## D5 机器面板的数

`block-entity-sync` 已经发方块实体，但面板读的是影子 `Level` 里的，那一份联机时是空的。开着容器时把副本里的方块实体抄进去，以后只抄变了的，关掉时拿走。不另设 `container_set_data`。

不一直抄：地图上可能有几千个每刻在变的，而且预测挖放也用这份 `Level`，平时保持原样。

## 风险

- `ui::fits` 漏了一条，改过的客户端就能写坏别的方块或者让服务器崩掉：测试把每一种 `Do` 对着不相干的方块、带着最大的编号各发一遍，世界不变，服务器还在。
- 客户端影子的 `Game` 联机时不结算 `UiAct`，界面要等一个来回才变。先这样，不预测。
