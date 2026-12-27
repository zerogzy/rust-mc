# embedded-accounts

## Why

要验证账号的专用服务器，现在得另开一个账号服务器程序，两个都要管。开个小服的人想要一个程序就够。

## What Changes

- `server.properties` 的 `rmc-account-server` 写 `embedded` 时，专用服务器在自己进程里带一个账号服务器，数据和配置在服务器目录的 `accounts/` 里。
- 控制台多一条 `account <命令…>`，管账号，写法和 `account_server` 程序一样。
- 启动时在日志里写出网址、安装码，和配置上会让别人登录不了的地方。

## Capabilities

### Modified Capabilities

- `dedicated-server`: 新增需求「带着账号服务器」。

## Impact

- `crates/server`：新文件 `dedicated/accounts.rs`；依赖 `account_server`，放在默认打开的 cargo 特性 `embedded-accounts` 里。
- `crates/client`：依赖 `server` 时关掉这个特性，账号服务器不编进游戏。
- 没有新的第三方依赖：`account_server` 已经在工作区里。
