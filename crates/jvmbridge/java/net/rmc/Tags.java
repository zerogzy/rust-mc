package net.rmc;

import net.minecraft.core.registries.Registries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.tags.TagKey;
import rmc.bridge.Native;

/** 标签都在引擎里，每次现问。 */
public final class Tags {
    private Tags() {}

    public static boolean has(ResourceKey<?> thing, TagKey<?> tag) {
        String name = thing.identifier().toString();
        if (!thing.registry().equals(tag.registry().identifier())) {
            return false;
        }
        if (tag.registry() == Registries.BLOCK) {
            int block = Native.blockByName(name);
            return block >= 0 && Native.blockTag(block, tag.location().toString());
        }
        if (tag.registry() == Registries.ITEM) {
            int item = Native.itemByName(name);
            return item >= 0 && Native.itemTag(item, tag.location().toString());
        }
        if (tag.registry() == Registries.FLUID) {
            return fluid(name, tag.location().toString());
        }
        Todo.once("标签 " + tag);
        return false;
    }

    /** 流体标签引擎里没有，照 26.3 自带的数据：water、lava 各管源和流动的两种。 */
    private static boolean fluid(String name, String tag) {
        return switch (tag) {
            case "minecraft:water" -> name.equals("minecraft:water") || name.equals("minecraft:flowing_water");
            case "minecraft:lava" -> name.equals("minecraft:lava") || name.equals("minecraft:flowing_lava");
            default -> false;
        };
    }
}
