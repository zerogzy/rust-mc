# account-admin：命令行管理、嵌进专用服务器的接口

## Why

没有浏览器的机器上只能建账号，改密码、封号、改设置都要开网页；服务器开着时连建账号也不行，因为数据文件被占着。专用服务器也需要一套指令管理嵌在它里面的账号服务器。

## What Changes

- 命令行加：安装、改密码、改权限、封号解封、标已验证、删用户、列用户、看和改站点设置、发一封测试信。
- 服务器开着时，命令行把命令转给正在跑的服务器做；没开时直接开数据目录做。
- 库里给一个 `command`，专用服务器的控制台指令用同一套。
- 定下嵌进专用服务器的约定：`server.properties` 写 `embedded`，数据在服务器目录的 `accounts/`。`dedicated.rs`、`properties.rs` 由联机那边改，不在这个变更里。

## Capabilities

### New Capabilities

- `account-admin`：账号服务器的命令行管理。

### Modified Capabilities

无。`account-server` 的「命令行建账号」照旧成立。

## Impact

- 只动 `crates/account_server`，没有新依赖。
- 数据目录里，服务器开着时多一个 `control.json`，关掉就删。
