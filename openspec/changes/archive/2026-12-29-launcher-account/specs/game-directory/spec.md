## REMOVED Requirements

### Requirement: 启动器交账号

**Reason**: 用户 2026-12-29 定：照原版，账号从命令行传，不经过文件。

**Migration**: 见 account-auth「启动器传来的账号」。v0.1.1 和更早的客户端仍然读 `account.json`。

## MODIFIED Requirements

### Requirement: 指定游戏目录

命令行 `--game-dir <目录>` SHALL 把游戏目录换成给的目录，目录不存在时建出来；相对路径按启动时的当前目录算。没有这个参数时游戏目录 SHALL 是仓库的 `run`。别的规格里写的 `run/…` 都指游戏目录里的同名位置。

#### Scenario: 各种文件都在游戏目录里

- **WHEN** 命令行带 `--game-dir <临时目录>`
- **THEN** 存档、存档备份、设置、服务器列表、光影预设、截图、调试文件、跑分报告、缓存、`mods`、`config`、`resourcepacks`、`shaderpacks` 的路径都在这个临时目录下，仓库的 `run` 下没有一处

#### Scenario: 不给参数

- **WHEN** 命令行没有 `--game-dir`
- **THEN** 游戏目录是仓库根目录下的 `run`，模组目录是 `run/mods`

#### Scenario: 目录还没有

- **WHEN** `--game-dir` 给的目录不存在
- **THEN** 启动后这个目录存在

#### Scenario: 相对路径

- **WHEN** 当前目录是 `<临时目录>`，命令行是 `--game-dir game`
- **THEN** 游戏目录是绝对路径 `<临时目录>/game`
