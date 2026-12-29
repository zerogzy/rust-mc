## MODIFIED Requirements

### Requirement: 登录
系统 SHALL 按原版的规则处理登录：UUID 用原版的离线算法从名字算出；人数已满时拒绝；同名玩家已在游戏里时先断开旧的，等它离开后再放新的进来。

名字的规则有意和原版不同，用户 2026-12-29 同意：原版只许可见的 ASCII 字符，这里 SHALL 许中文等各种文字。长度照原版，1 到 16 个字符，按 UTF-16 算。空白、控制符、看不见的字符和 `§` MUST 拒绝；原版许的 ASCII 符号 SHALL 照样许。命令里填玩家的地方和选择器的 `name=` SHALL 认不加引号的这种名字。

#### Scenario: 离线 UUID
- **WHEN** 名字是 `Notch`、`jeb_`
- **THEN** UUID 等于 `OfflinePlayer:` 加名字的 MD5 第 3 版 UUID，`Notch` 是 `b50ad385-829d-3141-a216-7e7d7539ba7f`

#### Scenario: 名字不合法
- **WHEN** 名字是空的、有 17 个字符，或者含空格、零宽字符、`§`
- **THEN** 服务端断开这条连接，没有玩家进入

#### Scenario: 中文名字
- **WHEN** 名字是 `小明`，另一次是 16 个汉字，再一次是 `@"'\/:*?<>|`
- **THEN** 都进得去，名字不变，UUID 由名字算

#### Scenario: 命令里的中文名字
- **WHEN** 小明在场，执行 `tag 小明 add seen`、`execute if entity @a[name=小明]`、`scoreboard players get 小明 kills`；名字加上双引号再执行前两条
- **THEN** 都选到小明；`tag ` 后面的补全里有小明

#### Scenario: 人满
- **WHEN** 上限是 1，已有一人在游戏里，另一人登录
- **THEN** 后来的收到 `multiplayer.disconnect.server_full`，先来的不受影响

#### Scenario: 同时抢最后一个位置
- **WHEN** 上限是 1，两人都已在配置阶段，先后完成配置
- **THEN** 只有一人进入游戏，另一人收到 `multiplayer.disconnect.server_full`

#### Scenario: 重名
- **WHEN** 同名玩家已在游戏里，又有人用这个名字登录
- **THEN** 旧连接收到 `multiplayer.disconnect.duplicate_login`；调用方先收到旧玩家离开，再收到新玩家进入

#### Scenario: 调用方拒绝
- **WHEN** 调用方的登录检查返回一个原因
- **THEN** 客户端收到这个原因

#### Scenario: 登录太慢
- **WHEN** 客户端连上后一直不发 `hello`，超过登录时限
- **THEN** 服务端以 `multiplayer.disconnect.slow_login` 断开
