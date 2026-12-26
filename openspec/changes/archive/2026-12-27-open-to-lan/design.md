# Design

## Context

照原版 26.3 的 `WorldOptionsScreen.multiplayerOptions`、`IntegratedServer.{publishServer,unpublishServer,updateGameModeBasedOnPermission}`、`PublishCommand`、`UnpublishCommand`、`LanServerPinger`、`LanServerDetection`、`ServerSelectionList` 里局域网的几行。

已经有的：`server::Server`（单人用内存监听）、`protocol::ServerConnectionListener`、专用服务器的证书生成、`multiplayer-screens` 的列表和连接。

## Goals / Non-Goals

**Goals:** 开放以后另一个客户端能从列表里看见、连上、走完登录；关掉以后来客断开、本地不受影响。

**Non-Goals:** 来客在世界里能做什么（见 proposal）；原版的在线好友开放（`MultiplayerScope.ONLINE`，要微软账号）。

## Decisions

### D1 开放的接口

命令在 `Game` 里执行，当场就要知道端口绑上没有，而 `game` 不能依赖 `server`。所以 `game` 里定一个 `trait LanHost { publish(端口) -> Result<端口, String>; unpublish() -> bool; port() -> Option<u16> }`，`Game` 拿一个可选的句柄；`server` 实现它，和 `Server` 共用同一份状态。没有句柄的（测试、专用服务器）`publish` 报失败、`unpublish` 报没开放。

绑端口是同步的，几毫秒。

### D2 第二个监听

`Server` 保留内存监听，另放一个可选的 `ServerConnectionListener`，两边进来的玩家进同一个名单。只开 QUIC：局域网里没有套 CDN 的需要，少一个端口就少一个要放行的。证书每次开放时现生成，不存盘；客户端按"第一次记下指纹"会在同一个地址换证书时提示，所以局域网的连接不记指纹、也不比对：地址常常变，来自广播的地址本来也没有可信的来源。

最多 8 人，连房主在内。房主登录了账号就用同一个账号服务器验证来客，没登录就是离线模式。和房主同名的来客拒绝：原版按名字认房主，离线模式下冒用名字就会拿到房主的权限。

关闭：先停广播，关监听，用 `multiplayer.disconnect.server_shutdown` 断开来客，再丢掉监听。退出世界时一样。

### D3 端口

页面上照原版：1024～65535，空着用系统分配的；不在范围里、或者被占用的，框变红，「应用更改」是灰的。命令照原版接受 0～65535，0 时原版把 0 当成端口报出来；这里照系统真正分到的端口报。

### D4 广播

`224.0.2.60:4445`，每 1.5 秒一次 `[MOTD]说明[/MOTD][AD]端口[/AD][RMC]版本[/RMC]`。前两段和原版一样，原版客户端会列出它但是连不上（协议不同），避免不了。我们只列带第三段的，否则会列出连不上的原版世界。版本不同的照样列出，连的时候会说明。

收的一边开着列表页才听，端口允许几个客户端共用。发和收都把地址、端口作为参数，测试用回环地址和系统分配的端口，不往组播地址发。加不进组播组（没有网卡）时只记日志，列表照常用。

说明里可能有 `[/MOTD]` 这样的字：原版碰到两个就不认，这里发之前去掉方括号标记。收到的说明去掉控制字符，最长 256 个字符；列表最多 64 个，免得有人乱发把列表撑爆。

`socket2` 已经是 `net` 的依赖（纯 Rust），这里再直接用它设置端口共用。

### D5 页面上的值

`Values` 加局域网开关、端口、来客权限、强制模式。`WorldEdits::apply` 照原版的次序：难度、锁、允许命令、强制模式、默认模式、个人模式、来客权限，最后才开放或关闭；端口变了先关再开。提示发到聊天栏：`menu.multiplayerOptions.publish.started.lan`、`.stopped`、`commands.publish.failed`。

开关、允许命令一变，来客权限和强制模式照 `updateGuestCommandAccessButton`、`updateForceGameModeButton` 跟着变、跟着灰。这些值照原版不进存档。

## Risks

- 系统防火墙可能在第一次开放时弹窗问要不要放行。程序不加规则，收尾说明写明。
