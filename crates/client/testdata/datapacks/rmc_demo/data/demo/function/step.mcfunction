# 每 8 刻一次：刻数存进存储，除以 8 的余数是 0 才放
scoreboard players operation #phase demo = #t demo
scoreboard players set #8 demo 8
scoreboard players operation #phase demo %= #8 demo
execute unless score #phase demo matches 0 run return 0
execute store result storage demo:row now.x int 1 run scoreboard players get #placed demo
data modify storage demo:row now.color set from storage demo:row colors[0]
data remove storage demo:row colors[0]
execute as @p at @s rotated ~ 0 positioned ^ ^ ^8 run function demo:put with storage demo:row now
scoreboard players add #placed demo 1
execute if score #placed demo = #goal demo run schedule function demo:done 20t
