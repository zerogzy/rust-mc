# dedicated-server

## ADDED Requirements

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
