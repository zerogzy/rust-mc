package rmctest.hooks;

import java.util.function.Function;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.particles.ParticleTypes;
import net.minecraft.network.chat.Component;
import net.minecraft.sounds.SoundEvents;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.RandomSource;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.effect.MobEffects;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.InsideBlockEffectApplier;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.ScheduledTickAccess;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.DoorBlock;
import net.minecraft.world.level.block.FenceBlock;
import net.minecraft.world.level.block.StairBlock;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.level.block.state.properties.BlockSetType;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.block.state.properties.BooleanProperty;
import net.minecraft.world.level.block.state.properties.IntegerProperty;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.VoxelShape;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.registries.DeferredRegister;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/** 规格 compat-bridge-hooks 的场景里点名的方块和物品。没有监听任何事件。要给测试看的用 {@link #say} 写进日志。 */
@Mod("rmc_test_hooks")
public class HooksMod {
    private static final Logger LOG = LogManager.getLogger("rmc_test_hooks");
    static final DeferredRegister.Blocks BLOCKS = DeferredRegister.createBlocks("rmc_test_hooks");
    static final DeferredRegister.Items ITEMS = DeferredRegister.createItems("rmc_test_hooks");

    /** 引擎日志里是 "[rmc_test_hooks] @@ ..."。 */
    static void say(String text) {
        LOG.warn("@@ " + text);
    }

    static String at(BlockPos pos) {
        return pos.getX() + " " + pos.getY() + " " + pos.getZ();
    }

    /** 方块和同名的方块物品，空手一挖就掉。 */
    static void block(String name, Function<BlockBehaviour.Properties, Block> make) {
        ITEMS.registerSimpleBlockItem(name, BLOCKS.registerBlock(name, make, () -> BlockBehaviour.Properties.of().strength(1.0F)));
    }

    public HooksMod(IEventBus bus) {
        block("plain", Block::new);
        block("throws", Throws::new);
        block("needs_floor", NeedsFloor::new);
        block("needs_floor_fence", NeedsFloorFence::new);
        block("comparator_door", ComparatorDoor::new);
        block("layers", Layers::new);
        block("extra_drop", ExtraDrop::new);
        block("counted_fence", CountedFence::new);
        block("barbed_fence", BarbedFence::new);
        block("signal_stairs", SignalStairs::new);
        block("stepped", Stepped::new);
        block("bad_step", BadStep::new);
        block("stubborn", Stubborn::new);
        block("weed", p -> new Block(p.replaceable()));
        block("needs_floor_slab", NeedsFloorSlab::new);
        block("lamp", net.minecraft.world.level.block.LanternBlock::new);
        block("spikes", Spikes::new);
        block("peg", Peg::new);
        // 抄了 peg 的 setId，登记的是自己的名字（Macaw 的 framed_torch 就这样）
        block("miskeyed_peg", p -> new Peg(p.setId(net.minecraft.resources.ResourceKey.create(
                net.minecraft.core.registries.Registries.BLOCK, net.minecraft.resources.Identifier.fromNamespaceAndPath("rmc_test_hooks", "peg")))));
        block("pillar", net.minecraft.world.level.block.RotatedPillarBlock::new);
        block("stepped_fence", SteppedFence::new);
        block("fallen", Fallen::new);
        block("switch", Switch::new);
        block("weak", Weak::new);
        block("strong", Strong::new);
        block("flame", Flame::new);
        block("crackle", Crackle::new);
        block("half", Half::new);
        block("roof", Roof::new);
        BLOCKS.register(bus);

        ITEMS.registerItem("plain_item", Item::new);
        ITEMS.registerItem("bow", p -> new Held(p, 72000));
        ITEMS.registerItem("ten_ticks", p -> new Held(p, 10));
        ITEMS.registerItem("no_ticks", p -> new Held(p, 0));
        ITEMS.registerItem("snack", Snack::new, () -> new Item.Properties().food(new net.minecraft.world.food.FoodProperties.Builder().nutrition(4).saturationModifier(0.5F).build()));
        ITEMS.registerItem("named", Named::new, () -> new Item.Properties().durability(50));
        ITEMS.registerItem("named_literal", NamedLiteral::new);
        ITEMS.register(bus);
    }

    // ---------------- 能不能待在这里 ----------------

    static boolean floor(LevelReader level, BlockPos pos) {
        BlockPos below = pos.below();
        return level.getBlockState(below).isFaceSturdy(level, below, Direction.UP);
    }

    static class Throws extends Block {
        Throws(Properties p) {
            super(p);
        }

