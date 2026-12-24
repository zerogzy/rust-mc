# 载入时跑一次：记分项和要用的数
scoreboard objectives add demo dummy
scoreboard players set #t demo 0
scoreboard players set #placed demo 0
scoreboard players set #goal demo 5
data modify storage demo:row colors set value ["red","orange","yellow","lime","light_blue"]
