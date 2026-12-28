# dedicated-server Specification

## Purpose

专用服务器程序 `server`：配置和名单文件（格式照原版 26.3）、谁能进来、QUIC 和 WebSocket 两种线路、加入离开和聊天的广播、超时、状态、控制台和关闭。世界不在这里。

## Requirements

### Requirement: 配置文件

服务器 SHALL 从启动目录的 `server.properties` 读配置，格式和项的名字、默认值照原版 `Settings`、`DedicatedServerProperties`。缺的项补默认值后写回，解析不了的值用默认值，不认识的键保留。

#### Scenario: 首次启动生成

- **WHEN** 在空目录启动服务器
- **THEN** 目录里出现 `server.properties`，第一行是 `#Minecraft server properties`，里面有 `motd=A Minecraft Server`、`max-players=20`、`server-port=25565`、`white-list=true`、`rmc-websocket-port=25566`，键按字典序

#### Scenario: 读已有的值

- **WHEN** `server.properties` 里写了 `motd=\u4f60\u597d world`、`max-players=3`、`white-list=true`
- **THEN** 服务器的说明是"你好 world"，人数上限 3，白名单开着

#### Scenario: 坏值用默认

- **WHEN** `server.properties` 里写了 `max-players=很多`、`white-list=maybe`
- **THEN** 启动成功，人数上限 20，白名单照 `Boolean.parseBoolean` 是关的；日志里有一行说 `max-players` 的值不对

#### Scenario: 不认识的键保留

- **WHEN** `server.properties` 里有一行 `some-mod-key=abc`，启动服务器再看文件
- **THEN** 文件里还有 `some-mod-key=abc`，同时补上了缺的项

### Requirement: 名单文件

服务器 SHALL 在启动目录读写 `ops.json`、`whitelist.json`、`banned-players.json`、`banned-ips.json`，文件名、字段、日期格式照原版。

#### Scenario: 首次启动生成

- **WHEN** 在空目录启动服务器
- **THEN** 四个名单文件都出现，内容是空的 JSON 数组

#### Scenario: 读原版写出的文件

- **WHEN** 目录里放着原版格式的四个文件（管理员一条 `level` 4、`bypassesPlayerLimit` true；白名单一条；玩家封禁一条，`expires` 是 `forever`、带 `reason`；IP 封禁一条，带到期时间）
- **THEN** 启动后名单里各有那一条，字段都读对

#### Scenario: 改了就存

- **WHEN** 往白名单加一个人、封禁一个人
- **THEN** 不用停服务器，`whitelist.json`、`banned-players.json` 里已经有他们，字段名和日期格式是原版的

#### Scenario: 过期的封禁不算

- **WHEN** `banned-players.json` 里有一条到期时间在过去的封禁
- **THEN** 那个玩家能登录

#### Scenario: 坏文件不让服务器起不来

- **WHEN** `ops.json` 的内容不是 JSON
- **THEN** 服务器照常启动，管理员名单是空的，日志里有一行说明，原文件被留了一份备份而不是直接盖掉

### Requirement: 登录检查

服务器 SHALL 照原版 `PlayerList.canPlayerLogin` 的次序和原因拒绝登录：玩家封禁、白名单、IP 封禁、满员。

#### Scenario: 被封禁的玩家

- **WHEN** Alice 被封禁，原因"刷屏"，她来登录
- **THEN** 被断开，原因的语言键是 `multiplayer.disconnect.banned.reason`，参数里有"刷屏"

#### Scenario: 限时封禁带到期时间

- **WHEN** Alice 被封禁到将来的某个时间，她来登录
- **THEN** 断开原因里另有 `multiplayer.disconnect.banned.expiration`

#### Scenario: 不在白名单

- **WHEN** 白名单开着，Bob 不在名单里，他来登录
- **THEN** 被断开，原因是 `multiplayer.disconnect.not_whitelisted`

