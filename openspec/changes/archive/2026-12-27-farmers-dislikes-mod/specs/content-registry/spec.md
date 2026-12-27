## REMOVED Requirements

### Requirement: 项目自己的内容

**Reason**: 水瓶跟着农夫琐事2 搬进模组，不装时查不到。
**Migration**: 圆枝干的场景在「项目自己做的内容」，水瓶的在 `farmers-dislikes`「名字和数值」。

## ADDED Requirements

### Requirement: 项目自己做的内容

原版和模组里都没有、本项目自己做的内容 SHALL 用 `rustmc` 命名空间，旧名字 SHALL 登记成别名；为某个模组补的内容 SHALL 由那个模组登记，用它的命名空间。

#### Scenario: 圆枝干

- **WHEN** 查方块 `oak_branch`
- **THEN** 查到的 id 是 `rustmc:oak_branch`
