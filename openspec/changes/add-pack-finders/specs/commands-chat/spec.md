# Spec Delta

## MODIFIED Requirements

### Requirement: 数据包的启用和停用

世界 SHALL 记着启用的数据包（有次序，后面的盖掉前面的）和停用的数据包，随存档保存。找得到的包有 `vanilla`、`mod_data`（全部模组的数据）、世界 `datapacks` 目录里的 `file/<文件名>` 和模组加的包（`mod-resources`「模组往包的列表里加包」）。打开世界和 `/reload` 时，两个名单里都没有的新包 SHALL 自动启用、排在最上面；模组加的包写明放最下的 SHALL 排在最下面，来源写明不自动启用的（`PackSource.FEATURE`）SHALL 算停用。必选的包不在启用的里时 SHALL 按它的位置补上，停用了也一样。文件已经不在的、模组不再给的 SHALL 从启用的里去掉。停用的包里的函数、标签、数值提供器和结构 SHALL NOT 读。没有名单的旧存档 SHALL 当作全部启用。模组加的包坏了时，`reload` 和 `datapack list` SHALL 报 `command.failed` 和原因，名单和读进来的内容不变。

#### Scenario: 停用后函数没了

- **WHEN** 世界有包 `a`，里面有函数 `a:f`；执行 `datapack disable "file/a"`
- **THEN** `function a:f` 报没有这个函数

#### Scenario: 名单随存档

- **WHEN** 停用 `file/a` 后保存，再打开
- **THEN** `file/a` 还是停用的

#### Scenario: 新放进来的包

- **WHEN** 世界开着时往 `datapacks` 放一个新包，执行 `reload`
- **THEN** 它启用了，里面的函数能用

#### Scenario: 停用的包重读时不会自己启用

- **WHEN** 停用 `file/a`，执行 `reload`
- **THEN** 它还是停用的

#### Scenario: 停用的包里的结构

- **WHEN** 停用一个带结构的包，保存，重新打开世界
- **THEN** 新生成的地形里没有那种结构

#### Scenario: 模组加的包

- **WHEN** 模组加了能停用、放最上、来源是 `BUILT_IN` 的包 `p:a`，里面有函数 `p:f`；用一个有 `file/a` 的 `datapacks` 目录开新世界，执行 `function p:f` 和 `datapack list enabled`；再停用它，保存，再打开
- **THEN** 启用的依次是 `vanilla`、`mod_data`、`file/a`、`p:a`，函数能用，列表里它写成 `pack.nameAndSource(p:a, pack.source.builtin)`；再打开以后它是停用的，`function p:f` 报没有这个函数

#### Scenario: 放最下的包

- **WHEN** 模组加了能停用、放最下的包 `p:low`，和 `file/a` 里有同名的函数，各返回 1 和 2，开新世界；再停用 `p:low`，不写位置地启用它
- **THEN** 两次启用的第一个都是 `p:low`，函数返回 2

#### Scenario: 要自己开的包

- **WHEN** 模组加了能停用、来源是 `FEATURE` 的包 `p:opt`，开新世界，再执行 `datapack enable "p:opt"`
- **THEN** 开世界时它在能启用的里，不在启用的里；执行以后启用了，里面的函数能用

#### Scenario: 必选的包停不掉

- **WHEN** 模组加了必选、放最上的包 `p:must`，存档启用的依次是 `vanilla`、`mod_data`、`p:must`、`file/a`，打开它，执行 `datapack disable "p:must"`
- **THEN** 打开时次序不变；执行以后启用的依次是 `vanilla`、`mod_data`、`file/a`、`p:must`，`p:must` 里的函数能用

#### Scenario: 存档以后才装的模组

- **WHEN** 存档的名单是启用 `vanilla`、`mod_data`、`file/a`，停用 `file/b`；模组加了 `p:a`（放最上）和 `p:low`（放最下），打开这个存档
- **THEN** 启用的依次是 `p:low`、`vanilla`、`mod_data`、`file/a`、`p:a`，`file/b` 还是停用的

#### Scenario: 模组拿掉了

- **WHEN** 存档的启用名单里有 `p:a`，给它的模组没装，打开这个存档
- **THEN** 打得开，启用的里没有 `p:a`，别的次序不变，日志里有一条警告写着 `p:a`

#### Scenario: 重读时有坏包

- **WHEN** 打开世界时来源给好的 `p:a`，里面有函数 `p:f`，以后给的 `p:a` 里没有 `pack.mcmeta`；往 `datapacks` 放一个新包 `b`，依次执行 `reload`、`datapack list`、`function p:f`
- **THEN** 前两条都报 `command.failed`，下一行的原因里有 `rmc_test_p` 和 `p:a`，没有报 `commands.reload.success`；启用的名单和原来一样，没有 `file/b`；函数能用
