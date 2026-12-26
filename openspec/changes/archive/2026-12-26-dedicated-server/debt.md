# 欠的

- **没有世界**：进来只收到 `login`、玩家列表和系统消息。等联机甲的 `server::Server` 合回，把 `dedicated.rs` 里 `State::joined`、`left`、`packet` 换成调它。
- **控制台只认 `stop`**：其余 16 条在 `commands-admin`。聊天里的命令一律回"不认识"。
- **不做正版验证**：`online-mode` 默认照原版是 `true`，但照离线模式跑，启动时警告一行。谁都能冒用别人的名字，包括管理员的——开在公网上要靠白名单以外的办法挡，这件事要用户定。
- **聊天没有刷屏限制**：`chat-spam-threshold-seconds` 没做；聊天设置（隐藏聊天）也没看。
- **空闲怎么算**：现在收到任何游戏包都算动作。接世界后改成照 `resetLastActionTime` 的那些地方，不然客户端每刻发的包会让人永远不空闲。
- **读进来但还没用的配置**：`view-distance`、`simulation-distance`、`gamemode`、`hardcore` 只写进 `login` 包；`level-name`、`level-seed`、`difficulty`、`force-gamemode`、`spawn-protection`、`allow-flight`、`accepts-transfers`、`enforce-whitelist`、`op-permission-level`、`function-permission-level`、`pause-when-empty-seconds`、`max-tick-time`、`network-compression-threshold`、`rate-limit`、`broadcast-console-to-ops`、`enforce-secure-profile` 还没有用处。
- **`server-ip` 空着只听 IPv4**（`0.0.0.0`），原版两种都听。要听 IPv6 写 `::`。
- **版本不同的客户端查不到状态**：传输层握手先比版本，不一样当场拒绝，服务器列表只能显示"版本不符"，看不到说明和人数。
- **状态的样本取最先进来的 12 个**，原版从随机位置取一段再打乱。没有服务器图标。
- **WebSocket 没有 `wss`**：要加密得放在反向代理后面；信任哪些代理（`trusted_proxies`）还没有配置项，这时看到的都是代理的 IP，按 IP 封禁会封到代理。
- **没做的**：RCON、GameSpy 查询、管理服务器（`management-server-*`）、资源包、看门狗。
- **名单和原版不一样的**：手写的带注释、单引号的 JSON（Gson 认）会被当成坏文件，改名 `.broken` 留着；缺字段的条目照原版跳过，不出声。
- **日志在 Linux 上是 UTC 时间**。
