# creative-breaking Specification

## Purpose

创造模式直接挖掉的方块不掉东西，照原版 26.3 的 `ServerPlayerGameMode.destroyBlock`；原木、树枝、树叶也不例外（以前项目自己让它们照样掉）。

## Requirements

### Requirement: 创造模式挖原木、树叶不掉东西

创造模式直接挖掉的方块 MUST NOT 掉落物品，原木、树枝、树叶也一样（原版 `ServerPlayerGameMode.destroyBlock`）。

#### Scenario: 砍大树

- **WHEN** 创造模式的玩家挖掉一棵 2×2 大树最下面的四格
- **THEN** 这四格没有掉出原木和木棍
