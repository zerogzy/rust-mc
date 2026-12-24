package net.minecraft.world.level.block;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.tags.BlockTags;
import net.minecraft.util.RandomSource;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.ScheduledTickAccess;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;
import net.rmc.Extra;
import net.rmc.Super;
import rmc.bridge.VanillaDef;

public class IronBarsBlock extends CrossCollisionBlock {
    protected IronBarsBlock(BlockBehaviour.Properties properties) {
        super(2.0F, 16.0F, 2.0F, 16.0F, 16.0F, properties);
        this.registerDefaultState(this.rmcUnconnected());
    }

    @Extra
    public IronBarsBlock(VanillaDef d) {
        super(d);
    }

    @Override
    protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
        builder.add(NORTH, EAST, WEST, SOUTH, WATERLOGGED);
    }

    @Override
    protected VoxelShape getVisualShape(BlockState state, BlockGetter level, BlockPos pos, CollisionContext context) {
        return Shapes.empty();
    }

    @Override
    protected boolean skipRendering(BlockState state, BlockState neighborState, Direction direction) {
        boolean same = neighborState.is(this)
                || neighborState.is(BlockTags.BARS)
                        && state.is(BlockTags.BARS)
                        && neighborState.getBlock() instanceof CrossCollisionBlock;
        if (same) {
            if (!direction.getAxis().isHorizontal()) {
                return true;
            }
            if (state.getValue(PROPERTY_BY_DIRECTION.get(direction))
                    && neighborState.getValue(PROPERTY_BY_DIRECTION.get(direction.getOpposite()))) {
                return true;
            }
        }
        return super.skipRendering(state, neighborState, direction);
    }

    public final boolean attachsTo(BlockState state, boolean faceSolid) {
        return !isExceptionForConnection(state) && faceSolid || state.getBlock() instanceof IronBarsBlock || state.is(BlockTags.WALLS);
    }

    // ---- 下面的行为在引擎里 ----

    @Override
    public BlockState getStateForPlacement(BlockPlaceContext context) {
        return Super.placement(this);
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
        return Super.updateShape(state, pos, directionToNeighbour, neighbourState);
    }
}
