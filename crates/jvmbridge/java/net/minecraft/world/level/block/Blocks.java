package net.minecraft.world.level.block;

import net.rmc.AbsentBlocks;
import rmc.bridge.Ids;
import rmc.bridge.Native;

/** 引擎里原版方块的壳。只列了模组和桥自己用到的，少了哪个链接检查会报。 */
public class Blocks {
    public static final Block AIR = block("air");
    public static final Block WATER = block("water");
    public static final Block LAVA = block("lava");
    public static final Block BARRIER = block("barrier");

    public static final Block STONE = block("stone");
    public static final Block GRANITE = block("granite");
    public static final Block DIORITE = block("diorite");
    public static final Block ANDESITE = block("andesite");
    public static final Block DEEPSLATE = block("deepslate");
    public static final Block COBBLED_DEEPSLATE = block("cobbled_deepslate");
    public static final Block DEEPSLATE_BRICKS = block("deepslate_bricks");
    public static final Block DEEPSLATE_TILES = block("deepslate_tiles");
    public static final Block COBBLESTONE = block("cobblestone");
    public static final Block MOSSY_COBBLESTONE = block("mossy_cobblestone");
    public static final Block STONE_BRICKS = block("stone_bricks");
    public static final Block MOSSY_STONE_BRICKS = block("mossy_stone_bricks");
    public static final Block BRICKS = block("bricks");
    public static final Block MUD_BRICKS = block("mud_bricks");
    public static final Block BLACKSTONE = block("blackstone");
    public static final Block NETHER_BRICKS = block("nether_bricks");
    public static final Block RED_NETHER_BRICKS = block("red_nether_bricks");
    public static final Block END_STONE_BRICKS = block("end_stone_bricks");
    public static final Block PRISMARINE = block("prismarine");
    public static final Block PRISMARINE_BRICKS = block("prismarine_bricks");
    public static final Block DARK_PRISMARINE = block("dark_prismarine");
    public static final Block QUARTZ_BLOCK = block("quartz_block");
    public static final Block SANDSTONE = block("sandstone");
    public static final Block RED_SANDSTONE = block("red_sandstone");
    public static final Block TERRACOTTA = block("terracotta");

    public static final Block GRASS_BLOCK = block("grass_block");
    public static final Block DIRT = block("dirt");
    public static final Block GRAVEL = block("gravel");
    public static final Block SAND = block("sand");
    public static final Block RED_SAND = block("red_sand");
    public static final Block HAY_BLOCK = block("hay_block");
    public static final Block GLASS = block("glass");
    public static final Block IRON_BLOCK = block("iron_block");
    public static final Block GOLD_BLOCK = block("gold_block");
    public static final Block DIAMOND_BLOCK = block("diamond_block");
    public static final Block EMERALD_BLOCK = block("emerald_block");
    public static final Block REDSTONE_BLOCK = block("redstone_block");
    public static final Block IRON_BARS = block("iron_bars");
    public static final Block IRON_DOOR = block("iron_door");
    public static final Block IRON_TRAPDOOR = block("iron_trapdoor");
    public static final Block CARVED_PUMPKIN = block("carved_pumpkin");
    public static final Block JACK_O_LANTERN = block("jack_o_lantern");
    public static final Block MELON = block("melon");
    public static final Block PUMPKIN = block("pumpkin");
    public static final ColorCollection<Block> WOOL = ColorCollection.VALUES.map(color -> block(color.getName() + "_wool"));

