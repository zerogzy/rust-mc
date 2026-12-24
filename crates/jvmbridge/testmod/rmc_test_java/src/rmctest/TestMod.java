package rmctest;

import java.util.function.Function;
import java.util.function.Supplier;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.sounds.SoundEvents;
import net.minecraft.sounds.SoundSource;
import net.minecraft.tags.ItemTags;
import net.minecraft.util.RandomSource;
import net.minecraft.util.StringRepresentable;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.ScheduledTickAccess;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.SlabBlock;
import net.minecraft.world.level.block.TrapDoorBlock;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.level.block.state.properties.BlockSetType;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.block.state.properties.BooleanProperty;
import net.minecraft.world.level.block.state.properties.EnumProperty;
import net.minecraft.world.level.redstone.Orientation;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.registries.DeferredRegister;

/** 兼容桥的测试模组：规格 compat-bridge 的场景里点名的方块和物品。 */
@Mod("rmc_test_java")
public class TestMod {
    static final DeferredRegister<Block> BLOCKS = DeferredRegister.create(Registries.BLOCK, "rmc_test_java");
    static final DeferredRegister<Item> ITEMS = DeferredRegister.create(Registries.ITEM, "rmc_test_java");
    static final DeferredRegister<CreativeModeTab> TABS = DeferredRegister.create(Registries.CREATIVE_MODE_TAB, "rmc_test_java");

    static final Supplier<Block> PLAIN = block("plain", Block::new, () -> BlockBehaviour.Properties.of().strength(1.5F));
    static final Supplier<Block> LAMP =
            block("lamp", Lamp::new, () -> BlockBehaviour.Properties.of().strength(2.5F, 6.0F).requiresCorrectToolForDrops());

    static {
        block("column", Column::new, () -> BlockBehaviour.Properties.of().strength(1.0F));
        block("timer", Timer::new, () -> BlockBehaviour.Properties.of().strength(1.0F));
        block("carved", Carved::new, () -> BlockBehaviour.Properties.of().strength(1.0F));
        block("trap", p -> new TrapDoorBlock(BlockSetType.OAK, p), () -> BlockBehaviour.Properties.ofFullCopy(Blocks.OAK_TRAPDOOR));
        block("trap_iron", p -> new TrapDoorBlock(BlockSetType.IRON, p), () -> BlockBehaviour.Properties.ofFullCopy(Blocks.IRON_TRAPDOOR));
        block("trap_counted", CountedTrap::new, () -> BlockBehaviour.Properties.ofFullCopy(Blocks.OAK_TRAPDOOR));
        block("slab", SlabBlock::new, () -> BlockBehaviour.Properties.of().strength(2.0F));
        block("probe", Probe::new, () -> BlockBehaviour.Properties.of().strength(1.0F).randomTicks());
        block("missing", Missing::new, () -> BlockBehaviour.Properties.of().strength(1.0F));
        block("broken", Broken::new, () -> BlockBehaviour.Properties.of().strength(1.0F));
    }

    static final Supplier<Item> TOOL = ITEMS.register("tool", key -> new Item(new Item.Properties().stacksTo(16).setId(ResourceKey.create(Registries.ITEM, key))));

    static {
        TABS.register("tab", () -> CreativeModeTab.builder()
                .title(Component.translatable("itemGroup.rmc_test_java"))
                .icon(() -> new ItemStack(LAMP.get()))
                .displayItems((parameters, output) -> {
                    output.accept(TOOL.get());
                    output.accept(PLAIN.get());
                    output.accept(LAMP.get());
                })
                .build());
    }

    public TestMod(IEventBus bus) {
        BLOCKS.register(bus);
        ITEMS.register(bus);
        TABS.register(bus);
    }

    /** 方块和同名的方块物品。 */
    private static Supplier<Block> block(String name, Function<BlockBehaviour.Properties, Block> make, Supplier<BlockBehaviour.Properties> props) {
        Supplier<Block> b = BLOCKS.register(name, (Identifier key) -> make.apply(props.get().setId(ResourceKey.create(Registries.BLOCK, key))));
        ITEMS.register(name, (Identifier key) -> new BlockItem(
                b.get(), new Item.Properties().useBlockDescriptionPrefix().setId(ResourceKey.create(Registries.ITEM, key))));
        return b;
    }

    /** 朝着放它的人，空手右键开关。 */
    static class Lamp extends Block {
        static final BooleanProperty LIT = BlockStateProperties.LIT;
        static final EnumProperty<Direction> FACING = BlockStateProperties.HORIZONTAL_FACING;
        static final VoxelShape ON = Block.box(0, 0, 0, 16, 8, 16);
        static final VoxelShape OFF = Shapes.or(Block.box(0, 0, 0, 16, 2, 16), Block.box(6, 2, 6, 10, 10, 10));

        Lamp(Properties p) {
            super(p);
            this.registerDefaultState(this.stateDefinition.any().setValue(LIT, false).setValue(FACING, Direction.NORTH));
        }

        @Override
        protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
            builder.add(LIT, FACING);
        }

        @Override
        protected VoxelShape getShape(BlockState state, BlockGetter level, BlockPos pos, CollisionContext context) {
            return state.getValue(LIT) ? ON : OFF;
        }

