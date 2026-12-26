# 每刻跑：数刻数，第 20 刻开始，之后每 8 刻放一块羊毛，放满就排下一步
scoreboard players add #t demo 1
execute if score #t demo matches 20 run function demo:start
execute if score #t demo matches 28.. if score #placed demo < #goal demo run function demo:step
# 羊毛放满以后每刻放粒子（截图时一定有）：石头的碎屑、大一倍的红色尘埃
execute if score #placed demo = #goal demo as @p at @s rotated ~ 0 positioned ^ ^ ^8 run particle block{block_state:"stone"} ~-3 ~3 ~-1 0.2 0.2 0.2 0 6
execute if score #placed demo = #goal demo as @p at @s rotated ~ 0 positioned ^ ^ ^8 run particle dust{color:[1,0,0],scale:2} ~3.5 ~3 ~-1 0.3 0.2 0.2 0 3
# 旁观的那张截图：猪站着不动，看着驮南瓜的羊
execute at @e[type=marker,tag=stand] as @e[type=pig,tag=watched] run tp @s ~ ~ ~ facing entity @e[type=sheep,tag=demo,limit=1] eyes