        @Override
        protected boolean canSurvive(BlockState state, LevelReader level, BlockPos pos) {
            throw new IllegalStateException("测试用的错误");
        }
    }

    /** 下面要是实心的面，支撑没了就没了。 */
    static class NeedsFloor extends Block {
        NeedsFloor(Properties p) {
            super(p);
        }

        @Override
        protected boolean canSurvive(BlockState state, LevelReader level, BlockPos pos) {
            return floor(level, pos);
        }

        @Override
        protected BlockState updateShape(BlockState state, LevelReader level, ScheduledTickAccess ticks, BlockPos pos, Direction direction,
                BlockPos neighbourPos, BlockState neighbour, RandomSource random) {
            return state.canSurvive(level, pos)
                    ? super.updateShape(state, level, ticks, pos, direction, neighbourPos, neighbour, random)
                    : Blocks.AIR.defaultBlockState();
        }
    }

    /** 同样的要求，但是引擎里有的类（栅栏）的子类。 */
    static class NeedsFloorFence extends FenceBlock {
        NeedsFloorFence(Properties p) {
            super(p);
        }

        @Override
        protected boolean canSurvive(BlockState state, LevelReader level, BlockPos pos) {
            return floor(level, pos);
        }
    }

    /** 只加了比较器输出的门。 */
    static class ComparatorDoor extends DoorBlock {
        ComparatorDoor(Properties p) {
            super(BlockSetType.OAK, p);
        }

        @Override
        protected boolean hasAnalogOutputSignal(BlockState state) {
            return true;
        }

        @Override
        protected int getAnalogOutputSignal(BlockState state, Level level, BlockPos pos, Direction direction) {
            return state.getValue(OPEN) ? 15 : 0;
        }
    }

    // ---------------- 能不能被顶掉 ----------------

    /** 拿着它自己、没潜行时点它，就在这一格里多一层。 */
    static class Layers extends Block {
        static final IntegerProperty COUNT = IntegerProperty.create("count", 1, 3);

        Layers(Properties p) {
            super(p);
            this.registerDefaultState(this.stateDefinition.any().setValue(COUNT, 1));
        }

        @Override
        protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
            builder.add(COUNT);
        }

        @Override
        protected boolean canBeReplaced(BlockState state, BlockPlaceContext context) {
            return context.getItemInHand().is(this.asItem()) && !context.isSecondaryUseActive() && state.getValue(COUNT) < 3;
        }

