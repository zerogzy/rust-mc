package net.rmc;

import net.minecraft.resources.ResourceKey;
import net.minecraft.world.item.DyeColor;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.properties.BlockSetType;
import net.minecraft.world.level.block.state.properties.WoodType;

/** 原版方块的壳没有构造参数，木头种类、颜色从 id 里推。 */
public final class ShellTypes {
    private ShellTypes() {}

    /** oak_door 是 oak，waxed_exposed_copper_trapdoor 是 copper；认不出的当橡木。 */
    public static BlockSetType setType(ResourceKey<Block> id) {
        String path = id.identifier().getPath();
        if (path.contains("copper")) {
            return BlockSetType.COPPER;
        }
        String name = path.replaceFirst("_(trap)?door$", "");
        return BlockSetType.values().filter(type -> type.name().equals(name)).findFirst().orElse(BlockSetType.OAK);
    }

    public static WoodType woodType(ResourceKey<Block> id) {
        String name = id.identifier().getPath().replaceFirst("_fence_gate$", "");
        return WoodType.values().filter(type -> type.name().equals(name)).findFirst().orElse(WoodType.OAK);
    }

    /** light_blue_stained_glass 是浅蓝，不能先认成 blue。 */
    public static DyeColor color(ResourceKey<Block> id) {
        String path = id.identifier().getPath();
        for (DyeColor color : DyeColor.values()) {
            if (path.startsWith(color.getName() + "_")) {
                return color;
            }
        }
        return DyeColor.WHITE;
    }
}
