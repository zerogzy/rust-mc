# Design

## Context

现有客户端有攻击计时、物品属性、世界边界和实体插值，单人默认在独立线程保存。原版对照为 26.3 net/minecraft/client 下 Options.java、gui/screens/options/VideoSettingsScreen.java、gui/Hud.java、renderer/entity/EntityRenderer.java 及 world/entity/player/Player.java。Horizon 以下路径均在 833aa39ae 的 crates 下，代码移植处标注来源，不带它的资源。

## Goals / Non-Goals

补齐四项视频设置及实际绘制，不改变攻击、边界判定、存盘频率、存档格式、网络协议或光影包的太阳阴影算法。

## Decisions

1. 从 horizon-client-render/src/settings.rs 对照默认值，沿用项目现有配置与预设序列化；移植 hud_layout.rs 的准星、快捷栏裁切和满蓄力判定及 horizon-client/src/game/interface/hud.rs 的输入选择。26.3 还要检查活体、存活和有效攻击距离。读取已有计时，避免另起计时器。
2. 移植 horizon-client-render/src/screen_effects.rs 的 tick_vignette 和 hud_overlays.rs 的 vignette、SavingIndicator。每刻用眼部亮度逼近目标，相机边界警告和暗角共用一层。自动保存读取当前单人实例保存状态，独立线程用进程内标志，同线程复用实际保存入口。Horizon 的 game/world/saving.rs 使用另一套文件队列，不能直接替代现有存盘过程。专服无此提示。对照 26.3 Hud.tickAutosaveIndicator、extractSavingIndicator 和 MinecraftServer.isCurrentlySaving。
3. 移植 horizon-client/src/shadows.rs 的投影范围、强度和逐格裁切及 game/interface/entity_shadows.rs 的投影对象选择，接本项目可见实体、碰撞形状、光照和透明顶点通道。以 26.3 EntityRenderer.extractShadow、extractShadowPiece 和各实体渲染器为准。使用本机原版贴图，避免新建逐帧资源。
4. 复用客户端脚本和单人分线程、回环专服场景。测试固定计时与光照输入，再用真实攻击、存盘和实体移动逐帧验收。对照同源 release、同预设七轮，记录启动、进世界、平均和 p99 帧时间，不另设性能目标。

## Risks / Trade-offs

- 短存盘可能在两次采样间结束。按 26.3 的实时状态采样，不额外假造专服通知。
- 投影逐格检查有开销。先过滤关闭、隐身、距离与半径，再读可见范围方块，避免每格分配。注意图集边缘、透明顺序和深度冲突。
