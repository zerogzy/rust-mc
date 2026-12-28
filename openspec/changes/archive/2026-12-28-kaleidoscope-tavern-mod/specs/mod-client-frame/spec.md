## ADDED Requirements

### Requirement: 画染色的模型和按光照的字

模组往世界里画东西时，`standalone_tinted` SHALL 照给的两个颜色给模型里 `tintindex` 0、1 的面染色，别的面不变；`text_lit` SHALL 照给的光照画字，`text` SHALL 等于满亮度的 `text_lit`。方块实体的画法里 SHALL 也画得出字。

#### Scenario: 方块实体上的字

- **WHEN** 一种方块实体的画法里用 `text_lit` 画一行字，光照给一半
- **THEN** 屏幕上那一格有这行字，比 `text` 画的暗
