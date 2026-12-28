## ADDED Requirements

### Requirement: 界面里两叠东西碰到一起

模组物品 SHALL 能接管界面里的右键（`Item.overrideStackedOnOther`、`overrideOtherStackedOnMe`）：它在鼠标上点格子时，和它在格子里被点时。它说办完了，SHALL NOT 再照平常拿放。

#### Scenario: 鼠标上的袋子点格子

- **WHEN** 鼠标上拿着便当袋，右键放着面包的格子，再右键空格子；换成袋子在格子里、鼠标拿着苹果右键它
- **THEN** 面包先进了袋子，再到了空格子里；苹果进了袋子

### Requirement: 合成后剩下的

模组物品 SHALL 能定合成一次以后每一格剩什么（`CustomRecipe.getRemainingItems`）；没定的 SHALL 照平常留空桶这些。

#### Scenario: 拌凉菜的油壶

- **WHEN** 三根折耳根和一壶 5 份的特级辣椒油合成凉拌折耳根，拿走
- **THEN** 油壶还在合成格里，剩 3 份油，折耳根用掉了
