# account-auth Specification

## Purpose

从启动器拿账号，向账号服务器登记和核对身份（Yggdrasil 接口的客户端这一侧），读出并核对材质属性的签名。登录归启动器管。

## Requirements

### Requirement: 找到账号服务器

系统 SHALL 从用户写的地址找到接口根地址并读它的元数据，照 authlib-injector 的服务端技术规范。

#### Scenario: 直接写接口地址

- **WHEN** 地址就是接口根
- **THEN** 得到服务器名、材质域名白名单和签名公钥

#### Scenario: 从首页找

- **WHEN** 地址是账号站首页，响应头 `X-Authlib-Injector-API-Location` 是 `/api/yggdrasil/`
- **THEN** 接口根是首页地址加这个相对路径，元数据从那里读

#### Scenario: 不是账号服务器

- **WHEN** 地址回的不是 JSON，或者没有人在听
- **THEN** 前一种报不是账号服务器，后一种报连不上

### Requirement: 登录和令牌

系统 SHALL 能用邮箱和密码换令牌，刷新、验证、吊销令牌，选角色，登出全部。账号服务器给的错误 SHALL 原样带回说明文字，和连不上区分开。密码和令牌 MUST NOT 出现在错误和调试输出里。

#### Scenario: 一个角色

- **WHEN** 账号只有一个角色，用对的密码登录
- **THEN** 得到令牌，选中的就是这个角色；验证令牌通过

#### Scenario: 几个角色

- **WHEN** 账号有两个角色，登录后没有选中的，用刷新选第二个
- **THEN** 新令牌选中第二个角色，旧令牌不能用了

#### Scenario: 密码不对

- **WHEN** 用错的密码登录
- **THEN** 错误是 `ForbiddenOperationException`，带账号服务器的说明文字

#### Scenario: 吊销

- **WHEN** 吊销一个令牌；另一个账号用密码登出全部
- **THEN** 这些令牌验证都不通过

#### Scenario: 不泄密

- **WHEN** 用一个特别的密码登录失败、用一个特别的令牌刷新失败，把错误和各个公开类型按调试格式打印出来
- **THEN** 里面没有这个密码和这个令牌

#### Scenario: 坏的响应

- **WHEN** 账号服务器回 500、回一半就断、回不是 JSON 的内容、回超过 1 MB 的内容
- **THEN** 都报账号服务器不可用，不 panic，不会一直等

### Requirement: 登记和查询会话

系统 SHALL 照规范 `join` 和 `hasJoined`。

#### Scenario: 登记后查得到

- **WHEN** 用有效的令牌登记一个字符串，再用角色名和同一个字符串查询
- **THEN** 得到带签名属性的档案；换一个字符串或名字查不到

#### Scenario: 令牌无效

- **WHEN** 用吊销了的令牌登记
- **THEN** 被拒绝，不是"连不上"

#### Scenario: 按名字查

- **WHEN** 一次查三个名字，其中一个不存在
- **THEN** 得到另外两个的 UUID 和名字

### Requirement: 材质属性

系统 SHALL 读出档案里 `textures` 属性的皮肤、披风网址和手臂粗细，用账号服务器的公钥验签名（SHA1withRSA），只收白名单里的域名。

#### Scenario: 签名对

- **WHEN** 属性由账号服务器的私钥签过，有皮肤（细手臂）和披风
- **THEN** 状态是已签名，读出两个网址和细手臂

#### Scenario: 签名不对

- **WHEN** 签名被改过，或者值被改过，或者没有签名
- **THEN** 前两种状态是无效，后一种是没签名

#### Scenario: 域名白名单

- **WHEN** 白名单是 `example.com`、`.skin.test`，网址的域名分别是 `example.com`、`a.example.com`、`a.skin.test`、`skin.test`
- **THEN** 第一个和第三个收，另外两个不收

#### Scenario: 坏数据

- **WHEN** 值不是 Base64、不是 JSON，或者网址不是 `http`、`https`
- **THEN** 没有材质，不 panic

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