        @Override
        public BlockState getStateForPlacement(BlockPlaceContext context) {
            BlockState old = context.getLevel().getBlockState(context.getClickedPos());
            return old.is(this) ? old.setValue(COUNT, Math.min(3, old.getValue(COUNT) + 1)) : this.defaultBlockState();
        }
    }

    // ---------------- 玩家拆之前 ----------------

    /** "destroy x y z <还是不是这个方块> <是不是创造模式>"，不是创造模式时多掉一根红石火把。 */
    static class ExtraDrop extends Block {
        ExtraDrop(Properties p) {
            super(p);
        }

        @Override
        public BlockState playerWillDestroy(Level level, BlockPos pos, BlockState state, Player player) {
            say("destroy " + at(pos) + " " + level.getBlockState(pos).is(this) + " " + player.isCreative());
            if (!player.isCreative()) {
                popResource(level, pos, new ItemStack(Items.REDSTONE_TORCH));
            }
            return super.playerWillDestroy(level, pos, state, player);
        }
    }

    /** 引擎里有的类（栅栏）的子类："destroy fence x y z"。 */
    static class CountedFence extends FenceBlock {
        CountedFence(Properties p) {
            super(p);
        }

        @Override
        public BlockState playerWillDestroy(Level level, BlockPos pos, BlockState state, Player player) {
            say("destroy fence " + at(pos));
            return super.playerWillDestroy(level, pos, state, player);
        }
    }

    // ---------------- 身子在方块里 ----------------

    /** 带刺的栅栏："inside x y z <是不是客户端>"，扎 2 点血。 */
    static class BarbedFence extends FenceBlock {
        BarbedFence(Properties p) {
            super(p);
        }

        @Override
        protected void entityInside(
                BlockState state, Level level, BlockPos pos, Entity entity, InsideBlockEffectApplier effectApplier, boolean isPrecise) {
            say("inside " + at(pos) + " " + level.isClientSide());
            entity.hurt(level.damageSources().cactus(), 2.0F);
        }
    }

    // ---------------- 踩上去和摔上去 ----------------

    /** "step x y z"。 */
    static class Stepped extends Block {
        Stepped(Properties p) {
            super(p);
        }

        @Override
        public void stepOn(Level level, BlockPos pos, BlockState onState, Entity entity) {
            say("step " + at(pos));
        }
    }

    /** 台阶，下面要是实心的面。原版台阶的 updateShape 不问 canSurvive：放下以后支撑没了还在。 */
    static class NeedsFloorSlab extends net.minecraft.world.level.block.SlabBlock {
        NeedsFloorSlab(Properties p) {
            super(p);
        }

        @Override
        protected boolean canSurvive(BlockState state, LevelReader level, BlockPos pos) {
            return floor(level, pos);
        }
    }

    /** 贴着地、墙、天花板的，自己只有属性（Macaw 的火把就这样）。 */
    static class Peg extends net.minecraft.world.level.block.FaceAttachedHorizontalDirectionalBlock {
        Peg(Properties p) {
            super(p);
        }

        @Override
        protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
            builder.add(FACING, FACE);
        }
    }

    /** 碰着就扎，说 "hurt <伤没伤着>"。 */
    static class Spikes extends FenceBlock {
        Spikes(Properties p) {
            super(p);
        }

        @Override
        protected void entityInside(
                BlockState state, Level level, BlockPos pos, Entity entity, InsideBlockEffectApplier effectApplier, boolean isPrecise) {
            if (level instanceof net.minecraft.server.level.ServerLevel server) {
                say("hurt " + entity.hurtServer(server, level.damageSources().cactus(), 2.0F));
            }
        }
    }

    /** 能被顶掉的方块（草那种），自己又说不能。 */
    static class Stubborn extends Block {
        Stubborn(Properties p) {
            super(p.replaceable());
        }

        @Override
        protected boolean canBeReplaced(BlockState state, BlockPlaceContext context) {
            return false;
        }
    }

    /** "step x y z"，比一格高的。 */
    static class SteppedFence extends FenceBlock {
        SteppedFence(Properties p) {
            super(p);
        }

        @Override
        public void stepOn(Level level, BlockPos pos, BlockState onState, Entity entity) {
            say("step " + at(pos));
        }
    }

    /** 给踩着的人一个不是数的速度。 */
    static class BadStep extends Block {
        BadStep(Properties p) {
            super(p);
        }

        @Override
        public void stepOn(Level level, BlockPos pos, BlockState onState, Entity entity) {
            say("bad step");
            entity.setDeltaMovement(Double.NaN, 0.0, Double.POSITIVE_INFINITY);
        }
    }

    /** "fall x y z <距离>"，换成石头。 */
    static class Fallen extends Block {
        Fallen(Properties p) {
            super(p);
        }

        @Override
        public void fallOn(Level level, BlockState state, BlockPos pos, Entity entity, double fallDistance) {
            say("fall " + at(pos) + " " + fallDistance);
            level.setBlockAndUpdate(pos, Blocks.STONE.defaultBlockState());
        }
    }

    // ---------------- 红石信号 ----------------

    /** 空手右键开关，开着时往四周给弱信号 15。 */
    static class Switch extends Block {
        static final BooleanProperty POWERED = BlockStateProperties.POWERED;

        Switch(Properties p) {
            super(p);
            this.registerDefaultState(this.stateDefinition.any().setValue(POWERED, false));
        }

        @Override
        protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
            builder.add(POWERED);
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            level.setBlock(pos, state.cycle(POWERED), 3);
            return InteractionResult.SUCCESS;
        }

        @Override
        protected boolean isSignalSource(BlockState state) {
            return true;
        }

        @Override
        protected int getSignal(BlockState state, BlockGetter level, BlockPos pos, Direction direction) {
            return state.getValue(POWERED) ? 15 : 0;
        }
    }

    /** 往四周给弱信号 15，没有强信号。 */
    static class Weak extends Block {
        Weak(Properties p) {
            super(p);
        }

        @Override
        protected boolean isSignalSource(BlockState state) {
            return true;
        }

        @Override
        protected int getSignal(BlockState state, BlockGetter level, BlockPos pos, Direction direction) {
            return 15;
        }
    }

    /** 只朝下给强信号 15：在它下面的那一格来问时，从那一格指向这一格是朝上。 */
    static class Strong extends Block {
        Strong(Properties p) {
            super(p);
        }

        @Override
        protected boolean isSignalSource(BlockState state) {
            return true;
        }

        @Override
        protected int getDirectSignal(BlockState state, BlockGetter level, BlockPos pos, Direction direction) {
            return direction == Direction.UP ? 15 : 0;
        }
    }

    /** 引擎里有的类（楼梯）的子类，往四周给弱信号 15。 */
    static class SignalStairs extends StairBlock {
        SignalStairs(Properties p) {
            super(Blocks.STONE.defaultBlockState(), p);
        }

        @Override
        protected boolean isSignalSource(BlockState state) {
            return true;
        }

        @Override
        protected int getSignal(BlockState state, BlockGetter level, BlockPos pos, Direction direction) {
            return 15;
        }
    }

    // ---------------- 摆着时的动静 ----------------

    /** 方块中心上方 0.2 格，一颗火苗、一颗烟。 */
    static class Flame extends Block {
        Flame(Properties p) {
            super(p);
        }

        @Override
        public void animateTick(BlockState state, Level level, BlockPos pos, RandomSource random) {
            double x = pos.getX() + 0.5;
            double y = pos.getY() + 0.7;
            double z = pos.getZ() + 0.5;
            level.addParticle(ParticleTypes.FLAME, x, y, z, 0.0, 0.0, 0.0);
            level.addParticle(ParticleTypes.SMOKE, x, y, z, 0.0, 0.0, 0.0);
        }
    }

    /** 只出声：离方块原点 (0.25, 0.75, 0.5) 的地方，音量 0.5、音高 1.5。 */
    static class Crackle extends Block {
        Crackle(Properties p) {
            super(p);
        }

        @Override
        public void animateTick(BlockState state, Level level, BlockPos pos, RandomSource random) {
            level.playLocalSound(
                    pos.getX() + 0.25, pos.getY() + 0.75, pos.getZ() + 0.5, SoundEvents.LEVER_CLICK, SoundSource.BLOCKS, 0.5F, 1.5F, false);
        }
    }

    // ---------------- 遮光用自己的形状 ----------------

    /** 占下半格，别的都没重写（对照）。 */
    static class Half extends Block {
        private static final VoxelShape SHAPE = Block.box(0, 0, 0, 16, 8, 16);

        Half(Properties p) {
            super(p);
        }

        @Override
        protected VoxelShape getShape(BlockState state, BlockGetter level, BlockPos pos, CollisionContext context) {
            return SHAPE;
        }
    }

    static class Roof extends Half {
        Roof(Properties p) {
            super(p);
        }

        @Override
        protected boolean useShapeForLightOcclusion(BlockState state) {
            return true;
        }
    }

    // ---------------- 按住使用的物品 ----------------

    /** "tick <还剩几刻>"、"release <用了几刻>"（另给玩家 100 刻速度）、"finish"。 */
    static class Held extends Item {
        private final int duration;

        Held(Properties p, int duration) {
            super(p);
            this.duration = duration;
        }

        @Override
        public InteractionResult use(Level level, Player player, InteractionHand hand) {
            player.startUsingItem(hand);
            return InteractionResult.CONSUME;
        }

        @Override
        public int getUseDuration(ItemStack itemStack, LivingEntity user) {
            return this.duration;
        }

        @Override
        public void onUseTick(Level level, LivingEntity livingEntity, ItemStack itemStack, int ticksRemaining) {
            say("tick " + ticksRemaining);
        }

        @Override
        public boolean releaseUsing(ItemStack itemStack, Level level, LivingEntity entity, int remainingTime) {
            say("release " + (this.getUseDuration(itemStack, entity) - remainingTime));
            entity.addEffect(new MobEffectInstance(MobEffects.SPEED, 100));
            return true;
        }

        @Override
        public ItemStack finishUsingItem(ItemStack itemStack, Level level, LivingEntity entity) {
            say("finish");
            return itemStack;
        }
    }

    /** 食物，自己写的 use 直接开始用。 */
    static class Snack extends Item {
        Snack(Properties p) {
            super(p);
        }

        @Override
        public InteractionResult use(Level level, Player player, InteractionHand hand) {
            player.startUsingItem(hand);
            return InteractionResult.CONSUME;
        }
    }

    // ---------------- 按物品算的名字 ----------------

    /** 规格里按 CUSTOM_DATA 分，桥的物品还没有这个组件，按磨损分。 */
    static class Named extends Item {
        Named(Properties p) {
            super(p);
        }

        @Override
        public Component getName(ItemStack itemStack) {
            return Component.translatable(itemStack.getDamageValue() < 10 ? "item.rmc_test_hooks.named.fresh" : "item.rmc_test_hooks.named.worn");
        }
    }

    /** 名字不是翻译键。 */
    static class NamedLiteral extends Item {
        NamedLiteral(Properties p) {
            super(p);
        }

        @Override
        public Component getName(ItemStack itemStack) {
            return Component.literal("literal name");
        }
    }
}
