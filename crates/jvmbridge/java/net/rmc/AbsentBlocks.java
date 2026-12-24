package net.rmc;

import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.DoorBlock;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.TrapDoorBlock;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.properties.BlockSetType;
import net.minecraft.world.level.material.MapColor;
import net.minecraft.world.level.material.PushReaction;

/**
 * 引擎里没有的原版方块（下界那一批、屏障）。模组拿它们抄属性，所以照 26.3 Blocks.java 的属性建一个，
 * 不在引擎里：世界里不会有它，也放不下去。
 */
public final class AbsentBlocks {
    private AbsentBlocks() {}

    public static Block make(String name) {
        return switch (name) {
            case "barrier" -> {
                BlockBehaviour.Properties p = props(name, MapColor.NONE, "harp").strength(-1.0F, 3600000.8F).noOcclusion();
                yield new Block(p.pushReaction(PushReaction.IMMOVEABLE));
            }
            case "blackstone" -> new Block(props(name, MapColor.COLOR_BLACK, "basedrum").requiresCorrectToolForDrops().strength(1.5F, 6.0F));
            case "nether_bricks", "red_nether_bricks" ->
                    new Block(props(name, MapColor.NETHER, "basedrum").requiresCorrectToolForDrops().strength(2.0F, 6.0F).sound(netherBricks()));
            case "quartz_block" -> new Block(props(name, MapColor.QUARTZ, "basedrum").requiresCorrectToolForDrops().strength(0.8F));
            case "crimson_planks" -> planks(name, MapColor.CRIMSON_STEM);
            case "warped_planks" -> planks(name, MapColor.WARPED_STEM);
            case "crimson_door" -> new DoorBlock(BlockSetType.CRIMSON, door(name, MapColor.CRIMSON_STEM).pushReaction(PushReaction.POPPED));
            case "warped_door" -> new DoorBlock(BlockSetType.WARPED, door(name, MapColor.WARPED_STEM).pushReaction(PushReaction.POPPED));
            case "crimson_trapdoor" -> new TrapDoorBlock(BlockSetType.CRIMSON, door(name, MapColor.CRIMSON_STEM));
            case "warped_trapdoor" -> new TrapDoorBlock(BlockSetType.WARPED, door(name, MapColor.WARPED_STEM));
            default -> throw new IllegalArgumentException("引擎里没有方块 minecraft:" + name);
        };
    }

    private static BlockBehaviour.Properties props(String name, MapColor color, String instrument) {
        BlockBehaviour.Properties p = BlockBehaviour.Properties.of()
                .mapColor(color)
                .setId(ResourceKey.create(Registries.BLOCK, Identifier.withDefaultNamespace(name)));
        p.instrument = instrument;
        return p;
    }

    private static Block planks(String name, MapColor color) {
        return new Block(props(name, color, "bass").strength(2.0F, 3.0F).sound(SoundType.NETHER_WOOD));
    }

    private static BlockBehaviour.Properties door(String name, MapColor color) {
        return props(name, color, "bass").strength(3.0F).noOcclusion();
    }

    private static SoundType netherBricks() {
        return new SoundType(1.0F, 1.0F, sound("break"), sound("step"), sound("place"), sound("hit"), sound("fall"));
    }

    private static SoundEvent sound(String what) {
        return SoundEvent.createVariableRangeEvent(Identifier.withDefaultNamespace("block.nether_bricks." + what));
    }
}
