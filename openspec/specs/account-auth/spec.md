# account-auth Specification

## Purpose

向账号服务器登录、登记和核对身份（Yggdrasil 接口的客户端这一侧），读出并核对材质属性的签名。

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

### Requirement: 客户端登录

客户端 SHALL 能登录账号、选角色、退出，网络请求不堵住画面。令牌保存在本机文件里，密码 MUST NOT 写进任何文件。

#### Scenario: 登录并记住

- **WHEN** 填对地址、邮箱、密码登录，账号有一个角色，然后重开
- **THEN** 两次都是已登录，角色相同；文件里有令牌，没有密码

#### Scenario: 选角色

- **WHEN** 账号有两个角色，登录后选第二个
- **THEN** 已登录的是第二个角色；重开后还是它

#### Scenario: 登录失败

- **WHEN** 密码不对，或者账号一个角色也没有，或者地址不是账号服务器
- **THEN** 三种都停在没登录，各有原因，第一种带账号服务器的说明文字；不写文件

#### Scenario: 令牌要刷新

- **WHEN** 存的访问令牌失效但是还能刷新，重开
- **THEN** 换成新令牌，仍然是已登录，文件更新

#### Scenario: 令牌被吊销

- **WHEN** 存的令牌被账号服务器吊销，重开
- **THEN** 变成没登录，提示要重新登录，地址和登录名还在

#### Scenario: 账号服务器连不上

- **WHEN** 存着登录，重开时账号服务器关着
- **THEN** 仍然是已登录，角色照旧，令牌不丢；以前下载过的自己的皮肤照样画得出来

#### Scenario: 退出

- **WHEN** 退出登录，账号服务器开着或者关着
- **THEN** 本地都清掉；开着时令牌也失效

#### Scenario: 旧请求回来晚了

- **WHEN** 登录还没返回就取消，之后返回了成功
- **THEN** 仍然是没登录，不写文件

#### Scenario: 文件坏了

- **WHEN** 账号文件不是 JSON，或者缺字段
- **THEN** 当成没登录，不 panic

### Requirement: 账号页

标题画面 SHALL 能打开账号页，用鼠标和键盘登录、选角色、退出。密码框 MUST 显示成掩码，不能复制。

#### Scenario: 用键盘登录

- **WHEN** 打开账号页，依次填地址、邮箱、密码，按回车
- **THEN** 登录成功后页面显示角色名和服务器名

#### Scenario: 密码不露出来

- **WHEN** 在密码框里输入，全选后复制、剪切，再离开页面回来
- **THEN** 画出来的是掩码，剪贴板没有变，回来时框是空的

#### Scenario: 明文地址

- **WHEN** 地址是 `http://` 开头的外网地址；另一次是 `http://127.0.0.1`
- **THEN** 前一次有警告，后一次没有

### Requirement: 单人游戏的身份

单人游戏 SHALL 在登录后用账号的角色，没登录时用离线身份，不登录也能玩。

#### Scenario: 登录后进世界

- **WHEN** 登录了角色 Alice 再开单人世界
- **THEN** 命令里玩家的名字是 Alice，UUID 是账号给的

#### Scenario: 没登录进世界

- **WHEN** 没有登录就开单人世界
- **THEN** 能进，名字和 UUID 与原来一样
