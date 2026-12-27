## ADDED Requirements

### Requirement: 附件发给客户端

附件类型 SHALL 能登记怎么写、怎么读（`AttachmentType.Builder#sync`）。挂在生物身上的这种附件，写出来的和上次不一样时 SHALL 发给看得见这只生物的客户端，客户端的模组 SHALL 用同一个取值方法读到它；没登记的 MUST NOT 发。玩家、方块实体、世界上的附件现在不发。

#### Scenario: 客户端读得到

- **WHEN** 服务端给一头牛设两种附件，一种登记了发给客户端，值是 3，另一种没登记，值是 9
- **THEN** 客户端读第一种是 3，读第二种是默认值；服务端去掉第一种以后，客户端读到默认值
