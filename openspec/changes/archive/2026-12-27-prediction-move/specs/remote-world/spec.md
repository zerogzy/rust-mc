## MODIFIED Requirements

### Requirement: 自己走路
客户端 MUST 自己算自己的移动，每刻动过就报给服务器，没动也隔 20 刻报一次。报来的位置过得了检查（`player-movement`「服务端检查移动」）的，服务器 MUST 把他放在那里，按着地和落差算摔伤；过不了的留在原处，发传送拉回。服务器把他挪走时 MUST 发传送，在收到这次传送的回执之前 MUST NOT 采用他报的位置。报来的数不是数（NaN、朝向无穷大）时 MUST 断开他。

#### Scenario: 走了一段
- **WHEN** 客户端往前走一段再停下
- **THEN** 服务器那边他的位置和客户端的相差不到 0.001 格

#### Scenario: 被传送
- **WHEN** 服务器用 `tp` 把他传到别处
- **THEN** 客户端到了那里，之后两边的位置一致

#### Scenario: 传送以前报的不算
- **WHEN** 传送的回执还没到，先到了一个旧位置的上报
- **THEN** 服务器那边他还在传送到的地方

#### Scenario: 摔下来
- **WHEN** 生存模式的他从 10 格高的地方落地
- **THEN** 服务器那边他掉了 7 点血

#### Scenario: 位置不是数
- **WHEN** 报来的位置里有 NaN
- **THEN** 他被断开，原因是 `multiplayer.disconnect.invalid_player_movement`
