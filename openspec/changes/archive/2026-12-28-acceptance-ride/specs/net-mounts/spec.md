## ADDED Requirements

### Requirement: 坐骑跟着骑手走

玩家骑着生物离开世界时，那只生物 MUST 一起从世界里拿走，存进他的玩家文件；他再进来时 MUST 放回来，并让他骑在上面（26.3 `PlayerList.remove`、`ServerPlayer.saveParentVehicle`、`loadAndSpawnParentVehicle`）。有人骑着的生物 MUST NOT 写进世界存档，只写进骑手的文件。单人世界一样。

#### Scenario: 骑着断线再进来
- **WHEN** 骑着驯鹿的人断线，过一会儿重新进来
- **THEN** 断线后别人看到人和驯鹿都没了；重进时他骑着驯鹿，在断线时的地方，血量不变

#### Scenario: 骑着时保存，再从存档打开
- **WHEN** 有人骑着驯鹿时世界保存了一次，没有正常关闭，再从存档打开，他进来
- **THEN** 世界里只有一只驯鹿，他骑在上面

#### Scenario: 没骑着的不动
- **WHEN** 一个人从驯鹿上下来以后离开
- **THEN** 驯鹿留在世界里，他重进时不在它背上
