## MODIFIED Requirements

### Requirement: 挑自带的模组

服务器程序 SHALL 认 `--mods <id,id,…>`，写在目录后面，意思和客户端的一样：只装列出来的这些自带模组。不写时 SHALL 照 `<目录>/mods` 里的 jar 和开关文件装，认法和客户端一样（`mod-loading`「模组目录决定装哪些」）。一个 id 都没有、或者有不认识的 id 时 MUST NOT 启动，写明原因。

#### Scenario: 装上默认不装的
- **WHEN** 带着 `--mods betteranimalsplus` 启动，再不带它启动一次，两次都在控制台查驯鹿
- **THEN** 带着的那次认识驯鹿，另一次不认识

#### Scenario: 按目录装
- **WHEN** `<目录>/mods` 里放 modId 是 `betteranimalsplus` 的 jar 启动一次，换成 `betteranimalsplus.rmcmod` 再启动一次，都不带 `--mods`
- **THEN** 两次都认识驯鹿

#### Scenario: 写错了
- **WHEN** `--mods` 后面是不存在的 id，或者什么都没有
- **THEN** 程序退出，退出码不是 0，写明是哪里不对
