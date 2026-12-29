# 设计

## D1 照哪里

原版 26.3：`net.minecraft.client.main.Main`（参数）、`net.minecraft.client.User`（拿在手里的）、`Minecraft` 的构造函数和 `getGameProfile`（查一次档案）、`ClientHandshakePacketListenerImpl.authenticateServer`（登记）。账号服务器的地址原版没有参数，由 authlib-injector 的 `-javaagent:authlib-injector.jar=<接口根地址>` 给。

有意和原版不同的：

| 原版 | 这里 | 原因 |
|---|---|---|
| 没有 `--accessToken` 就不启动 | 当离线 | 直接双击 exe 要能玩 |
| 没有 `--username` 时叫 `Player` 加三位随机数 | 叫 `Player` | 和现在一样，单人存档认的是这个人 |
| 名字不检查 | 不能用的名字（D5）不启动，报是哪个参数 | 这样的名字哪个世界都进不去 |
| 参数后面没有值时把下一个参数当值 | 报错退出 | 和 `--game-dir` 一样，多半是漏写了 |
| 单人世界用查到的档案，名字也是账号服务器的 | 名字用传来的，只取皮肤 | 原版在改过名、启动器还没更新时两个名字对不上，会退成离线 UUID |

## D2 参数

`crates/client/src/user.rs` 的 `split(args)` 把账号参数从命令行里挑出来，返回账号和剩下的参数；`parse_args` 只看剩下的，所以「忽略未知参数」那一行不会打印出令牌。`--名字 值` 和 `--名字=值` 都认（joptsimple 两种都认）。`--userType`、`--xuid`、`--clientId` 连值一起收下不管：启动器对别的版本会传，26.3 自己已经没有 `--userType`。

`--uuid` 带不带横线都认，写坏了警告一行，用名字算离线 UUID（`Main.hasValidUuid`）。令牌和 `--yggdrasilRoot` 要两个都有才算账号；只有一个时是离线，名字和 UUID 照传来的用。启动器对离线账号会传一个没用的令牌，所以只有令牌不算错。`--yggdrasilRoot` 不是网址时不启动：悄悄当离线的话，玩家会以为用着账号。

令牌在命令行里，同一个用户的别的程序看得见，和原版一样。

## D3 `account::User`

代替 `Login`，对着原版的 `User` 加上 `Minecraft.profileFuture`：

- 建好就有名字和 UUID，不等网络。
- 有账号的在后台查一次：找接口、读介绍、按 UUID 查档案，拿到材质属性。名字以传来的为准。查不到就没有皮肤，不重试（原版也只查一次）。
- 程序一开始就建好，界面建好以前归 `App`，之后归 `Gui`：命令行直接开的世界比界面早，也要有账号。
- `game_profile()` 等这一次查完再给，照 `Minecraft.getGameProfile`；开单人世界和对局域网开放时用，否则来客看不见房主的皮肤。最多等到请求自己的时限。画面上每帧用的是不等的 `profile()`。
- `joiner()` 用到时才找接口，找到的记住：启动时账号服务器关着、后来开了，照样能进服务器。
- 没有刷新、吊销和存盘。令牌失效时登记被拒绝，断开页写原版的「无效会话（请尝试重启游戏和启动器）」。

`Api` 的登录、刷新、验证、吊销留着：规格「登录和令牌」没变，测试和总验收扮启动器时用。

## D4 测试

- `crates/account/tests/scenario/launcher_account.rs`：`User` 对假账号服务器（真的 HTTP）。
- `crates/client/src/scenario_launch_account.rs`：命令行、标题画面、单人的身份、进一个真的专用服务器、对局域网开放。
- `net_acceptance` 加一轮 `account`：专用服务器带着自己的账号服务器，`net_acceptance` 扮启动器登录拿令牌，用参数起两个真的客户端，核对名字、UUID；再用吊销了的令牌和不带账号各试一次，都进不来；房主用账号开单人世界、对局域网开放，没有账号的进不来，有账号的进得来。原来的几轮没有账号，不变。
- 端到端：release 客户端的标题画面截图，右上角没有按钮。

## D5 名字可以有中文

用户 2026-12-29 07:0x 定，有意和原版不同。原版 `StringUtil.isValidPlayerName` 只许 33～126 的 ASCII，规则在 `protocol::is_valid_player_name` 一处改：客户端参数、进服务器、局域网、内嵌服务端、账号服务器给回来的名字都走它。

- 许各种文字里看得见的字；空白、控制符、零宽和换方向的字符、空白的字母（U+3164 等）、变体选择符不许，否则两个名字看着一样。
- 原版许的 ASCII 符号照样许，`@ " ' \ / : * ? < > |` 也是；`§` 照原版不许。所以名字不能拿去拼路径，要用 UUID，拼网址要转义。
- 长度照原版按 UTF-16 算 16 个。协议里的上限是 16 个 UTF-16 单位、48 字节，16 个汉字正好 48 字节；存档按 UUID 起文件名，名字只写在 JSON 里，都不用改格式。
- 原版命令里 ASCII 以外的名字要加引号。补全填进去的名字不带引号，所以 `Reader::read_name` 让不加引号的也认。
- 账号服务器多一种规则 `game`，作为默认；最短从 3 改成 1，两个字的中文名才建得了。逐个码点和协议那条比过。它单独也能用，所以不依赖 `protocol`，各写一份。
- 比较名字照旧只对 ASCII 不分大小写。
- 看得见看不见按 Unicode 的分类判断，用 `unicode-general-category`（工作区里已经有的依赖）。不用标准库的 `escape_debug`：各版 Rust 对泰文这类附加符号给的结果不一样。
