# net-commands

## MODIFIED Requirements

### Requirement: 命令树发给客户端
玩家进来时服务端 SHALL 发 `ClientboundCommands`，里面只有他的权限能用的节点；权限变了 SHALL 重发。模组指令在内，和模组指令重名的原版命令不在内。

#### Scenario: 只有能用的
- **WHEN** 不允许作弊的单人世界，玩家进来
- **THEN** 收到的树里有 `help`、`me`，没有 `time`、`give`

#### Scenario: 打开作弊
- **WHEN** 单人世界改成允许作弊
- **THEN** 重发一次命令树，里面有 `time`、`give`；没有再改就不再发

#### Scenario: 重定向
- **WHEN** 看允许作弊时发的树
- **THEN** `execute run` 重定向到根，`execute as <targets>` 重定向到 `execute`；这棵树能编码，解码后和原来一样

#### Scenario: 参数类型
- **WHEN** 看树里 `time set` 的参数
- **THEN** 类型是 `minecraft:time`，属性是 4 个字节的最小值 0

#### Scenario: 专用服务器的权限
- **WHEN** 普通玩家进专用服务器，之后控制台执行 `op` 他，再 `deop` 他
- **THEN** 他先收到没有 `ban`、`give` 的树，再收到两样都有的，再收到都没有的