        @Override
        public BlockState getStateForPlacement(BlockPlaceContext context) {
            return this.defaultBlockState().setValue(FACING, context.getHorizontalDirection().getOpposite());
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            level.setBlock(pos, state.cycle(LIT), 3);
            level.playSound(null, pos, SoundEvents.LEVER_CLICK, SoundSource.BLOCKS, 0.3F, 0.6F);
            return InteractionResult.SUCCESS;
        }
    }

    enum Part implements StringRepresentable {
        SINGLE("single"),
        BOTTOM("bottom"),
        MIDDLE("middle"),
        TOP("top");

        private final String name;

        Part(String name) {
            this.name = name;
        }

        @Override
        public String getSerializedName() {
            return this.name;
        }
    }

    /** 上下连成一根。 */
    static class Column extends Block {
        static final EnumProperty<Part> PART = EnumProperty.create("part", Part.class);

        Column(Properties p) {
            super(p);
            this.registerDefaultState(this.stateDefinition.any().setValue(PART, Part.SINGLE));
        }

        @Override
        protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
            builder.add(PART);
        }

        private BlockState connect(BlockState state, BlockGetter level, BlockPos pos) {
            boolean up = level.getBlockState(pos.above()).is(this);
            boolean down = level.getBlockState(pos.below()).is(this);
            return state.setValue(PART, up ? down ? Part.MIDDLE : Part.BOTTOM : down ? Part.TOP : Part.SINGLE);
        }

        @Override
        public BlockState getStateForPlacement(BlockPlaceContext context) {
            return this.connect(this.defaultBlockState(), context.getLevel(), context.getClickedPos());
        }

        @Override
        protected BlockState updateShape(BlockState state, LevelReader level, ScheduledTickAccess ticks, BlockPos pos, Direction direction,
                BlockPos neighbourPos, BlockState neighbour, RandomSource random) {
            return this.connect(state, level, pos);
        }
    }

    /** 放下 5 刻后变成 plain。 */
    static class Timer extends Block {
        Timer(Properties p) {
            super(p);
        }

        @Override
        protected void onPlace(BlockState state, Level level, BlockPos pos, BlockState oldState, boolean movedByPiston) {
            level.scheduleTick(pos, this, 5);
        }

        @Override
        protected void tick(BlockState state, ServerLevel level, BlockPos pos, RandomSource random) {
            level.setBlock(pos, PLAIN.get().defaultBlockState(), 3);
        }
    }

    /** 拿镐右键刻一下。 */
    static class Carved extends Block {
        static final BooleanProperty CARVED = BooleanProperty.create("carved");

        Carved(Properties p) {
            super(p);
            this.registerDefaultState(this.stateDefinition.any().setValue(CARVED, false));
        }

        @Override
        protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
            builder.add(CARVED);
        }

        @Override
        protected InteractionResult useItemOn(ItemStack stack, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand,
                BlockHitResult hit) {
            if (!stack.is(ItemTags.PICKAXES)) {
                return InteractionResult.PASS;
            }
            level.setBlock(pos, state.cycle(CARVED), 3);
            stack.hurtAndBreak(1, player, hand.asEquipmentSlot());
            return InteractionResult.SUCCESS;
        }
    }

    /** 数一数右键了几次，再照原版开关。次数写进日志（警告）给测试看。 */
    static class CountedTrap extends TrapDoorBlock {
        private int count;

        CountedTrap(Properties p) {
            super(BlockSetType.OAK, p);
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            this.count++;
            rmc.bridge.Native.log(1, "trap_counted 计数 " + this.count);
            return super.useWithoutItem(state, level, pos, player, hit);
        }
    }

    /** 四个只有时机、没有别的方块用到的回调：各写一条警告日志。 */
    static class Probe extends Block {
        Probe(Properties p) {
            super(p);
        }

        private static void say(String what, BlockPos pos) {
            rmc.bridge.Native.log(1, "probe " + what + " " + pos.getX() + "," + pos.getY() + "," + pos.getZ());
        }

        @Override
        public void setPlacedBy(Level level, BlockPos pos, BlockState state, LivingEntity by, ItemStack stack) {
            say("setPlacedBy", pos);
        }

        @Override
        protected void neighborChanged(BlockState state, Level level, BlockPos pos, Block block, Orientation orientation, boolean movedByPiston) {
            say("neighborChanged", pos);
        }

        @Override
        protected void affectNeighborsAfterRemoval(BlockState state, ServerLevel level, BlockPos pos, boolean movedByPiston) {
            say("affectNeighborsAfterRemoval", pos);
        }

        @Override
        protected void randomTick(BlockState state, ServerLevel level, BlockPos pos, RandomSource random) {
            say("randomTick", pos);
        }
    }

    /** 右键时用到一个装不到的类（jar 里故意不带 rmctest.gone.Gone）。 */
    static class Missing extends Block {
        Missing(Properties p) {
            super(p);
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            return rmctest.gone.Gone.answer();
        }
    }

    /** 右键就出错。 */
    static class Broken extends Block {
        Broken(Properties p) {
            super(p);
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            throw new RuntimeException("测试用的错误");
        }
    }
}
