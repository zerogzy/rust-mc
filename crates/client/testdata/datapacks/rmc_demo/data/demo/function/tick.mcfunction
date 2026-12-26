# 每刻跑：数刻数，第 20 刻开始，之后每 8 刻放一块羊毛，放满就排下一步
scoreboard players add #t demo 1
execute if score #t demo matches 20 run function demo:start
execute if score #t demo matches 28.. if score #placed demo < #goal demo run function demo:step
# 快截图时放粒子：石头的碎屑、大一倍的红色尘埃
execute if score #t demo matches 185.. as @p at @s rotated ~ 0 positioned ^ ^ ^8 run particle block{block_state:"stone"} ~-1.5 ~2 ~-1 0.2 0.2 0.2 0 6
execute if score #t demo matches 185.. as @p at @s rotated ~ 0 positioned ^ ^ ^8 run particle dust{color:[1,0,0],scale:2} ~0.5 ~2.5 ~-1 0.3 0.2 0.2 0 3
