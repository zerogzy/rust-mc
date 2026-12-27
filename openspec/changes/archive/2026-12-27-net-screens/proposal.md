# net-screens：不是容器的界面走包

## 为什么

连着专用服务器时，右键告示牌、门垫、邮箱、黑板、武器打印机、螺丝刀设置没有反应；机器面板的按钮、枪的工作台、创造模式的清空和鼠标上的东西点了没用。原因是这些动作（`Action::Ui`）没有包，`Camera::send_actions` 直接丢掉；服务端的 `action::opened` 也只管有格子的容器。来源：`demo\联机剩下的.md` 第 2 条和第 19 条，`net-inventory` 的 `debt.md`。

## 改什么

- 服务端打开不是容器的界面时告诉客户端：告示牌用原版的 `open_sign_editor`，别的用自己的 `rmc:open_page`。
- 写好的告示牌用原版的 `sign_update`；其余界面动作用一个自己的 `rmc:ui_act`，服务端检查以后交给 `Game::act`。
- 办完要界面一侧做的（提示、声音、寄包裹成没成）用 `rmc:ui_out` 发回去。
- 机器面板的液体、电量、进度：核对 `block-entity-sync` 发的够不够，缺的补上。

## 不做

- 精妙背包的界面（`PackAct`、背包里的内容怎么同步）：另开 `net-backpack`。
- 家具的电脑、CC 电脑：屏幕内容要持续下发，另开变更。
- 轻松建造、枪的动作：已有别的变更在做。
- 单人的走法不变。

## 影响

- 规格：新增 `net-screens`。
- 代码：`server/src/{payloads,action}.rs`、`server/src/sync/`、`client/src/{camera,main}.rs`、`client/src/replica/`。
- 协议版本加一。存档不变。
