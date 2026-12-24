package net.minecraft.world.level.block;

import java.util.function.Function;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.tags.BlockTags;
import net.minecraft.util.RandomSource;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.ScheduledTickAccess;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.VoxelShape;
import net.rmc.Extra;
import net.rmc.Super;
import rmc.bridge.VanillaDef;

public class FenceBlock extends CrossCollisionBlock {
    private final Function<BlockState, VoxelShape> occlusionShapes;

    public FenceBlock(BlockBehaviour.Properties properties) {
        super(4.0F, 16.0F, 4.0F, 16.0F, 24.0F, properties);
        this.registerDefaultState(this.rmcUnconnected());
        this.occlusionShapes = this.makeShapes(4.0F, 16.0F, 2.0F, 6.0F, 15.0F);
    }

    @Extra
    public FenceBlock(VanillaDef d) {
        super(d);
        this.occlusionShapes = this.makeShapes(4.0F, 16.0F, 2.0F, 6.0F, 15.0F);
    }

    @Override
    protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
        builder.add(NORTH, EAST, WEST, SOUTH, WATERLOGGED);
    }

    @Override
    protected VoxelShape getOcclusionShape(BlockState state) {
        return this.occlusionShapes.apply(state);
    }

    @Override
    protected VoxelShape getVisualShape(BlockState state, BlockGetter level, BlockPos pos, CollisionContext context) {
        return this.getShape(state, level, pos, context);
    }

    public boolean connectsTo(BlockState state, boolean faceSolid, Direction direction) {
        if (!isExceptionForConnection(state) && faceSolid) {
            return true;
        }
        // 木栅栏只和木栅栏连
        boolean sameFence = state.is(BlockTags.FENCES)
                && state.is(BlockTags.WOODEN_FENCES) == this.defaultBlockState().is(BlockTags.WOODEN_FENCES);
        return sameFence || state.getBlock() instanceof FenceGateBlock && FenceGateBlock.connectsToDirection(state, direction);
    }

    // ---- 下面的行为在引擎里 ----

    @Override
    public BlockState getStateForPlacement(BlockPlaceContext context) {
        return Super.placement(this);
    }

    @Override
    protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hitResult) {
        return Super.use(state, pos, false);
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
