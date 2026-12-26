# schedule 排的：在第一块上面放一只带标签的羊，用选择器数它，显示标题
execute as @p at @s rotated ~ 0 positioned ^ ^ ^8 run summon sheep ~-2 ~ ~ {Tags:["demo"]}
execute store result score #sheep demo if entity @e[type=sheep,tag=demo]
title @a subtitle [{"text":"羊毛 "},{"score":{"name":"#placed","objective":"demo"}},{"text":" 块，羊 "},{"score":{"name":"#sheep","objective":"demo"}},{"text":" 只"}]
title @a title {"text":"demo:done","color":"gold"}
tellraw @a {"text":"schedule 到点了","color":"green"}
# 展示实体、掉落物、实体的 NBT（commands-entity-data）：羊毛后面一块缩小的石头、一行朝着镜头的字、三颗钻石
execute as @p at @s rotated ~ 0 positioned ^ ^ ^8 run summon block_display ~-3 ~1 ~ {block_state:"minecraft:stone",transformation:{translation:[0f,0f,0f],left_rotation:[0f,0f,0f,1f],scale:[0.5f,0.5f,0.5f],right_rotation:[0f,0f,0f,1f]},Tags:["demo"]}
execute as @p at @s rotated ~ 0 positioned ^ ^ ^8 run summon text_display ~2 ~2 ~ {text:{"text":"text_display","color":"aqua"},billboard:"center",Tags:["demo"]}
execute as @p at @s rotated ~ 0 positioned ^ ^ ^8 run summon item ~-1 ~1 ~ {Item:{id:"minecraft:diamond",count:3},PickupDelay:32767,Tags:["demo"]}
execute as @e[type=block_display,tag=demo] run data modify entity @s transformation.scale set value [0.75f,0.75f,0.75f]
execute store result score #things demo if entity @e[tag=demo,type=!sheep]
tellraw @a [{"text":"展示实体和掉落物 "},{"score":{"name":"#things","objective":"demo"}},{"text":" 个；石头放大到 "},{"nbt":"transformation.scale[0]","entity":"@e[type=block_display,tag=demo,limit=1]"}]
# 队伍、侧边栏、数字格式（commands-scoreboard）：标题金色，玩家在红队、带前缀，三行各一种格式
team add red {"text":"红队","color":"red"}
team modify red color red
team modify red prefix "[红] "
team join red @p
scoreboard objectives add board dummy [{"text":"记分板","color":"gold"}," ",{"text":"侧边栏","color":"aqua"}]
execute store result score @p board if entity @e[tag=demo]
scoreboard players set 羊毛 board 9
scoreboard players set 门票 board 3
scoreboard players set #hidden board 99
scoreboard players display name 羊毛 board {"text":"羊毛","color":"green"}
scoreboard players display numberformat 羊毛 board styled {color:"yellow"}
scoreboard players display numberformat 门票 board fixed {"text":"售完","color":"gray"}
scoreboard objectives setdisplay sidebar board
execute as @p run teammsg 只有红队看得到
# 战利品和物品命令（commands-items）：快捷栏第一格是命令写的带组件的剑，后三格是战利品表 demo:kit 掷出来的，修饰器再把第四格改成 16 个
item replace entity @p hotbar.0 with diamond_sword[item_name={"text":"演示剑","color":"gold"},lore=["item replace 写的"],damage=400]
loot replace entity @p hotbar.1 3 loot demo:kit
item modify entity @p hotbar.3 demo:sixteen
execute as @p at @s rotated ~ 0 positioned ^ ^ ^8 run loot spawn ~1 ~1.5 ~-1 loot demo:kit
execute as @p at @s rotated ~ 0 positioned ^ ^ ^8 run setblock ~5 ~ ~ chest[facing=north]{LootTable:"demo:kit",LootTableSeed:7L}
execute as @p at @s rotated ~ 0 positioned ^ ^ ^8 store result score 箱子里 board if items block ~5 ~ ~ container.* *
recipe give @p minecraft:stick
