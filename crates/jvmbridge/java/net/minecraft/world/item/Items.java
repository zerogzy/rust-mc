package net.minecraft.world.item;

import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import rmc.bridge.Ids;
import rmc.bridge.Native;

public class Items {
    /** 引擎的物品编号里没有空气，这里自己建。 */
    public static final Item AIR =
            new Item(new Item.Properties().setId(ResourceKey.create(Registries.ITEM, Identifier.withDefaultNamespace("air"))));
    public static final Item BOWL = Ids.item("minecraft:bowl");
    public static final Item BUCKET = Ids.item("minecraft:bucket");
    public static final Item COBBLESTONE = Ids.item("minecraft:cobblestone");
    public static final Item COD = Ids.item("minecraft:cod");
    public static final Item SALMON = Ids.item("minecraft:salmon");
    public static final Item WHEAT = Ids.item("minecraft:wheat");
    public static final Item DIAMOND = Ids.item("minecraft:diamond");
    public static final Item GOLD_INGOT = Ids.item("minecraft:gold_ingot");
    public static final Item STICK = Ids.item("minecraft:stick");
    public static final Item GLASS_BOTTLE = Ids.item("minecraft:glass_bottle");
    /** 引擎里没有药水：建一个不在引擎里的，拿它比较（is）得到否，和手里没有药水一样。 */
    public static final Item POTION = Native.itemByName("minecraft:potion") >= 0
            ? Ids.item("minecraft:potion")
            : new Item(new Item.Properties().stacksTo(1).setId(ResourceKey.create(Registries.ITEM, Identifier.withDefaultNamespace("potion"))));
    public static final Item REDSTONE_TORCH = Ids.item("minecraft:redstone_torch");
    public static final Item SHEARS = Ids.item("minecraft:shears");
    public static final Item WATER_BUCKET = Ids.item("minecraft:water_bucket");
    public static final Item LAVA_BUCKET = Ids.item("minecraft:lava_bucket");
}
