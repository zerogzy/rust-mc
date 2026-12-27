# 自查

照冲刺的做法由主代理自查，没有另开审查子代理。`90a10fdd..5aa388fc` 的实现通读了一遍，没有发现要改行为的，只改了两处手误的空格。

- 没有来客时单人的一刻、区块、光照走原来的路：`near` 是 None、`others` 是空的、`light_others` 什么都不做。
- 刚登录就断开的来客：进和出同一次办，`Server::players`、`Guests::here`、`Game` 三处都去掉。
- 和 `interest-management` 合到一起时补了一处：单人的服务端原来不限范围，来客照 100% 限，房主自己照旧不限。没有单独的场景测试，记在 `debt.md`。
- 并进来的：单人点 `interaction` 实体没反应（规划会话 10:42 分派）。同进程的点击不经过 `Game::act`，现在两条路都走 `Interact::click`；新测试从按键走整帧。

测试（`5aa388fc`，已叠 E 车头 `90a10fdd`；CI 52039771027 release 和 test 都过）：本机 server 单元 56、场景 258 过 1 败，client 1163 过 1 败，game、world 0 败。败的两条：

- `remote_world::不是数就断开`：那时本机同时在跑总验收。之后整套重跑 3 遍、单条并行跑 72 次都过，原因没有查实，留言给联机甲。
- `scenario_payloads_net::联机开火`：早有的偶发，debase 查实是取到了自然刷的牛，修正 `38f4afba` 坐同一趟车。

那之后只动了规格文字、两处空白、两条摔落测试的准备（先关刷怪），点名重跑：client 85 条、server 12 条，0 败。

总验收（debug，`5aa388fc`）：`lan`、`solo`、`quic`、`mods` 四轮，不对的 0 处。

变异检查 1 处：`Streamer::receive` 不把算好的光照补给网格，`房主走到来客那边` 失败，抓到。
