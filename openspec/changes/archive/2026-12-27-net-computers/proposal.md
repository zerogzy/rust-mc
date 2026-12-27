# net-computers：联机时打开家具的电脑和 CC 电脑

## 为什么

连着别人的服务器时，家具的电脑、CC 电脑和口袋电脑打不开。`net-screens` 把它们留了下来：CC 的界面直接拿着本机的电脑主机，联机时主机在服务端。来源：`demo\联机剩下的.md`，`net-screens` 的 `debt.md` 第一条。同一条里的精妙背包由 `sophisticatedbackpacks-mod` 做，不在这里。

## 改什么

- 家具的电脑：当成一种页面打开；智能家居开关电器时，服务端认“这台电器和他开着的电脑在同一张网里”。
- CC 电脑和口袋电脑：键盘、鼠标、开关机发给服务端，屏幕由服务端发回来。手上拿着口袋电脑时，屏幕也跟着变。

## 不做

- CC 电脑放的声音（`audio.play`、`speaker.playAudio`）联机时听不到，记进 `debt.md`。
- 别人手上拿着的口袋电脑，屏幕不同步。

## 影响

- 规格：新增 `net-computers`。
- 代码：`game/src/menu/{act,cc}.rs`、`server/src/{action,payloads,level_server}.rs`、`server/src/sync/cc.rs`、`client/src/home/cc.rs`、`client/src/replica/`、`client/src/main.rs`。
- 协议版本加一。存档不变。