#### Scenario: 管理员不用在白名单

- **WHEN** 白名单开着，Bob 不在白名单但是管理员
- **THEN** 能登录

#### Scenario: IP 被封禁

- **WHEN** `127.0.0.1` 被封禁，任何人从本机来登录
- **THEN** 被断开，原因是 `multiplayer.disconnect.banned_ip.reason`

#### Scenario: 次序

- **WHEN** Alice 既被玩家封禁、IP 也被封禁、白名单开着且不在名单里
- **THEN** 断开原因是玩家封禁的那一条

#### Scenario: 满员

- **WHEN** 人数上限 1，已经有一个人在线，Bob 来登录
- **THEN** 被断开，原因是 `multiplayer.disconnect.server_full`

#### Scenario: 管理员绕过满员

- **WHEN** 人数上限 1，已经有一个人在线，Bob 是 `bypassesPlayerLimit` 为 true 的管理员
- **THEN** 能登录

#### Scenario: 同名后来者踢掉先来的

- **WHEN** Alice 在线，另一条连接也用 Alice 登录
- **THEN** 先来的被断开，原因是 `multiplayer.disconnect.duplicate_login`；后来的进了游戏；在线的只有一个 Alice

### Requirement: 两种线路

服务器 SHALL 同时在 QUIC 和 WebSocket 上听，两边进来的玩家在同一个服务器里。

#### Scenario: 各连一个

- **WHEN** Alice 从 QUIC、Bob 从 WebSocket 登录
- **THEN** 两人都收到 `login` 包（实体编号不同），各自收到的玩家列表里有两个人

#### Scenario: 坏网络上也能进

- **WHEN** 两条线路各经过一个 100 毫秒延迟、5% 丢包的中继，Alice、Bob 各从一条登录
- **THEN** 两人都在 15 秒内进了游戏

#### Scenario: 关掉一种

- **WHEN** 配置里 `rmc-websocket-port=-1`
- **THEN** 服务器只有 QUIC 的地址，QUIC 能登录

#### Scenario: 身份不变

- **WHEN** 启动服务器记下证书指纹，停掉，在同一个目录再启动
- **THEN** 指纹一样；客户端固定着第一次的指纹，第二次还能连上

### Requirement: 加入、离开和聊天

玩家进出时服务器 SHALL 告诉其他人；聊天 SHALL 转给所有人。说得太快的照 `server-limits` 的刷屏限制处理。说给所有人的话 SHALL 在服务器的日志里各记一行，不管是玩家说的、控制台说的还是函数里说的：聊天、`/say`、`/me` 前面是 `[Not Secure]`，其余（进出、死亡、进度、`/random roll`）前面是 `System chat:`（照 `MinecraftServer.logChatMessage`、`sendSystemMessage`）。只说给一部分人的（`tellraw`、只给队友看的死亡消息）SHALL NOT 记。

#### Scenario: 加入的广播

- **WHEN** Alice 在线，Bob 登录
- **THEN** Alice 收到 Bob 的玩家列表项和系统消息 `multiplayer.player.joined`（参数 Bob）

#### Scenario: 离开的广播

- **WHEN** Alice、Bob 在线，Bob 断开
- **THEN** Alice 收到去掉 Bob 的 `player_info_remove` 和系统消息 `multiplayer.player.left`（参数 Bob）

#### Scenario: 聊天

- **WHEN** Alice（QUIC）发聊天"你好"
- **THEN** Alice 和 Bob（WebSocket）都收到系统消息 `chat.type.text`，参数是 Alice 和"你好"

#### Scenario: 坏网络上的聊天不丢不乱

- **WHEN** 服务器关了聊天的刷屏限制（`chat-spam-threshold-seconds=0`），经过 100 毫秒延迟、5% 丢包的中继，Alice 连发 20 句编了号的聊天
- **THEN** Bob 按次序收到全部 20 句

#### Scenario: 函数里说的话进日志

