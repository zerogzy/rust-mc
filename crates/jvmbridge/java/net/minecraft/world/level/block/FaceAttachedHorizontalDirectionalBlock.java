package net.minecraft.world.level.block;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.util.RandomSource;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.ScheduledTickAccess;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.AttachFace;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.block.state.properties.EnumProperty;
import net.rmc.Extra;
import rmc.bridge.VanillaDef;

/** 贴在地上、墙上、天花板上的（按钮、拉杆）。放置和掉落的逻辑在这里算，不经过引擎。 */
public abstract class FaceAttachedHorizontalDirectionalBlock extends HorizontalDirectionalBlock {
    public static final EnumProperty<AttachFace> FACE = BlockStateProperties.ATTACH_FACE;

    protected FaceAttachedHorizontalDirectionalBlock(BlockBehaviour.Properties properties) {
        super(properties);
    }

    @Extra
    public FaceAttachedHorizontalDirectionalBlock(VanillaDef d) {
        super(d);
    }

    /** 从贴着的面指向外面。 */
    protected static Direction getConnectedDirection(BlockState state) {
        return switch (state.getValue(FACE)) {
            case CEILING -> Direction.DOWN;
            case FLOOR -> Direction.UP;
            case WALL -> state.getValue(FACING);
        };
    }

    public static boolean canAttach(LevelReader level, BlockPos pos, Direction direction) {
        BlockPos support = pos.relative(direction);
        return level.getBlockState(support).isFaceSturdy(level, support, direction.getOpposite());
    }

    @Override
    protected boolean canSurvive(BlockState state, LevelReader level, BlockPos pos) {
        return canAttach(level, pos, getConnectedDirection(state).getOpposite());
    }

    /** 按视线从近到远试六个方向，第一个贴得住的就用它。 */
    @Override
    public BlockState getStateForPlacement(BlockPlaceContext context) {
        for (Direction look : context.getNearestLookingDirections()) {
            AttachFace face = look == Direction.UP ? AttachFace.CEILING : look == Direction.DOWN ? AttachFace.FLOOR : AttachFace.WALL;
            Direction facing = face == AttachFace.WALL ? look.getOpposite() : context.getHorizontalDirection();
            BlockState state = this.defaultBlockState().setValue(FACE, face).setValue(FACING, facing);
            if (state.canSurvive(context.getLevel(), context.getClickedPos())) {
                return state;
            }
        }
        return null;
    }

    @Override
    protected BlockState updateShape(
            BlockState state,
            LevelReader level,
            ScheduledTickAccess ticks,
            BlockPos pos,
            Direction directionToNeighbour,
            BlockPos neighbourPos,
            BlockState neighbourState,
            RandomSource random) {
        if (directionToNeighbour == getConnectedDirection(state).getOpposite() && !state.canSurvive(level, pos)) {
            return Blocks.AIR.defaultBlockState();
        }
        return super.updateShape(state, level, ticks, pos, directionToNeighbour, neighbourPos, neighbourState, random);
    }

    @Extra
    public static class Shell extends FaceAttachedHorizontalDirectionalBlock {
        public Shell(VanillaDef d) {
            super(d);
        }
    }
}
