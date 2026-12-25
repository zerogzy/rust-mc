package net.minecraft.world.level.block.state;

import java.util.Objects;
import java.util.function.Function;
import java.util.function.ToIntFunction;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.TypedInstance;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.tags.FluidTags;
import net.minecraft.tags.TagKey;
import net.minecraft.util.RandomSource;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.InsideBlockEffectApplier;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.DyeColor;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.ScheduledTickAccess;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Mirror;
import net.minecraft.world.level.block.RenderShape;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.SupportType;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.material.MapColor;
import net.minecraft.world.level.material.PushReaction;
import net.minecraft.world.level.pathfinder.PathComputationType;
import net.minecraft.world.level.redstone.Orientation;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;
import net.rmc.Extra;
import net.rmc.Tags;
import rmc.bridge.Ids;
import rmc.bridge.Native;
import rmc.bridge.VanillaDef;

public abstract class BlockBehaviour {
    protected final boolean hasCollision;
    protected final float explosionResistance;
    protected final boolean isRandomlyTicking;
    protected final SoundType soundType;
    protected final float friction;
    protected final float speedFactor;
    protected final float jumpFactor;
    protected final boolean dynamicShape;
    protected final String descriptionId;
    public final Properties properties;
    /** 从引擎的原版方块建的壳才有。 */
    @Extra
    protected final VanillaDef vanilla;

    public BlockBehaviour(Properties properties) {
        this(properties, null);
    }

    @Extra
    public BlockBehaviour(VanillaDef d) {
        this(d.properties(), d);
    }

    private BlockBehaviour(Properties properties, VanillaDef vanilla) {
        this.hasCollision = properties.hasCollision;
        this.descriptionId = properties.effectiveDescriptionId();
        this.explosionResistance = properties.explosionResistance;
        this.isRandomlyTicking = properties.isRandomlyTicking;
        this.soundType = properties.soundType;
        this.friction = properties.friction;
        this.speedFactor = properties.speedFactor;
        this.jumpFactor = properties.jumpFactor;
        this.dynamicShape = properties.dynamicShape;
        this.properties = properties;
        this.vanilla = vanilla;
    }

    public Properties properties() {
        return this.properties;
    }

    public abstract Item asItem();

    protected abstract Block asBlock();

    public final String getDescriptionId() {
        return this.descriptionId;
    }

    public MapColor defaultMapColor() {
        return this.properties.mapColor.apply(this.asBlock().defaultBlockState());
    }

    public float defaultDestroyTime() {
        return this.properties.destroyTime;
    }

    // ---- 形状 ----

    protected VoxelShape getShape(BlockState state, BlockGetter level, BlockPos pos, CollisionContext context) {
        return this.vanilla != null ? Ids.vanillaShape(this.asBlock(), state, 0) : Shapes.block();
    }

    protected VoxelShape getCollisionShape(BlockState state, BlockGetter level, BlockPos pos, CollisionContext context) {
        if (this.vanilla != null) {
            return Ids.vanillaShape(this.asBlock(), state, 1);
        }
        return this.hasCollision ? state.getShape(level, pos) : Shapes.empty();
    }

    protected VoxelShape getOcclusionShape(BlockState state) {
        return state.getShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
    }

    protected VoxelShape getBlockSupportShape(BlockState state, BlockGetter level, BlockPos pos) {
        return this.getCollisionShape(state, level, pos, CollisionContext.empty());
    }

    protected VoxelShape getInteractionShape(BlockState state, BlockGetter level, BlockPos pos) {
        return Shapes.empty();
    }

    protected VoxelShape getVisualShape(BlockState state, BlockGetter level, BlockPos pos, CollisionContext context) {
        return this.getCollisionShape(state, level, pos, context);
    }

    protected boolean isCollisionShapeFullBlock(BlockState state, BlockGetter level, BlockPos pos) {
        return Block.isShapeFullBlock(state.getCollisionShape(level, pos));
    }

    // ---- 光照和外观 ----

    protected RenderShape getRenderShape(BlockState state) {
        return RenderShape.MODEL;
    }

