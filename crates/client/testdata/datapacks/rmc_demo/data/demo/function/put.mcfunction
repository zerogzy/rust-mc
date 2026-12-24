# 宏：x 是第几块，color 是颜色
$setblock ~$(x) ~ ~ $(color)_wool
$tellraw @a [{"text":"第 $(x) 块："},{"text":"$(color)"}]
