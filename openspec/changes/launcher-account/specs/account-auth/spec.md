## REMOVED Requirements

### Requirement: 客户端登录

**Reason**: 用户 2026-12-29 定：照原版，账号由启动器管理，游戏里不登录。

**Migration**: 启动器登录、选角色、刷新令牌，再照「启动器传来的账号」传给客户端。`run/account.json` 不再读写，留着的文件不动。

### Requirement: 账号页

**Reason**: 用户 2026-12-29 定：标题画面不能有登录按钮，照原版。

**Migration**: 在启动器里登录。

## ADDED Requirements

### Requirement: 启动器传来的账号

客户端 SHALL 从命令行拿账号：`--username`、`--uuid`、`--accessToken` 照原版 26.3 的 `Main`，`--yggdrasilRoot` 是账号服务器的接口根地址。令牌和接口根地址都有时才是账号，否则是离线身份。名字和 UUID SHALL 马上能用，皮肤在后台查一次。令牌 MUST NOT 写进文件、日志和错误。

#### Scenario: 四个都给

- **WHEN** 命令行有这四个参数，账号服务器上这个角色有皮肤
- **THEN** 名字和 UUID 是传来的，查完以后画的是这张皮肤

#### Scenario: 两种写法

- **WHEN** 一次写 `--username Alice`，一次写 `--username=Alice`；UUID 一次带横线，一次不带
- **THEN** 得到的一样

#### Scenario: 什么都不给

- **WHEN** 命令行没有这几个参数
- **THEN** 是离线身份，名字 `Player`，UUID 由名字算

#### Scenario: 离线账号

- **WHEN** 只给 `--username Bob`；另一次再加 `--uuid` 和 `--accessToken 0`
- **THEN** 都是离线身份，叫 Bob；前一次 UUID 由名字算，后一次是传来的

#### Scenario: UUID 写坏了

- **WHEN** `--uuid` 不是 UUID
- **THEN** 照常启动，UUID 由名字算

#### Scenario: 启动不了的写法

- **WHEN** 四个参数里有一个后面没有值；名字不合 `net-protocol`「登录」的规则（空的、超过 16 个字、含空格等）；接口根地址不是网址
- **THEN** 启动失败，原因里有这个参数的名字，没有令牌

#### Scenario: 别的参数照旧

- **WHEN** 命令行里还有 `--userType msa --xuid 1 --clientId 2`，和 `--fov 90`
- **THEN** 前三个连值一起不管，`--fov 90` 照样起作用；当成未知参数打印的里面没有令牌

#### Scenario: 账号服务器连不上

- **WHEN** 启动时账号服务器关着
- **THEN** 名字和 UUID 照样是传来的，能进单人世界，画默认皮肤

### Requirement: 用传来的账号联机

客户端进服务器时 SHALL 用传来的令牌和 UUID 向账号服务器登记。对局域网开放时，房主有账号的 SHALL 向同一个账号服务器查来客登记过没有，房主离线的不查。客户端 MUST NOT 刷新或吊销令牌。

#### Scenario: 进服务器

- **WHEN** 用有效的令牌启动，进一个要验证账号的服务器
- **THEN** 进得去，服务器里的名字和 UUID 是账号服务器给的

#### Scenario: 令牌失效

- **WHEN** 令牌已经失效，进同一个服务器
- **THEN** 进不去，原因是 `disconnect.loginFailedInfo.invalidSession`；没有向账号服务器请求过刷新和吊销

#### Scenario: 离线的人

- **WHEN** 没有账号的客户端进同一个服务器
- **THEN** 进不去，服务器里没有人

#### Scenario: 对局域网开放

- **WHEN** 房主用账号启动，对局域网开放；来客一个用同一个账号服务器的账号，一个没有账号
- **THEN** 前一个进得来，名字和 UUID 是账号的，后一个进不来

### Requirement: 游戏里没有登录

游戏 SHALL 没有登录、选角色、退出账号的界面，照原版 26.3 的 `TitleScreen`。客户端 MUST NOT 读写 `account.json`。

#### Scenario: 标题画面

- **WHEN** 打开标题画面，一次离线，一次有账号
- **THEN** 两次的按钮一样，右上角什么都没有

#### Scenario: 留着旧文件

- **WHEN** 游戏目录里有以前的 `account.json`，不带账号参数启动
- **THEN** 是离线身份，文件的内容不变

## MODIFIED Requirements

### Requirement: 单人游戏的身份

单人游戏 SHALL 在启动器传来账号时用账号的角色，没传时用离线身份，没有账号也能玩。

#### Scenario: 登录后进世界

- **WHEN** 启动器传来角色 Alice，再开单人世界
- **THEN** 命令里玩家的名字是 Alice，UUID 是传来的

#### Scenario: 没登录进世界

- **WHEN** 没有账号参数就开单人世界
- **THEN** 能进，名字和 UUID 与原来一样

#### Scenario: 中文名字进世界

- **WHEN** 只给 `--username 小明`，开单人世界
- **THEN** 能进，名字是小明，UUID 由名字算
