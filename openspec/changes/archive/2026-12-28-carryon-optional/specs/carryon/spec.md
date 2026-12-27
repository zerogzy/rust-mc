## MODIFIED Requirements

### Requirement: Carry On 在模组列表里

游戏的模组列表 SHALL 有 `carryon`（Carry On 2.12.4，26.3 版的手工移植，搬运的逻辑和画法都在模组里），默认不装，写进 `--mods` 才装。它的语言文件从 `run/mods/` 里的 jar 读；jar 不在时 SHALL 照常启动。

#### Scenario: 列表里有 Carry On

- **WHEN** 查游戏的模组列表
- **THEN** 里面有 id 是 `carryon` 的模组

#### Scenario: 不放 jar 也能启动

- **WHEN** 模组目录是空的，带 `--mods carryon` 启动
- **THEN** 启动成功，日志里有一条同时含 `carryon` 和 `2.12.4` 的警告