    public static final Block OAK_PLANKS = block("oak_planks");
    public static final Block SPRUCE_PLANKS = block("spruce_planks");
    public static final Block BIRCH_PLANKS = block("birch_planks");
    public static final Block JUNGLE_PLANKS = block("jungle_planks");
    public static final Block ACACIA_PLANKS = block("acacia_planks");
    public static final Block CHERRY_PLANKS = block("cherry_planks");
    public static final Block DARK_OAK_PLANKS = block("dark_oak_planks");
    public static final Block PALE_OAK_PLANKS = block("pale_oak_planks");
    public static final Block POPLAR_PLANKS = block("poplar_planks");
    public static final Block MANGROVE_PLANKS = block("mangrove_planks");
    public static final Block BAMBOO_PLANKS = block("bamboo_planks");
    public static final Block BAMBOO_MOSAIC = block("bamboo_mosaic");
    public static final Block CRIMSON_PLANKS = block("crimson_planks");
    public static final Block WARPED_PLANKS = block("warped_planks");

    public static final Block OAK_DOOR = block("oak_door");
    public static final Block SPRUCE_DOOR = block("spruce_door");
    public static final Block BIRCH_DOOR = block("birch_door");
    public static final Block JUNGLE_DOOR = block("jungle_door");
    public static final Block ACACIA_DOOR = block("acacia_door");
    public static final Block CHERRY_DOOR = block("cherry_door");
    public static final Block DARK_OAK_DOOR = block("dark_oak_door");
    public static final Block PALE_OAK_DOOR = block("pale_oak_door");
    public static final Block POPLAR_DOOR = block("poplar_door");
    public static final Block MANGROVE_DOOR = block("mangrove_door");
    public static final Block BAMBOO_DOOR = block("bamboo_door");
    public static final Block CRIMSON_DOOR = block("crimson_door");
    public static final Block WARPED_DOOR = block("warped_door");

    public static final Block OAK_TRAPDOOR = block("oak_trapdoor");
    public static final Block SPRUCE_TRAPDOOR = block("spruce_trapdoor");
    public static final Block BIRCH_TRAPDOOR = block("birch_trapdoor");
    public static final Block JUNGLE_TRAPDOOR = block("jungle_trapdoor");
    public static final Block ACACIA_TRAPDOOR = block("acacia_trapdoor");
    public static final Block CHERRY_TRAPDOOR = block("cherry_trapdoor");
    public static final Block DARK_OAK_TRAPDOOR = block("dark_oak_trapdoor");
    public static final Block PALE_OAK_TRAPDOOR = block("pale_oak_trapdoor");
    public static final Block POPLAR_TRAPDOOR = block("poplar_trapdoor");
    public static final Block MANGROVE_TRAPDOOR = block("mangrove_trapdoor");
    public static final Block BAMBOO_TRAPDOOR = block("bamboo_trapdoor");
    public static final Block CRIMSON_TRAPDOOR = block("crimson_trapdoor");
    public static final Block WARPED_TRAPDOOR = block("warped_trapdoor");

    public static final Block OAK_LEAVES = block("oak_leaves");
    public static final Block SPRUCE_LEAVES = block("spruce_leaves");
    public static final Block BIRCH_LEAVES = block("birch_leaves");
    public static final Block JUNGLE_LEAVES = block("jungle_leaves");
    public static final Block ACACIA_LEAVES = block("acacia_leaves");
    public static final Block CHERRY_LEAVES = block("cherry_leaves");
    public static final Block DARK_OAK_LEAVES = block("dark_oak_leaves");
    public static final Block PALE_OAK_LEAVES = block("pale_oak_leaves");
    public static final Block RED_POPLAR_LEAVES = block("red_poplar_leaves");
    public static final Block ORANGE_POPLAR_LEAVES = block("orange_poplar_leaves");
    public static final Block YELLOW_POPLAR_LEAVES = block("yellow_poplar_leaves");
    public static final Block MANGROVE_LEAVES = block("mangrove_leaves");
    public static final Block AZALEA_LEAVES = block("azalea_leaves");
    public static final Block FLOWERING_AZALEA_LEAVES = block("flowering_azalea_leaves");

    private static Block block(String name) {
        String id = "minecraft:" + name;
        return Native.blockByName(id) < 0 ? AbsentBlocks.make(name) : Ids.block(id);
    }
}