    protected boolean useShapeForLightOcclusion(BlockState state) {
        return false;
    }

    protected boolean propagatesSkylightDown(BlockState state) {
        return !Block.isShapeFullBlock(state.getShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)) && state.getFluidState().isEmpty();
    }

    protected int getLightDampening(BlockState state) {
        if (state.isSolidRender()) {
            return 15;
        }
        return state.propagatesSkylightDown() ? 0 : 1;
    }

    protected float getShadeBrightness(BlockState state, BlockGetter level, BlockPos pos) {
        return state.isCollisionShapeFullBlock(level, pos) ? 0.2F : 1.0F;
    }

    protected boolean skipRendering(BlockState state, BlockState neighborState, Direction direction) {
        return false;
    }

    protected SoundType getSoundType(BlockState state) {
        return this.soundType;
    }

    // ---- 世界里的行为 ----

    protected BlockState updateShape(
            BlockState state,
            LevelReader level,
            ScheduledTickAccess ticks,
            BlockPos pos,
            Direction directionToNeighbour,
            BlockPos neighbourPos,
            BlockState neighbourState,
            RandomSource random) {
        return state;
    }

    protected void neighborChanged(
            BlockState state, Level level, BlockPos pos, Block block, Orientation orientation, boolean movedByPiston) {}

    protected void onPlace(BlockState state, Level level, BlockPos pos, BlockState oldState, boolean movedByPiston) {}

    protected void affectNeighborsAfterRemoval(BlockState state, ServerLevel level, BlockPos pos, boolean movedByPiston) {}

    protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hitResult) {
        return InteractionResult.PASS;
    }

    protected InteractionResult useItemOn(
            ItemStack itemStack,
            BlockState state,
            Level level,
            BlockPos pos,
            Player player,
            InteractionHand hand,
            BlockHitResult hitResult) {
        return InteractionResult.TRY_WITH_EMPTY_HAND;
    }

    protected void attack(BlockState state, Level level, BlockPos pos, Player player) {}

    protected void tick(BlockState state, ServerLevel level, BlockPos pos, RandomSource random) {}

    protected void randomTick(BlockState state, ServerLevel level, BlockPos pos, RandomSource random) {}

    protected boolean isRandomlyTicking(BlockState state) {
        return this.isRandomlyTicking;
    }

    protected void entityInside(
            BlockState state, Level level, BlockPos pos, Entity entity, InsideBlockEffectApplier effectApplier, boolean isPrecise) {}

    protected boolean canSurvive(BlockState state, LevelReader level, BlockPos pos) {
        return true;
    }

    protected boolean canBeReplaced(BlockState state, BlockPlaceContext context) {
        return state.canBeReplaced() && (context.getItemInHand().isEmpty() || !context.getItemInHand().is(this.asItem()));
    }

    protected boolean isPathfindable(BlockState state, PathComputationType type) {
        return type == PathComputationType.WATER
                ? state.getFluidState().is(FluidTags.WATER)
                : !state.isCollisionShapeFullBlock(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
    }

    /** 原版的壳：含水的、一直泡在水里的给水，别的液体方块见 LiquidBlock。 */
    protected FluidState getFluidState(BlockState state) {
        if (this.vanilla != null) {
            boolean wet = switch (this.properties.id.identifier().getPath()) {
                case "seagrass", "tall_seagrass", "kelp", "kelp_plant", "bubble_column" -> true;
                default -> state.getValueOrElse(BlockStateProperties.WATERLOGGED, false);
            };
            if (wet) {
                return Fluids.WATER.getSource(false);
            }
        }
        return Fluids.EMPTY.defaultFluidState();
    }

    protected BlockState rotate(BlockState state, Rotation rotation) {
        return state;
    }

    protected BlockState mirror(BlockState state, Mirror mirror) {
        return state;
    }

    // ---- 红石 ----

    protected boolean isSignalSource(BlockState state) {
        return false;
    }

    protected int getSignal(BlockState state, BlockGetter level, BlockPos pos, Direction direction) {
        return this.ownSignal(state, level, pos);
    }

    protected int ownSignal(BlockState state, BlockGetter level, BlockPos pos) {
        return 0;
    }

    protected int getDirectSignal(BlockState state, BlockGetter level, BlockPos pos, Direction direction) {
        return 0;
    }

    protected boolean hasAnalogOutputSignal(BlockState state) {
        return false;
    }

    protected MenuProvider getMenuProvider(BlockState state, Level level, BlockPos pos) {
        return null;
    }

    protected int getAnalogOutputSignal(BlockState state, Level level, BlockPos pos, Direction direction) {
        return 0;
    }

    /** 状态上的公开入口，都转给方块。原版会把一部分结果缓存起来，这里现算：引擎在注册时每个状态只问一次。 */
    public abstract static class BlockStateBase extends StateHolder<Block, BlockState> implements TypedInstance<Block> {
        @Extra
        protected BlockStateBase(Block owner, StateDefinition<Block, BlockState> definition, int index) {
            super(owner, definition, index);
        }

        protected abstract BlockState asState();

        private Properties settings() {
            return this.owner.properties;
        }

        public Block getBlock() {
            return this.owner;
        }

        @Override
        public Holder<Block> typeHolder() {
            return this.owner.builtInRegistryHolder();
        }

        @Override
        public boolean is(TagKey<Block> tag) {
            return Tags.has(this.settings().id, tag);
        }

        public boolean isAir() {
            return this.settings().isAir;
        }

        public boolean ignitedByLava() {
            return this.settings().ignitedByLava;
        }

        public boolean liquid() {
            return this.settings().liquid;
        }

        public boolean canBeReplaced() {
            return this.settings().replaceable;
        }

        public boolean canBeReplaced(BlockPlaceContext context) {
            return this.owner.canBeReplaced(this.asState(), context);
        }

        public boolean requiresCorrectToolForDrops() {
            return this.settings().requiresCorrectToolForDrops;
        }

        public float getDestroySpeed(BlockGetter level, BlockPos pos) {
            return this.settings().destroyTime;
        }

        public MapColor getMapColor(BlockGetter level, BlockPos pos) {
            return this.settings().mapColor.apply(this.asState());
        }

        public SoundType getSoundType() {
            return this.owner.getSoundType(this.asState());
        }

        /** NeoForge 先问方块，方块不管（null）才用属性里的。 */
        public PushReaction getPistonPushReaction() {
            PushReaction own = this.owner.getPistonPushReaction(this.asState());
            return own != null ? own : this.settings().pushReaction;
        }

        public boolean isSolid() {
            if (this.settings().forceSolidOn) {
                return true;
            }
            if (this.settings().forceSolidOff) {
                return false;
            }
            VoxelShape shape = this.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
            if (shape.isEmpty()) {
                return false;
            }
            AABB bounds = shape.bounds();
            return bounds.getSize() >= 0.7291666666666666 || bounds.getYsize() >= 1.0;
        }

        // ---- 形状 ----

        public VoxelShape getShape(BlockGetter level, BlockPos pos) {
            return this.getShape(level, pos, CollisionContext.empty());
        }

        public VoxelShape getShape(BlockGetter level, BlockPos pos, CollisionContext context) {
            return this.owner.getShape(this.asState(), level, pos, context);
        }

        public VoxelShape getCollisionShape(BlockGetter level, BlockPos pos) {
            return this.getCollisionShape(level, pos, CollisionContext.empty());
        }

        public VoxelShape getCollisionShape(BlockGetter level, BlockPos pos, CollisionContext context) {
            return this.owner.getCollisionShape(this.asState(), level, pos, context);
        }

        /** 不挡视线的方块是空的。 */
        public VoxelShape getOcclusionShape() {
            return this.canOcclude() ? this.owner.getOcclusionShape(this.asState()) : Shapes.empty();
        }

        public VoxelShape getBlockSupportShape(BlockGetter level, BlockPos pos) {
            return this.owner.getBlockSupportShape(this.asState(), level, pos);
        }

        public VoxelShape getVisualShape(BlockGetter level, BlockPos pos, CollisionContext context) {
            return this.owner.getVisualShape(this.asState(), level, pos, context);
        }

        public VoxelShape getInteractionShape(BlockGetter level, BlockPos pos) {
            return this.owner.getInteractionShape(this.asState(), level, pos);
        }

        public boolean isCollisionShapeFullBlock(BlockGetter level, BlockPos pos) {
            return this.owner.isCollisionShapeFullBlock(this.asState(), level, pos);
        }

        public boolean isFaceSturdy(BlockGetter level, BlockPos pos, Direction direction) {
            return this.isFaceSturdy(level, pos, direction, SupportType.FULL);
        }

        public boolean isFaceSturdy(BlockGetter level, BlockPos pos, Direction direction, SupportType supportType) {
            return Native.faceSturdy(Ids.id(this.asState()), direction.get3DDataValue(), supportType.ordinal());
        }

        // ---- 光照和外观 ----

        public boolean canOcclude() {
            return this.settings().canOcclude;
        }

        public boolean isSolidRender() {
            return Block.isShapeFullBlock(this.getOcclusionShape());
        }

        public boolean useShapeForLightOcclusion() {
            return this.owner.useShapeForLightOcclusion(this.asState());
        }

        public boolean propagatesSkylightDown() {
            return this.owner.propagatesSkylightDown(this.asState());
        }

        public int getLightDampening() {
            return this.owner.getLightDampening(this.asState());
        }

        public int getLightEmission() {
            return this.settings().lightEmission.applyAsInt(this.asState());
        }

        public RenderShape getRenderShape() {
            return this.owner.getRenderShape(this.asState());
        }

        public boolean skipRendering(BlockState neighborState, Direction direction) {
            return this.owner.skipRendering(this.asState(), neighborState, direction);
        }

        public FluidState getFluidState() {
            return this.owner.getFluidState(this.asState());
        }

        // ---- 世界里的行为 ----

        public BlockState updateShape(
                LevelReader level,
                ScheduledTickAccess ticks,
                BlockPos pos,
                Direction directionToNeighbour,
                BlockPos neighbourPos,
                BlockState neighbourState,
                RandomSource random) {
            return this.owner.updateShape(this.asState(), level, ticks, pos, directionToNeighbour, neighbourPos, neighbourState, random);
        }

        public void handleNeighborChanged(Level level, BlockPos pos, Block block, Orientation orientation, boolean movedByPiston) {
            this.owner.neighborChanged(this.asState(), level, pos, block, orientation, movedByPiston);
        }

        public void onPlace(Level level, BlockPos pos, BlockState oldState, boolean movedByPiston) {
            this.owner.onPlace(this.asState(), level, pos, oldState, movedByPiston);
        }

        public void affectNeighborsAfterRemoval(ServerLevel level, BlockPos pos, boolean movedByPiston) {
            this.owner.affectNeighborsAfterRemoval(this.asState(), level, pos, movedByPiston);
        }

        public void tick(ServerLevel level, BlockPos pos, RandomSource random) {
            this.owner.tick(this.asState(), level, pos, random);
        }

        public void randomTick(ServerLevel level, BlockPos pos, RandomSource random) {
            this.owner.randomTick(this.asState(), level, pos, random);
        }

        public boolean isRandomlyTicking() {
            return this.owner.isRandomlyTicking(this.asState());
        }

        public void entityInside(Level level, BlockPos pos, Entity entity, InsideBlockEffectApplier effectApplier, boolean isPrecise) {
            this.owner.entityInside(this.asState(), level, pos, entity, effectApplier, isPrecise);
        }

        public InteractionResult useItemOn(ItemStack itemStack, Level level, Player player, InteractionHand hand, BlockHitResult hitResult) {
            return this.owner.useItemOn(itemStack, this.asState(), level, hitResult.getBlockPos(), player, hand, hitResult);
        }

        public InteractionResult useWithoutItem(Level level, Player player, BlockHitResult hitResult) {
            return this.owner.useWithoutItem(this.asState(), level, hitResult.getBlockPos(), player, hitResult);
        }

        public void attack(Level level, BlockPos pos, Player player) {
            this.owner.attack(this.asState(), level, pos, player);
        }

        public boolean canSurvive(LevelReader level, BlockPos pos) {
            return this.owner.canSurvive(this.asState(), level, pos);
        }

        public boolean isPathfindable(PathComputationType type) {
            return this.owner.isPathfindable(this.asState(), type);
        }

        public BlockState rotate(Rotation rotation) {
            return this.owner.rotate(this.asState(), rotation);
        }

        public BlockState mirror(Mirror mirror) {
            return this.owner.mirror(this.asState(), mirror);
        }

        // ---- 红石 ----

        public boolean isSignalSource() {
            return this.owner.isSignalSource(this.asState());
        }

        public int getSignal(BlockGetter level, BlockPos pos, Direction direction) {
            return this.owner.getSignal(this.asState(), level, pos, direction);
        }

        public int getDirectSignal(BlockGetter level, BlockPos pos, Direction direction) {
            return this.owner.getDirectSignal(this.asState(), level, pos, direction);
        }

        public boolean hasAnalogOutputSignal() {
            return this.owner.hasAnalogOutputSignal(this.asState());
        }

        public int getAnalogOutputSignal(Level level, BlockPos pos, Direction direction) {
            return this.owner.getAnalogOutputSignal(this.asState(), level, pos, direction);
        }

        public static <T extends Comparable<T>> BlockState copyProperty(BlockState from, BlockState to, Property<T> property) {
            return to.trySetValue(property, from.getValue(property));
        }
    }

    /** 方块的设置。字段放宽成公开，rmc.bridge 注册时直接读。 */
    public static class Properties {
        @Extra public Function<BlockState, MapColor> mapColor = state -> MapColor.NONE;
        @Extra public boolean hasCollision = true;
        @Extra public SoundType soundType = SoundType.STONE;
        @Extra public ToIntFunction<BlockState> lightEmission = state -> 0;
        @Extra public float explosionResistance;
        @Extra public float destroyTime;
        @Extra public boolean requiresCorrectToolForDrops;
        @Extra public boolean isRandomlyTicking;
        @Extra public float friction = 0.6F;
        @Extra public float speedFactor = 1.0F;
        @Extra public float jumpFactor = 1.0F;
        @Extra public ResourceKey<Block> id;
        /** 不掉东西（noLootTable）。 */
        @Extra public boolean noLootTable;
        /** 写死的翻译键，null 时由 id 得出。 */
        @Extra public String descriptionId;
        @Extra public boolean canOcclude = true;
        @Extra public boolean isAir;
        @Extra public boolean ignitedByLava;
        @Extra public boolean liquid;
        @Extra public boolean forceSolidOff;
        @Extra public boolean forceSolidOn;
        @Extra public PushReaction pushReaction = PushReaction.PUSH_PULL;
        @Extra public boolean replaceable;
        @Extra public boolean dynamicShape;
        /** 音符盒音色的名字。原版是枚举 NoteBlockInstrument，模组还没有用到。 */
        @Extra public String instrument = "harp";

        private Properties() {}

        public static Properties of() {
            return new Properties();
        }

        /** 除了 id，全部照抄。 */
        public static Properties ofFullCopy(BlockBehaviour block) {
            Properties from = block.properties;
            Properties to = ofLegacyCopy(block);
            to.jumpFactor = from.jumpFactor;
            to.noLootTable = from.noLootTable;
            // 原版抄的是"由 id 得出"这个规则，写死的才抄成一样的
            to.descriptionId = from.descriptionId;
            return to;
        }

        public static Properties ofLegacyCopy(BlockBehaviour block) {
            Properties from = block.properties;
            Properties to = new Properties();
            to.destroyTime = from.destroyTime;
            to.explosionResistance = from.explosionResistance;
            to.hasCollision = from.hasCollision;
            to.isRandomlyTicking = from.isRandomlyTicking;
            to.lightEmission = from.lightEmission;
            to.mapColor = from.mapColor;
            to.soundType = from.soundType;
            to.friction = from.friction;
            to.speedFactor = from.speedFactor;
            to.dynamicShape = from.dynamicShape;
            to.canOcclude = from.canOcclude;
            to.isAir = from.isAir;
            to.ignitedByLava = from.ignitedByLava;
            to.liquid = from.liquid;
            to.forceSolidOff = from.forceSolidOff;
            to.forceSolidOn = from.forceSolidOn;
            to.pushReaction = from.pushReaction;
            to.requiresCorrectToolForDrops = from.requiresCorrectToolForDrops;
            to.replaceable = from.replaceable;
            to.instrument = from.instrument;
            return to;
        }

        public Properties setId(ResourceKey<Block> id) {
            this.id = id;
            return this;
        }

        public Properties overrideDescription(String descriptionId) {
            this.descriptionId = descriptionId;
            return this;
        }

        protected String effectiveDescriptionId() {
            Identifier name = Objects.requireNonNull(this.id, "Block id not set").identifier();
            return this.descriptionId != null ? this.descriptionId : "block." + name.getNamespace() + "." + name.getPath().replace('/', '.');
        }

        public Properties mapColor(DyeColor dyeColor) {
            return this.mapColor(dyeColor.getMapColor());
        }

        public Properties mapColor(MapColor mapColor) {
            this.mapColor = state -> mapColor;
            return this;
        }

        public Properties mapColor(Function<BlockState, MapColor> mapColor) {
            this.mapColor = mapColor;
            return this;
        }

        public Properties noCollision() {
            this.hasCollision = false;
            this.canOcclude = false;
            return this;
        }

        public Properties noOcclusion() {
            this.canOcclude = false;
            return this;
        }

        public Properties friction(float friction) {
            this.friction = friction;
            return this;
        }

        public Properties speedFactor(float speedFactor) {
            this.speedFactor = speedFactor;
            return this;
        }

        public Properties jumpFactor(float jumpFactor) {
            this.jumpFactor = jumpFactor;
            return this;
        }

        public Properties sound(SoundType soundType) {
            this.soundType = soundType;
            return this;
        }

        public Properties lightLevel(ToIntFunction<BlockState> lightEmission) {
            this.lightEmission = lightEmission;
            return this;
        }

        public Properties strength(float destroyTime, float explosionResistance) {
            return this.destroyTime(destroyTime).explosionResistance(explosionResistance);
        }

        public Properties strength(float destroyTime) {
            return this.strength(destroyTime, destroyTime);
        }

        public Properties instabreak() {
            return this.strength(0.0F);
        }

        public Properties destroyTime(float destroyTime) {
            this.destroyTime = destroyTime;
            return this;
        }

        public Properties explosionResistance(float explosionResistance) {
            this.explosionResistance = Math.max(0.0F, explosionResistance);
            return this;
        }

        public Properties randomTicks() {
            this.isRandomlyTicking = true;
            return this;
        }

        public Properties dynamicShape() {
            this.dynamicShape = true;
            return this;
        }

        public Properties noLootTable() {
            this.noLootTable = true;
            return this;
        }

        public Properties ignitedByLava() {
            this.ignitedByLava = true;
            return this;
        }

        public Properties liquid() {
            this.liquid = true;
            return this;
        }

        public Properties forceSolidOn() {
            this.forceSolidOn = true;
            return this;
        }

        public Properties forceSolidOff() {
            this.forceSolidOff = true;
            return this;
        }

        public Properties pushReaction(PushReaction pushReaction) {
            this.pushReaction = pushReaction;
            return this;
        }

        public Properties air() {
            this.isAir = true;
            return this;
        }

        public Properties requiresCorrectToolForDrops() {
            this.requiresCorrectToolForDrops = true;
            return this;
        }

        public Properties replaceable() {
            this.replaceable = true;
            return this;
        }
    }
}
