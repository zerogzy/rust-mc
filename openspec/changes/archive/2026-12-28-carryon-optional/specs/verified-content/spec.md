## MODIFIED Requirements

### Requirement: 清单的内容

仓库 SHALL 有 `compat/verified.json`，顶层是 `format`（整数，现在是 1）、`game`（`26.3`）和 `items`。每一项 SHALL 有 `kind`、`name`、`modrinth`（项目编号 `project`、版本编号 `version`，和只用来显示的版本文字 `number`）、`file`（文件名、字节数、`sha1`、`sha512`）、`install`、`support` 和 `test`；有 CurseForge 编号的另写 `curseforge`。`support` 是 `native` 的 SHALL 另写 `mod`：这个 jar 对应的移植版在游戏模组列表里的 id；别的项 SHALL NOT 写 `mod`。

#### Scenario: 每一项都写全

- **WHEN** 读 `compat/verified.json`
- **THEN** `kind` 是 `mod`、`datapack`、`resourcepack`、`shader` 之一，`support` 是 `native`、`bridge`、`data` 之一，`sha1` 是 40 位、`sha512` 是 128 位小写十六进制，`modrinth` 的三个字段都不是空的

#### Scenario: 移植版的模组 id

- **WHEN** 逐项看 `support` 和 `mod`
- **THEN** `native` 的都有 `mod`，它在游戏的模组列表里；除了 `carryon` 都是默认就装的，`carryon` 默认不装；`bridge`、`data` 的都没有 `mod`

#### Scenario: 不重复

- **WHEN** 读 `compat/verified.json`
- **THEN** 没有两项的 `sha512` 相同，也没有两项的 `modrinth.version` 相同
