# 旁观（commands-entity-actions）：玩家附在猪身上，画面从猪的眼睛看；猪由 tick 每刻摆好、朝着羊
title @a clear
execute as @p at @s rotated ~ 0 positioned ^ ^ ^4 run summon marker ~-1 ~ ~ {Tags:["stand"]}
tag @e[type=pig,tag=seen] add watched
gamemode spectator @p
execute as @p run spectate @e[type=pig,tag=seen,limit=1]
# 鸡就在镜头前面，挡着看
kill @e[type=chicken,tag=demo]