- **WHEN** 数据包的 `#minecraft:load` 函数里 `say 装好了`，又排了两刻以后跑的函数 `say 过了两刻`，控制台执行 `reload`
- **THEN** 日志里依次有 `[Not Secure] [Server] 装好了`、`[Not Secure] [Server] 过了两刻`，各一行

#### Scenario: 死亡消息进日志

- **WHEN** Alice、Bob 在线，Alice 死了；然后规则 `show_death_messages` 关掉，Bob 也死了
- **THEN** 日志里有一行 `System chat:` 加 Alice 的死亡消息，没有 Bob 的

#### Scenario: 停服前的死亡消息也进日志

- **WHEN** 控制台执行 `kill Alice`，下一刻还没走就停服
- **THEN** 日志里有一行 Alice 的死亡消息

#### Scenario: 函数里的进度和掷点进日志

- **WHEN** 排了一个函数，里面依次是 `tellraw @a "悄悄话"`、`random roll 1..2`、`advancement grant @a only t:a`，这个进度的奖励函数里 `say 领奖`，Alice 在线
- **THEN** 日志里各有一行：`System chat:` 加掷点的结果、`[Not Secure] [Alice] 领奖`、`System chat:` 加 Alice 取得进度；没有悄悄话

### Requirement: 超时

服务器 SHALL 踢掉没有响应的连接和空闲太久的玩家。

#### Scenario: 不答保活

- **WHEN** 一个进了游戏的客户端不再处理任何包（连接没断）
- **THEN** 过了保活时限它被断开，原因是 `disconnect.timeout`，其他人收到它离开的广播

#### Scenario: 线路断了

- **WHEN** 一个玩家的线路变成黑洞（包全丢）
- **THEN** 过了读超时服务器把他算作离开，其他人收到广播

#### Scenario: 空闲太久

- **WHEN** 空闲时限设成 1 秒，Alice 进来以后什么也不发，Bob 每 200 毫秒发一句聊天
- **THEN** Alice 被断开，原因是 `multiplayer.disconnect.idling`；Bob 还在线

#### Scenario: 不设空闲时限

- **WHEN** `player-idle-timeout=0`，Alice 进来以后 3 秒什么也不发
- **THEN** Alice 还在线

### Requirement: 状态

服务器 SHALL 回答状态查询，内容来自配置和在线玩家。启动目录里有 `server-icon.png` 时 SHALL 把它带在状态里，要正好 64×64；不能用的 SHALL 在日志里警告，不影响启动。照原版 `MinecraftServer.loadStatusIcon`。

#### Scenario: 查到说明和人数

- **WHEN** `motd=测试服`、`max-players=5`，Alice 在线，另一个客户端查状态
- **THEN** 得到说明"测试服"、上限 5、在线 1、样本里有 Alice

#### Scenario: 藏起在线玩家

- **WHEN** `hide-online-players=true`，Alice 在线，查状态
- **THEN** 在线 1，样本是空的

#### Scenario: 关掉状态

- **WHEN** `enable-status=false`，查状态
- **THEN** 查询失败；登录不受影响

#### Scenario: 服务器图标

- **WHEN** 启动目录里有一张 64×64 的 `server-icon.png`，启动后查状态
- **THEN** 状态里的图标和文件的每个字节都一样，日志里没有说到它的警告

#### Scenario: 没有图标

- **WHEN** 启动目录里没有 `server-icon.png`，启动后查状态
- **THEN** 状态里没有图标，日志里没有说到它的警告

#### Scenario: 图标不能用

- **WHEN** `server-icon.png` 不是 PNG、是空的、截断在写宽高的地方，或者是 32×32、128×128、65×64、64×63 的 PNG，启动后查状态
- **THEN** 服务器照常启动，状态里没有图标，日志里有一行说到 `server-icon.png` 的警告

### Requirement: 控制台和关闭

