# mod-sound-streams Specification

## Purpose

模组自己解出来的声音一段一段交给引擎，引擎按它在世界里的位置边收边放，先后顺序不乱，停下和走远时收掉；不用的时候没有开销。

## Requirements

### Requirement: 模组放自己的声音
模组 SHALL 能给引擎一段 mp3 或者一段段的样本让它放，带着声音类别、位置、音量和听得到多远；放着时 SHALL 能挪位置、改音量，能停。同一个编号的样本 SHALL 接着前一段放。

#### Scenario: 接着放、停
- **WHEN** 模组用同一个编号先后给两段样本，再停
- **THEN** 引擎依次收到两段和停止，次序不变
