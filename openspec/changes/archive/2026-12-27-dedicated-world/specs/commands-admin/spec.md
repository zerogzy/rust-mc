# commands-admin

## MODIFIED Requirements

### Requirement: 控制台执行命令

专用服务器的控制台 SHALL 以 4 级执行命令，开头的 `/` 可有可无，输出用中文。要用到世界的命令 SHALL 作用在服务器开着的世界上。

#### Scenario: 开头的斜杠

- **WHEN** Alice 在线，控制台依次执行 `/list`、`list`
- **THEN** 两次的输出一样，里面有 1 和 Alice

#### Scenario: 用到世界的命令

- **WHEN** 控制台执行 `time set 1000`
- **THEN** 世界时间变成 1000，输出一行，里面有 1000

#### Scenario: 说给所有人的话

- **WHEN** Alice、Bob 在线，控制台执行 `say 你好`
- **THEN** 两人都收到一行，里面有 `你好`；日志里也有

#### Scenario: 写错了

- **WHEN** 控制台执行 `ban`
- **THEN** 输出一行报错，指出错在哪里
