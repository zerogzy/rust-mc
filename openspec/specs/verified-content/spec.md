# verified-content Specification

## Purpose

列出 rust-mc 验证过兼容的模组、数据包、资源包和光影包的确切文件，给启动器过滤下载用；清单里的每一项都有测试真的加载过那个文件。

## Requirements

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

### Requirement: 装到哪

`install` SHALL 写明 `dir` 和 `name`。`dir` 是 `mods`、`resourcepacks`、`shaderpacks`（在游戏目录里）或 `datapacks`（在某个世界的存档目录里）；`name` 是装好后的文件名，后缀 SHALL 是客户端在那个目录里会读的。

#### Scenario: 数据包的后缀

- **WHEN** 看清单里 `kind` 是 `datapack` 的项
- **THEN** `dir` 是 `datapacks`，`name` 以 `.zip` 结尾；原文件是 `.jar` 的也一样，内容不变

#### Scenario: 装好以后客户端读得到

- **WHEN** 把清单里的每个数据包按 `name` 放进临时世界的 `datapacks`，再列这个世界的数据包
- **THEN** 每一个都在列表里，而且是启用的

### Requirement: 有测试才进清单

每一项的 `test` SHALL 写出加载这个确切文件的测试：源文件和测试函数名。没有测试加载过的文件 SHALL NOT 进清单。

#### Scenario: 测试找得到

- **WHEN** 逐项按 `test` 去仓库里找
- **THEN** 源文件存在，里面有这个名字的测试函数

#### Scenario: 测试归本机跑

- **WHEN** 逐项看 `test` 指的测试
- **THEN** 它在 `tools/ci/test.ps1` 的本机清单里

### Requirement: 文件对得上

本机测试 SHALL 逐项核对清单里的字节数和两个哈希，与测试加载的那个文件一致。文件不在时 SHALL 失败，并写明缺哪个文件、找过哪里。

#### Scenario: 哈希一致

- **WHEN** 本机有清单里的全部文件，跑核对测试
- **THEN** 每一项的字节数、`sha1`、`sha512` 都和文件一致

#### Scenario: 缺文件

- **WHEN** 核对的目录里没有某一项的文件
- **THEN** 核对返回错误，里面含有这个文件名和找过的目录
