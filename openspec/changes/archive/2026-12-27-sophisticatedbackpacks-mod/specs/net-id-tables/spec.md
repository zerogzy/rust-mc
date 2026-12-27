## REMOVED Requirements

### Requirement: 装着东西的物品带着内容

**Reason**: 其中精妙背包的颜色和外观那部分随模组搬走，引擎的物品编码不再认识它。

**Migration**: 其余的在「装着东西的物品带上里面的」；背包的颜色走物品组件，外观由模组自己发，见 `sophisticatedbackpacks`「联机时也能用」的「样子发给别人」。

## ADDED Requirements

### Requirement: 装着东西的物品带上里面的

内容存在世界里的物品（潜影盒、饭盒、菜谱这类）SHALL 把里面的物品一起发，里面的物品又装着东西时 SHALL 也带上，客户端 SHALL 用收到的内容显示。一个物品堆最多带 64 份内容。

#### Scenario: 潜影盒的提示框
- **WHEN** 客户端收到一个装着 3 种东西的潜影盒
- **THEN** 不读服务端的世界，客户端能列出这 3 种东西和数量

#### Scenario: 盒子里的盒子
- **WHEN** 板条箱里放着一个装了东西的工具箱，写成包再读
- **THEN** 两份内容都在，各出现一次

#### Scenario: 内容太多
- **WHEN** 收到带着 65 份内容的物品
- **THEN** 当坏包处理
