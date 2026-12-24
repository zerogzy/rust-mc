package net.rmc;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import rmc.bridge.Ids;
import rmc.bridge.Native;

/**
 * 模组类调到 super 时，原版类的行为在引擎里（design.md D8）。右键和放置用的是引擎正在处理的那一次的参数，
 * 所以这里不把玩家、点击位置传过去。
 */
public final class Super {
    private Super() {}

    public static InteractionResult use(BlockState state, BlockPos pos, boolean withItem) {
        int code = Native.superUse(Ids.id(state), pos.getX(), pos.getY(), pos.getZ(), withItem);
        return switch (code) {
            case 0 -> InteractionResult.PASS;
            case 1 -> InteractionResult.SUCCESS;
            case 2 -> InteractionResult.CONSUME;
            case 3 -> InteractionResult.FAIL;
            case 4 -> InteractionResult.TRY_WITH_EMPTY_HAND;
            default -> throw new IllegalStateException("superUse returned " + code);
        };
    }

    /** 放不了是 null。 */
    public static BlockState placement(Block block) {
        int state = Native.superPlacement(block.rmcIndex());
        return state < 0 ? null : Ids.state(state);
    }

    public static BlockState updateShape(BlockState state, BlockPos pos, Direction direction, BlockState neighbour) {
        return Ids.state(Native.superUpdateShape(
                Ids.id(state), pos.getX(), pos.getY(), pos.getZ(), direction.get3DDataValue(), Ids.id(neighbour)));
    }

    public static void neighborChanged(BlockState state, BlockPos pos) {
        Native.superNeighborChanged(Ids.id(state), pos.getX(), pos.getY(), pos.getZ());
    }

    public static void onPlace(BlockState state, BlockPos pos, BlockState old) {
        Native.superOnPlace(Ids.id(state), pos.getX(), pos.getY(), pos.getZ(), Ids.id(old));
    }

    public static void tick(BlockState state, BlockPos pos) {
        Native.superTick(Ids.id(state), pos.getX(), pos.getY(), pos.getZ());
    }

    public static void randomTick(BlockState state, BlockPos pos) {
        Native.superRandomTick(Ids.id(state), pos.getX(), pos.getY(), pos.getZ());
    }
}
