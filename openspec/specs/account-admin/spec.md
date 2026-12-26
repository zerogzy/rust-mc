# account-admin Specification

## Purpose

不开网页怎么管账号服务器：命令行有哪些命令，服务器开着时命令怎么交给它做，别的程序（专用服务器的控制台）怎么用同一套命令。

## Requirements

### Requirement: 命令行管理
`account_server <命令> <目录> [参数…]` SHALL 能安装、建账号、改密码、改权限、封号解封、标已验证、删用户、列用户、看和改站点设置。用户 SHALL 能写编号、邮箱或角色名。密码 SHALL 从标准输入读。做成了退出码 0；做不成 SHALL 把原因打到标准错误、退出码 1、什么都不改；命令不认识或参数个数不对 SHALL 打印用法、退出码 2。最后一个超级管理员 MUST NOT 被删、被封或降级。

#### Scenario: 命令行安装
- **WHEN** 对一个空目录跑 `install`，再启动
- **THEN** 能用那个邮箱和密码登录管理后台，安装向导打不开了；再跑一次 `install` 退出码 1

#### Scenario: 改密码
- **WHEN** 用角色名指定用户，跑 `password`
- **THEN** 新密码能登录，旧密码不行，原来的游戏令牌失效

#### Scenario: 封号和解封
- **WHEN** 跑 `ban`，再跑 `unban`
- **THEN** 封着时不能登录游戏，解封后能

#### Scenario: 最后一个超级管理员
- **WHEN** 只有一个超级管理员时，对他跑 `delete`、`ban`、`permission … normal`
- **THEN** 都是退出码 1，他的权限不变

#### Scenario: 列用户
- **WHEN** 跑 `list`
- **THEN** 每个用户一行，有编号、邮箱、昵称、权限和角色名，没有密码哈希

#### Scenario: 改站点设置
- **WHEN** 跑 `option <目录> site_name 新名字`，再跑 `option <目录> site_name`
- **THEN** 第二次打印 `新名字`；名字不认识、值不合要求时退出码 1

### Requirement: 服务器开着时也能用
服务器开着时，同样的命令 SHALL 由正在跑的服务器做，结果和退出码与没开时一样，并且马上生效。口令不对的连接 MUST 不做任何事。服务器关掉以后 `control.json` SHALL 不在了。

#### Scenario: 开着时建账号
- **WHEN** 服务器正在跑，对它的目录跑 `register`
- **THEN** 退出码 0，不重启就能用新账号登录

#### Scenario: 开着时做不成
- **WHEN** 服务器正在跑，`register` 用一个占用了的邮箱
- **THEN** 退出码 1，标准错误里有原因

#### Scenario: 口令不对
- **WHEN** 连上 `control.json` 里的端口，用别的口令发一条 `option`
- **THEN** 连接断开，没有回话，设置不变

#### Scenario: 联系不上
- **WHEN** 数据目录被占着，`control.json` 里的端口没有人听
- **THEN** 退出码 1，说明目录正被用着

### Requirement: 库里的管理命令
库 SHALL 提供 `command(站点, 参数, 密码)`，做的事和命令行一样，给专用服务器的控制台用。要密码的命令没给密码时 SHALL 生成一个随机密码并写在返回的文字里。

#### Scenario: 没给密码
- **WHEN** 用 `command` 建账号，不给密码
- **THEN** 返回的文字里有密码，用它能登录；两次生成的不一样