服务器 SHALL 从控制台读命令，`stop` 让它正常关闭：通知玩家、存名单、退出。

#### Scenario: stop

- **WHEN** Alice 在线，控制台输入 `stop`
- **THEN** Alice 被断开，原因是 `multiplayer.disconnect.server_shutdown`；服务器停止运行，`run` 返回 0

#### Scenario: 不认识的命令

- **WHEN** 控制台输入 `foo`
- **THEN** 输出一行说不认识这个命令，服务器继续运行

#### Scenario: 输入关了不退出

- **WHEN** 服务器程序的标准输入一开始就是关的
- **THEN** 服务器照常运行，能登录

#### Scenario: 程序能起能停

- **WHEN** 在空的临时目录运行 `server` 程序，从标准输入喂一行 `stop`
- **THEN** 进程退出码 0，目录里有 `server.properties`、四个名单文件和 `rmc-identity.pem`

### Requirement: 账号验证

`online-mode=true` 并且 `rmc-account-server` 写了账号服务器的地址时，服务器 SHALL 向它验证每个从网络进来的玩家，用它给的 UUID 和名字查名单。账号服务器出问题时 MUST 拒绝登录，不能退回离线模式。

#### Scenario: 配置项

- **WHEN** 在空目录启动服务器
- **THEN** `server.properties` 里有 `online-mode=true`、`prevent-proxy-connections=false` 和空的 `rmc-account-server`；日志里有一行说没有配账号服务器、按离线模式跑

#### Scenario: 用账号登录

- **WHEN** 服务器配了账号服务器，账号服务器上有角色 Alice，她登录后分别从 QUIC、WebSocket 进来
- **THEN** 进了游戏，UUID 是账号服务器给的，`login` 包的 `online_mode` 是真，别人收到的玩家列表项里有她的 `textures` 属性

#### Scenario: 冒名

- **WHEN** 服务器配了账号服务器，有人不登录账号、用管理员的名字进来
- **THEN** 进不来

#### Scenario: 名单按账号认人

- **WHEN** 白名单里是账号 Alice 的 UUID；另一次把她封禁，再把角色改名成 Alicia 后登录
- **THEN** 前一次能进；后一次仍然被断开，原因是 `multiplayer.disconnect.banned.reason`

#### Scenario: 账号服务器关了

- **WHEN** 账号服务器在服务器启动前就关着，或者启动后才关，然后有人来登录
- **THEN** 服务器照常启动并警告一行，登录的人被断开，原因是 `multiplayer.disconnect.authservers_down`

#### Scenario: 防代理

- **WHEN** `prevent-proxy-connections=true`，账号服务器记下的登记 IP 和服务器看到的不同
- **THEN** 被断开，原因是 `multiplayer.disconnect.unverified_username`；IP 相同时能进

### Requirement: 带着账号服务器

`online-mode=true` 并且 `rmc-account-server=embedded` 时，专用服务器 SHALL 在自己进程里启动一个账号服务器，用它验证玩家，数据和配置放在服务器目录的 `accounts/` 里。账号服务器起不来时服务器 MUST NOT 启动，MUST NOT 退回离线模式。控制台的 `account <命令…>` SHALL 能管理它的账号，不卡住游戏。

#### Scenario: 第一次启动
- **WHEN** 服务器目录是空的，`rmc-account-server=embedded`，启动
- **THEN** 建好 `accounts/`，日志里有账号服务器的网址和安装码，接口根地址能连

#### Scenario: 从建账号到进游戏
- **WHEN** 控制台先后执行 `account install`、`account register <邮箱> Alice`，用回答里的密码登录，再连这个服务器
- **THEN** 进了游戏，UUID 和账号服务器上 Alice 的一样

#### Scenario: 没登录的人
- **WHEN** 有人不登录账号，用 Alice 的名字连进来
- **THEN** 被拒绝

