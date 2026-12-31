package net.minecraft.world.level.block;

import java.util.IdentityHashMap;
import java.util.Map;
import java.util.function.Function;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.MutableComponent;
import net.minecraft.tags.BlockTags;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.ItemLike;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.phys.shapes.BooleanOp;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;
import net.neoforged.neoforge.common.extensions.IBlockExtension;
import net.rmc.Extra;
import net.rmc.NameProperty;
import rmc.bridge.Ids;
import rmc.bridge.Native;
import rmc.bridge.VanillaDef;

public class Block extends BlockBehaviour implements ItemLike, IBlockExtension {
    public static final int UPDATE_NEIGHBORS = 1;
    public static final int UPDATE_CLIENTS = 2;
    public static final int UPDATE_INVISIBLE = 4;
    public static final int UPDATE_IMMEDIATE = 8;
    public static final int UPDATE_KNOWN_SHAPE = 16;
    public static final int UPDATE_SUPPRESS_DROPS = 32;
    public static final int UPDATE_MOVE_BY_PISTON = 64;
    public static final int UPDATE_NONE = 260;
    public static final int UPDATE_ALL = 3;
    public static final int UPDATE_ALL_IMMEDIATE = 11;

    public final StateDefinition<Block, BlockState> stateDefinition;
    private final Holder.Reference<Block> holder;
    private BlockState defaultBlockState;
    private int engineIndex = -1;

    public Block(Properties properties) {
        super(properties);
        this.holder = new Holder.Reference<>(properties.id, this);
        StateDefinition.Builder<Block, BlockState> builder = new StateDefinition.Builder<>(this);
        this.createBlockStateDefinition(builder);
        this.stateDefinition = builder.build(BlockState::new);
        this.registerDefaultState(this.stateDefinition.any());
    }

    /** 引擎里原版方块的壳：属性和顺序照引擎，默认状态是第一个。 */
    @Extra
    public Block(VanillaDef d) {
        super(d);
        this.holder = new Holder.Reference<>(this.properties.id, this);
        this.stateDefinition = new StateDefinition<>(
                this, d.props().entrySet().stream().map(e -> new NameProperty(e.getKey(), e.getValue())).toList(), BlockState::new);
        this.registerDefaultState(this.stateDefinition.any());
    }

    /** 引擎的方块下标；还没注册的模组方块是 -1。 */
    @Extra
    public int rmcIndex() {
        if (this.engineIndex < 0) {
            this.engineIndex = Native.blockByName(this.properties.id.identifier().toString());
        }
        return this.engineIndex;
    }

    /** 登记好了：下标跟着登记的名字走，不看 Properties.setId（模组会抄错，原版里那只管译名和掉落表）。 */
    @Extra
    public void rmcBind(int index) {
        this.engineIndex = index;
    }

    public static int getId(BlockState blockState) {
        return blockState == null ? 0 : Ids.id(blockState);
    }

    public static BlockState stateById(int idWithData) {
        return Ids.state(idWithData);
    }

    public static Block byItem(Item item) {
        return item instanceof BlockItem blockItem ? blockItem.getBlock() : Blocks.AIR;
    }

    // ---- 拼形状，单位是十六分之一格 ----

    public static VoxelShape box(double minX, double minY, double minZ, double maxX, double maxY, double maxZ) {
        return Shapes.box(minX / 16.0, minY / 16.0, minZ / 16.0, maxX / 16.0, maxY / 16.0, maxZ / 16.0);
    }

    public static VoxelShape cube(double size) {
        return cube(size, size, size);
    }

    public static VoxelShape cube(double sizeX, double sizeY, double sizeZ) {
        return column(sizeX, sizeZ, 8.0 - sizeY / 2.0, 8.0 + sizeY / 2.0);
    }

    public static VoxelShape column(double sizeXZ, double minY, double maxY) {
        return column(sizeXZ, sizeXZ, minY, maxY);
    }

    public static VoxelShape column(double sizeX, double sizeZ, double minY, double maxY) {
        return box(8.0 - sizeX / 2.0, minY, 8.0 - sizeZ / 2.0, 8.0 + sizeX / 2.0, maxY, 8.0 + sizeZ / 2.0);
    }

    public static VoxelShape boxZ(double sizeXY, double minZ, double maxZ) {
        return boxZ(sizeXY, sizeXY, minZ, maxZ);
    }

    public static VoxelShape boxZ(double sizeX, double sizeY, double minZ, double maxZ) {
        return boxZ(sizeX, 8.0 - sizeY / 2.0, 8.0 + sizeY / 2.0, minZ, maxZ);
    }

    public static VoxelShape boxZ(double sizeX, double minY, double maxY, double minZ, double maxZ) {
        return box(8.0 - sizeX / 2.0, minY, minZ, 8.0 + sizeX / 2.0, maxY, maxZ);
    }

    public static boolean isShapeFullBlock(VoxelShape shape) {
        return shape == Shapes.block() || !Shapes.joinIsNotEmpty(Shapes.block(), shape, BooleanOp.NOT_SAME);
    }

    public static boolean isFaceFull(VoxelShape shape, Direction direction) {
        return isShapeFullBlock(shape.getFaceShape(direction));
    }

