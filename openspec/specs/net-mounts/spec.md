# net-mounts Specification

## Purpose

TBD - created by archiving change net-mounts. Update Purpose after archive.

## Requirements

### Requirement: 看得见谁骑着谁
服务端 MUST 把每只生物背上坐着哪些玩家告诉看得见它的客户端，变了就再发。客户端 MUST 把骑手画在坐骑背上，两者在每一帧都不错开。坐骑或骑手后来才出现在客户端的，出现以后 MUST 也对得上。

#### Scenario: 别人骑着走
- **WHEN** 乙骑着驯鹿走了 40 刻
- **THEN** 甲那边每一刻乙都在驯鹿背上，相差不到 0.001 格

#### Scenario: 别人下来
- **WHEN** 乙从驯鹿上下来走开
- **THEN** 甲那边乙不再跟着驯鹿

#### Scenario: 后来才进来
- **WHEN** 乙已经骑着，甲这时才进服务器
- **THEN** 甲看见乙在坐骑背上

### Requirement: 自己骑的坐骑在客户端算
联机玩家驾驶坐骑时，坐骑的移动 MUST 由他的客户端算，按键当刻就动，不等服务器。服务端 MUST 采用检查通过的位置。拿不了主意的坐骑（没拿钓竿的猪）仍由服务端走。

#### Scenario: 按下就动
- **WHEN** 骑着驯鹿的人按住前进，服务器还没有回应
- **THEN** 这一刻客户端的驯鹿已经往前走了，人还在它背上

#### Scenario: 走一段两边一样
- **WHEN** 骑着驯鹿前进、转弯、起跳 100 刻
- **THEN** 每一刻走完，服务端的驯鹿和客户端的位置相同，一次也没有拉回

#### Scenario: 按潜行下来
- **WHEN** 骑着的人按潜行
- **THEN** 两边都下来了，人在坐骑旁边，之后走路不被拉回

### Requirement: 服务端检查坐骑的移动
坐骑一刻里走得太快或者穿过方块的，服务端 MUST 不采用，并把它拉回原处；晚到的旧包、拉回之前发的 MUST NOT 算数。位置不是有限的数时 MUST 断开他。没骑着的人报坐骑的位置 MUST NOT 有任何作用。

#### Scenario: 坐骑穿墙
- **WHEN** 骑手报坐骑到了一堵墙的另一边
- **THEN** 坐骑留在墙这边，客户端收到拉回

#### Scenario: 坐骑走得太快
- **WHEN** 一步报到 20 格以外
- **THEN** 坐骑留在原处，客户端收到拉回

#### Scenario: 没骑着却报
- **WHEN** 没骑东西的人报坐骑的位置
- **THEN** 没有生物被挪动，他自己也没有被挪动