#### Scenario: 命令写错
- **WHEN** 控制台执行 `account`、`account nothing`，或者封一个不存在的用户
- **THEN** 前两个给出用法，后一个说没有这个用户；服务器照常跑

#### Scenario: 参数里有空格
- **WHEN** 执行 `account option site_name "我的 服务器"`，再执行 `account option site_name`
- **THEN** 回答里是 `我的 服务器`；引号没有配对的命令不执行，说明原因

#### Scenario: 没有带账号服务器
- **WHEN** `rmc-account-server` 空着或者写的是网址，控制台执行 `account list`
- **THEN** 说明现在没有带账号服务器、怎么打开

#### Scenario: 起不来
- **WHEN** 账号服务器的端口被占用，或者 `accounts/config.json` 写坏了，启动
- **THEN** 服务器起不来，原因里说是账号服务器和具体为什么

#### Scenario: 关服再开
- **WHEN** 关掉服务器，在同一个目录再开
- **THEN** 关掉以后账号服务器的端口连不上；再开能起来，原来的账号还在

#### Scenario: 玩家发命令
- **WHEN** 4 级管理员在聊天栏发 `/account list`
- **THEN** 当成不认得的命令，不执行

### Requirement: 带着世界

专用服务器 SHALL 在启动时打开 `level-name` 目录里的世界，没有就照 `level-seed`、`level-type`、`generator-settings`、`gamemode`、`difficulty` 新建；已经有存档时种子和世界类型 MUST 以存档为准。世界 SHALL 每刻推进；没有玩家超过 `pause-when-empty-seconds` 秒时 SHALL 停下，有人进来马上继续。关服、`save-all` 和定时 SHALL 存档，`save-off` 之后不定时存。存档格式和单人的一样。世界打不开时服务器 MUST NOT 启动，写明原因。

#### Scenario: 新建和再打开
- **WHEN** 空目录里 `level-seed=42` 启动，关服，把 `level-seed` 改成 43 再启动
- **THEN** 两次的种子都是 42，第一次改过的方块还在

#### Scenario: 种子写的是字
- **WHEN** `level-seed=hello`
- **THEN** 种子是原版给 `hello` 算出来的那个数

#### Scenario: 单人的存档拿来开服
- **WHEN** 把单人存档的目录当 `level-name`
- **THEN** 打得开，方块、动物、时间和单人里一样

#### Scenario: 没有人时停下
- **WHEN** `pause-when-empty-seconds=1`，没有人，过了 2 秒
- **THEN** 游戏刻不再增加；有人进来以后接着增加

#### Scenario: 世界坏了
- **WHEN** `world.json` 是更新版本的游戏写的
- **THEN** 服务器起不来，说明原因，文件没有动

### Requirement: 玩家在世界里

玩家进来时 SHALL 读他自己的存档，放到上次的位置和模式；新来的 SHALL 在世界出生点、用 `gamemode` 的模式，`force-gamemode=true` 时每次进来都换成它。SHALL 发给他视距以内的区块，视距取 `view-distance` 和他自己报的小的那个。离开时 SHALL 马上存。在 `ops.json` 里的 SHALL 有那一级的命令权限，在线时改名单马上生效。

#### Scenario: 离开再进来
- **WHEN** Alice 被传送到 (100, 80, 100)、拿着 5 个钻石离开，再进来
- **THEN** 还在那里，还拿着 5 个钻石；另一个玩家 Bob 的东西没有变

#### Scenario: 新来的站在地面上
- **WHEN** `gamemode=survival` 的超平坦世界，没来过的 Alice 进来
- **THEN** 她是生存模式，站在地面上，没有掉血

#### Scenario: 没落脚就走了
- **WHEN** 同样的世界，没来过的 Alice 刚进来、周围的区块还没加载就离开，再进来等到落脚
- **THEN** 她站在地面上，没有掉血