    /** 每个状态的形状先算好存起来。 */
    protected Function<BlockState, VoxelShape> getShapeForEachState(Function<BlockState, VoxelShape> shapeCalculator) {
        Map<BlockState, VoxelShape> shapes = new IdentityHashMap<>();
        for (BlockState state : this.stateDefinition.getPossibleStates()) {
            shapes.put(state, shapeCalculator.apply(state));
        }
        return shapes::get;
    }

    /** 不影响形状的属性先换成第一个值再查。 */
    protected Function<BlockState, VoxelShape> getShapeForEachState(
            Function<BlockState, VoxelShape> shapeCalculator, Property<?>... ignoredProperties) {
        Map<BlockState, VoxelShape> shapes = new IdentityHashMap<>();
        for (BlockState state : this.stateDefinition.getPossibleStates()) {
            if (withFirstValues(state, ignoredProperties) == state) {
                shapes.put(state, shapeCalculator.apply(state));
            }
        }
        return state -> shapes.get(withFirstValues(state, ignoredProperties));
    }

    private static BlockState withFirstValues(BlockState state, Property<?>[] properties) {
        for (Property<?> property : properties) {
            state = withFirstValue(state, property);
        }
        return state;
    }

    private static <T extends Comparable<T>> BlockState withFirstValue(BlockState state, Property<T> property) {
        return state.setValue(property, property.getPossibleValues().get(0));
    }

    // ---- 支撑和连接 ----

    public static boolean canSupportRigidBlock(BlockGetter level, BlockPos below) {
        return level.getBlockState(below).isFaceSturdy(level, below, Direction.UP, SupportType.RIGID);
    }

    public static boolean canSupportCenter(LevelReader level, BlockPos belowPos, Direction direction) {
        BlockState state = level.getBlockState(belowPos);
        if (direction == Direction.DOWN && state.is(BlockTags.UNSTABLE_BOTTOM_CENTER)) {
            return false;
        }
        return state.isFaceSturdy(level, belowPos, direction, SupportType.CENTER);
    }

    public static boolean isExceptionForConnection(BlockState state) {
        return state.getBlock() instanceof LeavesBlock
                || state.is(Blocks.BARRIER)
                || state.is(Blocks.CARVED_PUMPKIN)
                || state.is(Blocks.JACK_O_LANTERN)
                || state.is(Blocks.MELON)
                || state.is(Blocks.PUMPKIN)
                || state.is(BlockTags.SHULKER_BOXES);
    }

    // ---- 行为 ----

    public static void popResource(Level level, BlockPos pos, ItemStack itemStack) {
        if (!itemStack.isEmpty()) {
            Native.popResource(pos.getX(), pos.getY(), pos.getZ(), Ids.id(itemStack.getItem()), itemStack.getCount(), itemStack.rmcData());
            java.lang.ref.Reference.reachabilityFence(itemStack);
        }
    }

    public BlockState getStateForPlacement(BlockPlaceContext context) {
        return this.defaultBlockState();
    }

    public void setPlacedBy(Level level, BlockPos pos, BlockState state, LivingEntity by, ItemStack itemStack) {}

    public void animateTick(BlockState state, Level level, BlockPos pos, RandomSource random) {}

    public void stepOn(Level level, BlockPos pos, BlockState onState, Entity entity) {}

    /** 摔伤引擎自己算（openspec 变更 bridge-hooks，design.md 的表），这里什么都不做。 */
    public void fallOn(Level level, BlockState state, BlockPos pos, Entity entity, double fallDistance) {}

    /** 碎裂的声音和碎屑引擎拆的时候自己放，这里再放就是两遍。 */
    public BlockState playerWillDestroy(Level level, BlockPos pos, BlockState state, Player player) {
        return state;
    }

    public void spawnDestroyParticles(Level level, BlockPos pos, BlockState state) {
        level.levelEvent(2001, pos, getId(state));
    }

    // ---- 属性 ----

    public float getExplosionResistance() {
        return this.explosionResistance;
    }

    public float getFriction() {
        return this.friction;
    }

    public float getSpeedFactor() {
        return this.speedFactor;
    }

    public float getJumpFactor() {
        return this.jumpFactor;
    }

    public boolean hasDynamicShape() {
        return this.dynamicShape;
    }

    public MutableComponent getName() {
        return Component.translatable(this.getDescriptionId());
    }

    // ---- 状态 ----

    protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {}

    public StateDefinition<Block, BlockState> getStateDefinition() {
        return this.stateDefinition;
    }

    protected final void registerDefaultState(BlockState state) {
        this.defaultBlockState = state;
    }

    public final BlockState defaultBlockState() {
        return this.defaultBlockState;
    }

    public final BlockState withPropertiesOf(BlockState source) {
        BlockState result = this.defaultBlockState();
        for (Property<?> property : source.getProperties()) {
            result = BlockStateBase.copyProperty(source, result, property);
        }
        return result;
    }

    // ---- 身份 ----

    @Override
    public Item asItem() {
        return Item.byBlock(this);
    }

    @Override
    protected Block asBlock() {
        return this;
    }

    public Holder.Reference<Block> builtInRegistryHolder() {
        return this.holder;
    }

    @Override
    public String toString() {
        return "Block{" + this.properties.id.identifier() + "}";
    }
}
