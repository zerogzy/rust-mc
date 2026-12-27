# mod-geo-models Specification

## Purpose

模组登记和画 GeckoLib 格式模型的接口：模型、动画、贴图放在模组自己的资源里，骨头怎么摆由模组算，引擎只管画。

## Requirements

### Requirement: 模组能画 GeckoLib 模型

模组 SHALL 能登记自己资源里的 GeckoLib 模型、动画和贴图，读到骨头和动画，按自己算的骨头变换画出来，藏掉的骨头 MUST 不画。模型读不了时 SHALL 写一条说出模组和文件的错误，画的时候 MUST NOT 崩溃。

#### Scenario: 摆一根骨头

- **WHEN** 测试模组登记两根骨头的模型，把第二根挪开、第一根藏掉再画
- **THEN** 只画第二根，位置是模组给的

#### Scenario: 文件坏了

- **WHEN** 登记的模型文件不是合法的 JSON
- **THEN** 错误里有模组 id 和文件名，其余照常画