#### Scenario: 强制模式
- **WHEN** Alice 用创造模式离开，配置改成 `gamemode=survival`、`force-gamemode=true` 重启，她再进来
- **THEN** 她是生存模式；`force-gamemode=false` 时还是创造

#### Scenario: 收到区块
- **WHEN** Alice 进来，`view-distance=4`，客户端报 10
- **THEN** 收到她周围 4 圈以内的全部列，内容和服务端的一样，圈外的不发

#### Scenario: 管理员的命令
- **WHEN** 控制台 `op Alice`，Alice 执行 `time set noon`；`deop Alice` 以后再执行
- **THEN** 第一次时间变了，第二次报没有这条命令，时间没变

#### Scenario: 控制台的命令作用在世界上
- **WHEN** 控制台执行 `setblock 0 100 0 stone`
- **THEN** 世界里那一格是石头，在线、看得到那一列的玩家收到这个改动

### Requirement: 装模组 jar

服务器程序启动时 SHALL 装 `<目录>/mods` 里的模组 jar，挑哪些、怎么装、装不了怎么办和客户端一样。没有这个目录时 SHALL 当作没有 jar。Java 25 SHALL 照客户端的次序找，`run/java-home.txt` 和 `run/jre` 从 `<目录>` 算起。

#### Scenario: jar 里的方块两端都有
- **WHEN** 服务器的 `mods` 目录和客户端的模组目录里放着同一个没有移植版的 jar
- **THEN** 客户端进得去

#### Scenario: 服务器没有客户端的 jar
- **WHEN** 客户端装着一个有方块的 jar，服务器的 `mods` 目录里没有
- **THEN** 客户端进不去，断开的原因里有这个模组的 id

### Requirement: 远程控制台
`enable-rcon=true` 时服务器 SHALL 在 `rcon.port` 上听 RCON，报对 `rcon.password` 的连接能执行命令，权限和控制台一样，来源的名字是 `Rcon`，反馈回给它。`broadcast-rcon-to-ops` 管这些命令告不告诉管理员、记不记日志。没有密码、端口不对或被占着时 SHALL 警告并不开，服务器照常跑。连接数 SHALL 有上限，一直不报密码的 SHALL 断开。

#### Scenario: 报对密码以后执行命令
- **WHEN** 远程控制台报对密码，发 `list`、`/list`、不认识的命令、不认识的请求、`ban-ip 10.1.2.3`
- **THEN** 回答带着请求的编号，内容和控制台执行的一样；不认识的说明原因；封禁的来源是 `Rcon`

#### Scenario: 密码不对
- **WHEN** 没报密码、报错密码、报对以后又报错，再发命令
- **THEN** 回编号 -1，命令不执行

#### Scenario: 包拆开了或连着到
- **WHEN** 几个请求连着发，中间断成两段到
- **THEN** 按次序一个个回答

#### Scenario: 回答很长
- **WHEN** 命令的反馈超过 4096 个字
- **THEN** 分成几条回，编号一样，接起来是完整的

#### Scenario: 乱发
- **WHEN** 对方发来的长度不对
- **THEN** 断开它，别的连接照常能用

#### Scenario: 告诉管理员
- **WHEN** `broadcast-rcon-to-ops` 开着或关着，远程控制台执行一条会告诉管理员的命令
- **THEN** 开着时在线的管理员收到、日志里有；关着时都没有

#### Scenario: 开不了
- **WHEN** 没写密码、端口是 0 或超出范围、端口被占着
- **THEN** 日志里警告，远程控制台不开，玩家照样能进

#### Scenario: 远程停服务器
- **WHEN** 远程控制台发 `stop`
- **THEN** 先收到回答，再断开，服务器停下

### Requirement: 查询协议
`enable-query=true` 时服务器 SHALL 在 `query.port` 的 UDP 上照 GS4 回答说明、世界名、人数、上限、端口和玩家名单。对方 SHALL 先要到令牌才能问，令牌只对要它的地址有效。端口用不了时 SHALL 警告并不开。

