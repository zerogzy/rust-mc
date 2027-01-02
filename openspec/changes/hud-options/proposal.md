# Proposal

## Why

视频设置缺少四项有实际画面效果的原版选项。玩家看不到攻击恢复进度和单人存档提示，暗处没有晕影，实体脚下也少了落地阴影。

## What Changes

- 补攻击指示器的关闭、准星和快捷栏三个位置选择，显示恢复进度和满足条件的满蓄力标记。
- 按相机亮度渐变晕影，一并控制世界边界警示层。按单人服务端实际保存状态显示和淡出本地化提示。
- 在可接收阴影的方块上画实体脚下的投影，随距离、光照、高度变化。四项设置可即时生效并保存。
- 移植 Horizon 833aa39ae 的 horizon-client-render/src/{hud_layout,hud_overlays,screen_effects}.rs 和 horizon-client/src/{shadows,game/interface/entity_shadows}.rs 中适用的计算，按 26.3 校正，沿用本项目图集、顶点和存档线程。只取代码。

## Capabilities

### New Capabilities

- `hud-options`：视频选项与对应的攻击提示、晕影、保存提示和实体落地阴影。

### Modified Capabilities

无。世界边界仍由既有协议同步，实体模型登记方式不变。

## Impact

客户端视频设置、预设、界面和实体绘制，单人存档线程与界面的进程内状态传递。不改专服协议、存档格式或攻击结算。
