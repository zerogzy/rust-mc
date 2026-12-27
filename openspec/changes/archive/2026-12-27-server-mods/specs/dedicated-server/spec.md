## ADDED Requirements

### Requirement: 装模组 jar

服务器程序启动时 SHALL 装 `<目录>/mods` 里的模组 jar，挑哪些、怎么装、装不了怎么办和客户端一样。没有这个目录时 SHALL 当作没有 jar。Java 25 SHALL 照客户端的次序找，`run/java-home.txt` 和 `run/jre` 从 `<目录>` 算起。

#### Scenario: jar 里的方块两端都有
- **WHEN** 服务器的 `mods` 目录和客户端的模组目录里放着同一个没有移植版的 jar
- **THEN** 客户端进得去

#### Scenario: 服务器没有客户端的 jar
- **WHEN** 客户端装着一个有方块的 jar，服务器的 `mods` 目录里没有
- **THEN** 客户端进不去，断开的原因里有这个模组的 id
