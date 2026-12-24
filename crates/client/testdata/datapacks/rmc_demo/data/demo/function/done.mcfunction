# schedule 排的：在第一块上面放一只带标签的羊，用选择器数它，显示标题
execute as @p at @s rotated ~ 0 positioned ^ ^ ^8 run summon sheep ~-2 ~ ~ {Tags:["demo"]}
execute store result score #sheep demo if entity @e[type=sheep,tag=demo]
title @a subtitle [{"text":"羊毛 "},{"score":{"name":"#placed","objective":"demo"}},{"text":" 块，羊 "},{"score":{"name":"#sheep","objective":"demo"}},{"text":" 只"}]
title @a title {"text":"demo:done","color":"gold"}
tellraw @a {"text":"schedule 到点了","color":"green"}
