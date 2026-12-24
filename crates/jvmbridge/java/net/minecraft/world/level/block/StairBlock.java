package net.minecraft.world.level.block;

import java.util.Map;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.util.RandomSource;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.ScheduledTickAccess;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.block.state.properties.BooleanProperty;
import net.minecraft.world.level.block.state.properties.EnumProperty;
import net.minecraft.world.level.block.state.properties.Half;
import net.minecraft.world.level.block.state.properties.StairsShape;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.pathfinder.PathComputationType;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;
import net.rmc.Extra;
import net.rmc.Super;
import rmc.bridge.VanillaDef;

public class StairBlock extends Block implements SimpleWaterloggedBlock {
    public static final EnumProperty<Direction> FACING = HorizontalDirectionalBlock.FACING;
    public static final EnumProperty<Half> HALF = BlockStateProperties.HALF;
    public static final EnumProperty<StairsShape> SHAPE = BlockStateProperties.STAIRS_SHAPE;
    public static final BooleanProperty WATERLOGGED = BlockStateProperties.WATERLOGGED;

    /** [上下][外角、直、内角]，都按朝北、角在左边算。 */
    private static final Map<Direction, VoxelShape>[][] SHAPES = shapes();

    protected final BlockState baseState;

    /** 原版是 protected，NeoForge 放宽成公开。 */
    public StairBlock(BlockState baseState, BlockBehaviour.Properties properties) {
        super(properties);
        this.registerDefaultState(this.stateDefinition.any()
                .setValue(FACING, Direction.NORTH)
                .setValue(HALF, Half.BOTTOM)
                .setValue(SHAPE, StairsShape.STRAIGHT)
                .setValue(WATERLOGGED, false));
        this.baseState = baseState;
    }

    /** 引擎里没有记是照哪个方块做的，抗爆已经在自己的设置里。 */
    @Extra
    public StairBlock(VanillaDef d) {
        super(d);
        this.baseState = this.defaultBlockState();
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private static Map<Direction, VoxelShape>[][] shapes() {
        Map<Direction, VoxelShape>[][] out = new Map[2][3];
        for (Half half : Half.values()) {
            boolean top = half == Half.TOP;
            double y = top ? 0.0 : 8.0;
            VoxelShape slab = Block.column(16.0, top ? 8.0 : 0.0, top ? 16.0 : 8.0);
            VoxelShape outer = Shapes.or(slab, Block.box(0.0, y, 0.0, 8.0, y + 8.0, 8.0));
            VoxelShape straight = Shapes.or(slab, Block.box(0.0, y, 0.0, 16.0, y + 8.0, 8.0));
            VoxelShape inner = Shapes.or(straight, Block.box(8.0, y, 8.0, 16.0, y + 8.0, 16.0));
            out[half.ordinal()][0] = Shapes.rotateHorizontal(outer);
            out[half.ordinal()][1] = Shapes.rotateHorizontal(straight);
            out[half.ordinal()][2] = Shapes.rotateHorizontal(inner);
        }
        return out;
    }

    public static boolean isStairs(BlockState state) {
        return state.getBlock() instanceof StairBlock;
    }

    @Override
    protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
        builder.add(FACING, HALF, SHAPE, WATERLOGGED);
    }

    @Override
    protected VoxelShape getShape(BlockState state, BlockGetter level, BlockPos pos, CollisionContext context) {
        if (this.vanilla != null) {
            return super.getShape(state, level, pos, context);
        }
        Direction facing = state.getValue(FACING);
        Map<Direction, VoxelShape>[] shapes = SHAPES[state.getValue(HALF).ordinal()];
        return switch (state.getValue(SHAPE)) {
            case STRAIGHT -> shapes[1].get(facing);
            case OUTER_LEFT -> shapes[0].get(facing);
            case OUTER_RIGHT -> shapes[0].get(facing.getClockWise());
            case INNER_LEFT -> shapes[2].get(facing.getCounterClockWise());
            case INNER_RIGHT -> shapes[2].get(facing);
        };
    }

    @Override
    protected boolean useShapeForLightOcclusion(BlockState state) {
        return true;
    }

    @Override
    public float getExplosionResistance() {
        return this.vanilla != null ? super.getExplosionResistance() : this.baseState.getBlock().getExplosionResistance();
    }

    @Override
    protected FluidState getFluidState(BlockState state) {
        return state.getValue(WATERLOGGED) ? Fluids.WATER.getSource(false) : super.getFluidState(state);
    }

    @Override
    protected boolean isPathfindable(BlockState state, PathComputationType type) {
        return false;
    }

    @Override
    protected BlockState rotate(BlockState state, Rotation rotation) {
        return state.setValue(FACING, rotation.rotate(state.getValue(FACING)));
    }

    /** 沿 x 翻时内角不换左右，照原版。 */
    @Override
    protected BlockState mirror(BlockState state, Mirror mirror) {
        if (mirror.getRotation(state.getValue(FACING)) == Rotation.NONE) {
            return state;
        }
        StairsShape shape = switch (state.getValue(SHAPE)) {
            case STRAIGHT -> StairsShape.STRAIGHT;
            case OUTER_LEFT -> StairsShape.OUTER_RIGHT;
            case OUTER_RIGHT -> StairsShape.OUTER_LEFT;
            case INNER_LEFT -> mirror == Mirror.LEFT_RIGHT ? StairsShape.INNER_RIGHT : StairsShape.INNER_LEFT;
            case INNER_RIGHT -> mirror == Mirror.LEFT_RIGHT ? StairsShape.INNER_LEFT : StairsShape.INNER_RIGHT;
        };
        return state.rotate(Rotation.CLOCKWISE_180).setValue(SHAPE, shape);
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
