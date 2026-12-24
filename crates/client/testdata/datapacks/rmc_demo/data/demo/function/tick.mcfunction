# 每刻跑：数刻数，第 20 刻开始，之后每 8 刻放一块羊毛，放满就排下一步
scoreboard players add #t demo 1
execute if score #t demo matches 20 run function demo:start
execute if score #t demo matches 28.. if score #placed demo < #goal demo run function demo:step
