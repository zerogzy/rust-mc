# 两个真客户端骑一次坐骑（acceptance-ride）

## Why

联机的骑乘只在一个进程里的场景测试里验过，两个真客户端没有一起骑过，总验收里也没有这一项（`demo\联机剩下的.md` 第六节）。

看代码还发现一处和原版不同：骑着断线，坐骑留在原地，重进时人不在它背上。原版（`PlayerList.remove`、`ServerPlayer.saveParentVehicle`、`loadAndSpawnParentVehicle`）是坐骑跟着人一起走、存在他的文件里，重进时连人带坐骑一起回来。

## What Changes

- 总验收的 `quic`、`ws`、`quic-bad`、`ws-bad`、`mods`、`mods-ws` 六轮加骑乘的几项，每个进程都另装 `betteranimalsplus`：一个人骑，另一个人看着；两个人各骑一只；骑着断线再重进。
- 玩家离开时，他骑的坐骑从世界里拿走，存进他的文件，重进时放回来、骑上。自动保存时，有人骑着的坐骑只写进骑手的文件，不写进世界，免得多出一只。单人世界一样。
- 服务器程序认 `--mods`，和客户端的一样。驯鹿搬进了默认不装的模组，原来服务器没有办法装它（代码先随 L 车的 `fix/server-mods-arg` 进 main，规格在这里）。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `net-acceptance`：加骑乘的几项。
- `net-mounts`：加坐骑跟着人走。
- `dedicated-server`：加挑自带的模组。

## Impact

`server/src/world/session.rs`、`server/src/world/save.rs`、`server/src/world/save/players.rs`、`server/src/main.rs`；`server/src/bin/net_acceptance.rs`、`client/src/accept_play.rs`。玩家文件多一个可以没有的 `root_vehicle`，旧存档照读。协议不变。

这里没有原版的马。能自己驾驶的坐骑是驯鹿，骑法照马（蓄力起跳、骑着不用鞍），总验收用它。坐骑没有疾跑这一说（原版的马也没有），按着疾跑键走一遍，核对不被拉回。
