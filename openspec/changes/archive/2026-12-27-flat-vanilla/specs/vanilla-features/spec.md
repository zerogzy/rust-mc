## MODIFIED Requirements

### Requirement: 别的预设不受影响

真实地球和厚平地的生成结果 SHALL 和这个变更之前逐方块相同，远景的树 SHALL 不变。

#### Scenario: 真实地球和超平坦

- **WHEN** 跑 `terrain_unchanged` 的哈希和厚平地的逐层核对
- **THEN** 和原来记的值相同
