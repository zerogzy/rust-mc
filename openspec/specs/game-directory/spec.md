# game-directory Specification

## Purpose

客户端从哪个目录读写玩家的东西、从哪里找程序自带的数据，让启动器能把程序和游戏目录放在任意位置，并把登录好的账号交给客户端。

## Requirements

### Requirement: 指定游戏目录

命令行 `--game-dir <目录>` SHALL 把游戏目录换成给的目录，目录不存在时建出来；相对路径按启动时的当前目录算。没有这个参数时游戏目录 SHALL 是仓库的 `run`。别的规格里写的 `run/…` 都指游戏目录里的同名位置。

#### Scenario: 各种文件都在游戏目录里

- **WHEN** 命令行带 `--game-dir <临时目录>`
- **THEN** 存档、存档备份、设置、账号、服务器列表、光影预设、截图、调试文件、跑分报告、缓存、`mods`、`config`、`resourcepacks`、`shaderpacks` 的路径都在这个临时目录下，仓库的 `run` 下没有一处

#### Scenario: 不给参数

- **WHEN** 命令行没有 `--game-dir`
- **THEN** 游戏目录是仓库根目录下的 `run`，模组目录是 `run/mods`

#### Scenario: 目录还没有

- **WHEN** `--game-dir` 给的目录不存在
- **THEN** 启动后这个目录存在

#### Scenario: 相对路径

- **WHEN** 当前目录是 `<临时目录>`，命令行是 `--game-dir game`
- **THEN** 游戏目录是绝对路径 `<临时目录>/game`

### Requirement: 漏写目录

`--game-dir` 后面没有目录时 SHALL 启动失败，不悄悄用默认的目录。

#### Scenario: 参数在最后

- **WHEN** 命令行最后一个参数是 `--game-dir`，或者它后面跟的是另一个以 `--` 开头的参数
- **THEN** 解析返回错误，里面含有 `--game-dir`

### Requirement: 单独指定的目录优先

`--config <目录>` 和 `--game-dir` 一起给时，配置 SHALL 用 `--config` 的目录。

#### Scenario: 两个都给

- **WHEN** 命令行是 `--game-dir A --config B`
- **THEN** 配置目录是 `B`，模组目录是 `A/mods`

### Requirement: 程序自带的数据

exe 所在目录里 `shaders` 和 `rules` 两个目录都有时，着色器和规则 SHALL 从那里读；缺任何一个时，两样都 SHALL 从源码目录读。

#### Scenario: 打包后的程序

- **WHEN** exe 所在目录里有 `shaders` 和 `rules`
- **THEN** 着色器目录、规则目录都在 exe 所在目录里

#### Scenario: 开发时

- **WHEN** exe 所在目录里没有这两个目录，或者只有其中一个
- **THEN** 着色器目录、规则目录都在仓库根目录里

### Requirement: 兼容桥的 Java 跟着游戏目录

兼容桥 SHALL 从游戏目录的 `java-home.txt` 和 `jre` 找 Java，先后次序不变：`RMC_JAVA_HOME`、`java-home.txt`、`jre`、`JAVA_HOME`。

#### Scenario: 游戏目录里写了 Java

- **WHEN** 没有设 `RMC_JAVA_HOME`，游戏目录的 `java-home.txt` 写着目录 `J`
- **THEN** 找的第一个位置是 `J`，第二个是游戏目录里的 `jre`

### Requirement: 输出写进文件

命令行 `--log <文件>` SHALL 把标准输出和标准错误都写进这个文件，每次启动从头写，上级目录不存在时建出来；相对路径按启动时的当前目录算。没有这个参数时 SHALL 照旧写到标准输出和标准错误。`--log` 后面没有文件时 SHALL 启动失败。

#### Scenario: 写进文件

- **WHEN** 命令行带 `--log <临时目录>/logs/client.log`，`logs` 还不存在，程序往标准输出和标准错误各写一行
- **THEN** 两行都在这个文件里，编码是 UTF-8

#### Scenario: 再启动一次

- **WHEN** 同一个文件里有上一次启动写的内容
- **THEN** 文件里只有这一次写的

#### Scenario: 漏写文件

- **WHEN** 命令行最后一个参数是 `--log`，或者它后面跟的是另一个以 `--` 开头的参数
- **THEN** 解析返回错误，里面含有 `--log`

### Requirement: 启动器交账号

客户端启动时 SHALL 认启动器写在游戏目录里的 `account.json`。必须有的字段是 `server`、`serverName`、`username`、`accessToken`、`clientToken`、`skinDomains`（字符串数组）和 `profile`（`id`、`name`）；`skinKey`、`address`、`profile.textures`、`profile.signature` 可以没有。`profile.id` 带不带连字符都认。

#### Scenario: 只有必须的字段

- **WHEN** `account.json` 里只有必须的字段，`skinDomains` 是空数组，账号服务器认这个令牌
- **THEN** 启动后是已登录，角色名和 UUID 是文件里的，进服务器时用文件里的令牌登记

#### Scenario: 令牌换过

- **WHEN** 文件里的令牌已经过期、还能刷新
- **THEN** 客户端刷新后把新的 `accessToken` 写回 `account.json`，`clientToken` 不变，启动器下次能读到

#### Scenario: 没有账号

- **WHEN** 游戏目录里没有 `account.json`
- **THEN** 启动后是没登录，没有报错，单人游戏能进
