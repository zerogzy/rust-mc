# dedicated-server

## ADDED Requirements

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
