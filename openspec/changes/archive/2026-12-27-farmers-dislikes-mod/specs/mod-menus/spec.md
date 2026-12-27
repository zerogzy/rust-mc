## ADDED Requirements

### Requirement: 界面里画动物和自己的字

模组的菜单界面 SHALL 能在背景和标题之后再画字（`extractLabels`），画的时候读得到对着的方块实体的物品和同步过来的数据；SHALL 能放一只跟着鼠标转的动物，按方块实体的数据决定画不画。

#### Scenario: 鸡笼界面

- **WHEN** 打开装着鸡的鸡笼，再打开空的鸡笼
- **THEN** 前一个画着一只鸡和它饱几分，后一个没有鸡
