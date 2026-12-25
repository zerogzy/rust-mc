package net.minecraft.tags;

import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.level.block.Block;

public final class BlockTags {
    public static final TagKey<Block> PLANKS = create("planks");
    public static final TagKey<Block> LOGS = create("logs");
    public static final TagKey<Block> LEAVES = create("leaves");
    public static final TagKey<Block> WOOL = create("wool");
    public static final TagKey<Block> DOORS = create("doors");
    public static final TagKey<Block> WOODEN_DOORS = create("wooden_doors");
    public static final TagKey<Block> TRAPDOORS = create("trapdoors");
    public static final TagKey<Block> WOODEN_TRAPDOORS = create("wooden_trapdoors");
    public static final TagKey<Block> STAIRS = create("stairs");
    public static final TagKey<Block> SLABS = create("slabs");
    public static final TagKey<Block> WALLS = create("walls");
    public static final TagKey<Block> FENCES = create("fences");
    public static final TagKey<Block> WOODEN_FENCES = create("wooden_fences");
    public static final TagKey<Block> BARS = create("bars");
    public static final TagKey<Block> FENCE_GATES = create("fence_gates");
    public static final TagKey<Block> FLOWER_POTS = create("flower_pots");
    public static final TagKey<Block> SHULKER_BOXES = create("shulker_boxes");
    public static final TagKey<Block> UNSTABLE_BOTTOM_CENTER = create("unstable_bottom_center");
    public static final TagKey<Block> CAUSES_SUFFOCATION = create("causes_suffocation");
    public static final TagKey<Block> ENCHANTMENT_POWER_PROVIDER = create("enchantment_power_provider");

    private BlockTags() {}

    private static TagKey<Block> create(String name) {
        return TagKey.create(Registries.BLOCK, Identifier.withDefaultNamespace(name));
    }
}