#### Scenario: 问简单的
- **WHEN** 拿着令牌问简单的状态
- **THEN** 收到说明、`SMP`、世界名、人数、上限、端口、地址，次序和写法照原版

#### Scenario: 问全部
- **WHEN** 拿着令牌问全部状态
- **THEN** 收到照原版次序的键值和在线玩家的名字

#### Scenario: 没有令牌
- **WHEN** 没有令牌、令牌不对或用别的地址要来的令牌问
- **THEN** 不回答；之后正常的请求照样回答

#### Scenario: 端口和 QUIC 撞了
- **WHEN** `query.port` 和 `server-port` 一样，QUIC 开着
- **THEN** 日志里警告要换一个端口，查询协议不开，玩家照样能进

### Requirement: 看门狗
服务器程序跑着时，一刻比该开始的时候晚了超过 `max-tick-time` 毫秒，SHALL 写 `crash-reports/crash-<时间>-server.txt`、记日志、以退出码 1 结束程序，不再存世界。不大于 0 时 SHALL 不管。正常关服时的存盘 SHALL 不算。

#### Scenario: 一刻卡住
- **WHEN** 一刻走的时间超过 `max-tick-time`
- **THEN** 程序以退出码 1 结束，有一份报告，写着卡在哪

#### Scenario: 关掉
- **WHEN** `max-tick-time=-1`，执行一条很慢的命令再 `stop`
- **THEN** 程序正常停下，没有报告

### Requirement: 要玩家装资源包

`resource-pack` 写了网址时，服务器 SHALL 在配置阶段把它推给客户端，收到最后的回答（装好、不要、下载失败、网址不对、换不上、丢弃）才让进游戏。UUID 没写 SHALL 由网址算。`require-resource-pack=true` 时回答不要的 SHALL 断开；别的失败照样让进。SHA-1、UUID、提示写错的 SHALL 记警告；UUID 写错的不推。

#### Scenario: 等玩家装好
- **WHEN** 客户端回了接受、下载好了，过一会儿才回装好
- **THEN** 装好之前不在在线名单里，之后进游戏；推的包带着网址、SHA-1 和有颜色的提示

#### Scenario: 不要这个包
- **WHEN** 客户端回答不要
- **THEN** 没写必须装的照样进游戏，写了的被断开；必须装的包下载失败时照样进

#### Scenario: 配置写错
- **WHEN** SHA-1 不是 40 位十六进制、提示不是 JSON，或者 UUID 写错
- **THEN** 日志有警告；前两样照样推包，UUID 写错的不推、直接让进

### Requirement: 挑自带的模组

服务器程序 SHALL 认 `--mods <id,id,…>`，写在目录后面，意思和客户端的一样：只装列出来的这些模组。不写时 SHALL 照 `<目录>/mods` 里的模组文件、jar 和开关文件装，认法和客户端一样（`mod-loading`「模组文件决定装哪些」）。一个 id 都没有、或者有找不到的 id 时 MUST NOT 启动，写明原因。

#### Scenario: 装上默认不装的
- **WHEN** 带着 `--mods betteranimalsplus` 启动，再不带它启动一次，两次都在控制台查驯鹿
- **THEN** 带着的那次认识驯鹿，另一次不认识

#### Scenario: 按目录装
- **WHEN** `<目录>/mods` 里放 `betteranimalsplus.dll` 启动一次；换成给另一份引擎编的同一个模组启动一次；换成 `corn_delight.dll` 和 `farmersdelight.dll` 再启动一次，都不带 `--mods`
- **THEN** 第一次认识驯鹿；第二次照常启动，不认识驯鹿，日志写明不是同一次编译的；第三次两个都装上了

#### Scenario: 写错了
- **WHEN** `--mods` 后面是不存在的 id，或者什么都没有
- **THEN** 程序退出，退出码不是 0，写明是哪里不对
