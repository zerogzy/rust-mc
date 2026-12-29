## ADDED Requirements

### Requirement: 角色名的规则

`player_name_rule` 默认 SHALL 是 `game`：放行的名字和 `net-protocol`「登录」的规则一样，可以是中文。`player_name_length_min` 默认 SHALL 是 1。站长仍能选 `official`、`cjk`、`utf8`、`custom`，已经存着的设置不变。

#### Scenario: 默认能建中文名

- **WHEN** 新装的站点上建角色 `小明`，再建 `小 明`、`§c小明`
- **THEN** 第一个建成，后两个被拒绝

#### Scenario: 站长只许英文

- **WHEN** `player_name_rule` 设成 `official`，建角色 `小明`
- **THEN** 被拒绝
