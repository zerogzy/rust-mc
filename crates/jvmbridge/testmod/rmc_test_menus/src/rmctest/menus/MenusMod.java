package rmctest.menus;

import java.util.List;
import java.util.Set;
import java.util.function.Function;
import java.util.function.Supplier;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.NonNullList;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.util.RandomSource;
import net.minecraft.world.Container;
import net.minecraft.world.ContainerHelper;
import net.minecraft.world.Containers;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.SimpleContainer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.MobCategory;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ChestMenu;
import net.minecraft.world.inventory.ContainerLevelAccess;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.ScheduledTickAccess;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BaseContainerBlockEntity;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityTicker;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.storage.ValueOutput;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.BlockHitResult;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.capabilities.Capabilities;
import net.neoforged.neoforge.capabilities.RegisterCapabilitiesEvent;
import net.neoforged.neoforge.client.event.RegisterMenuScreensEvent;
import net.neoforged.neoforge.registries.DeferredBlock;
import net.neoforged.neoforge.registries.DeferredHolder;
import net.neoforged.neoforge.registries.DeferredRegister;
import net.neoforged.neoforge.transfer.ResourceHandler;
import net.neoforged.neoforge.transfer.item.ItemResource;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/**
 * 兼容桥方块实体、菜单、座位的测试模组：规格 compat-bridge-block-entities、compat-bridge-menus、compat-bridge-seats 的场景里点名的方块。
 * 说的话都是日志里 "@@ " 后面的一行。手拿下面这些东西右键方块，做的事写在各个方块上。
 */
@Mod("rmc_test_menus")
public class MenusMod {
    static final String ID = "rmc_test_menus";
    static final Logger LOG = LogManager.getLogger(ID);
    static final DeferredRegister.Blocks BLOCKS = DeferredRegister.createBlocks(ID);
    static final DeferredRegister.Items ITEMS = DeferredRegister.createItems(ID);
    static final DeferredRegister<BlockEntityType<?>> ENTITIES =DeferredRegister.create(Registries.BLOCK_ENTITY_TYPE, ID);
    static final DeferredRegister<MenuType<?>> MENUS = DeferredRegister.create(Registries.MENU, ID);
    static final DeferredRegister<EntityType<?>> SEATS = DeferredRegister.create(Registries.ENTITY_TYPE, ID);

    static void say(String text) {
        LOG.warn("@@ " + text);
    }

    static <B extends Block> DeferredBlock<B> block(String name, Function<BlockBehaviour.Properties, B> make) {
        return BLOCKS.registerBlock(name, make);
    }

    static <T extends BlockEntity> DeferredHolder<BlockEntityType<?>, BlockEntityType<T>> type(
            String name, BlockEntityType.BlockEntitySupplier<T> make, Supplier<Set<Block>> blocks) {
        return ENTITIES.register(name, () -> new BlockEntityType<>(make, blocks.get()));
    }

    static <T extends AbstractContainerMenu> DeferredHolder<MenuType<?>, MenuType<T>> menu(String name, MenuType.MenuSupplier<T> make) {
        return MENUS.register(name, () -> new MenuType<>(make, FeatureFlags.VANILLA_SET));
    }

    // ---- 方块 ----

    /** 列在 bin 的类型里，但不是 EntityBlock。 */
    static final DeferredBlock<Block> PLAIN = block("plain", Block::new);
    static final DeferredBlock<BinBlock> BIN = block("bin", BinBlock::new);
    static final DeferredBlock<ClockBlock> CLOCK = block("clock", ClockBlock::new);
    static final DeferredBlock<BadClockBlock> BAD_CLOCK = block("bad_clock", BadClockBlock::new);
    static final DeferredBlock<MeterBlock> METER = block("meter", MeterBlock::new);
    static final DeferredBlock<OldMeterBlock> OLD_METER = block("old_meter", OldMeterBlock::new);
    static final DeferredBlock<StoreBlock> CRATE = block("crate", p -> new StoreBlock(p, (pos, state) -> new Store(MenusMod.CRATE_BE.get(), pos, state, 27, "crate")));
    static final DeferredBlock<StoreBlock> NO_MENU = block("no_menu", p -> new StoreBlock(p, (pos, state) -> new Store(MenusMod.STORE_BE.get(), pos, state, 9, "none")));
    static final DeferredBlock<StoreBlock> NO_SCREEN = block("no_screen", p -> new StoreBlock(p, (pos, state) -> new Store(MenusMod.STORE_BE.get(), pos, state, 9, "no_screen")));
    static final DeferredBlock<StoreBlock> BAD_MOVE = block("bad_move", p -> new StoreBlock(p, (pos, state) -> new Store(MenusMod.STORE_BE.get(), pos, state, 9, "bad_move")));
    static final DeferredBlock<StoreBlock> BAD_SCREEN = block("bad_screen", p -> new StoreBlock(p, (pos, state) -> new Store(MenusMod.STORE_BE.get(), pos, state, 9, "bad_screen")));
    static final DeferredBlock<StoreBlock> ODD_SCREEN = block("odd_screen", p -> new StoreBlock(p, (pos, state) -> new Store(MenusMod.STORE_BE.get(), pos, state, 9, "odd_screen")));
    static final DeferredBlock<BadItemsBlock> BAD_ITEMS = block("bad_items", BadItemsBlock::new);
    static final DeferredBlock<LifecycleChestBlock> LIFECYCLE_CHEST = block("lifecycle_chest", LifecycleChestBlock::new);
    static final DeferredBlock<StoolBlock> STOOL =block("stool", p -> new StoolBlock(p, () -> MenusMod.SEAT.get()));
    static final DeferredBlock<StoolBlock> BAD_STOOL = block("bad_stool", p -> new StoolBlock(p, () -> MenusMod.BAD_SEAT.get()));
    static final DeferredBlock<StoolBlock> MOB_STOOL = block("mob_stool", p -> new StoolBlock(p, () -> MenusMod.MOB.get()));

    // ---- 类型 ----

    static final DeferredHolder<BlockEntityType<?>, BlockEntityType<Bin>> BIN_BE = type("bin", Bin::new, () -> Set.of(BIN.get(), PLAIN.get()));
    static final DeferredHolder<BlockEntityType<?>, BlockEntityType<Clock>> CLOCK_BE = type("clock", Clock::new, () -> Set.of(CLOCK.get()));
    static final DeferredHolder<BlockEntityType<?>, BlockEntityType<Store>> CRATE_BE =
            type("crate", (pos, state) -> new Store(MenusMod.CRATE_BE.get(), pos, state, 27, "crate"), () -> Set.of(CRATE.get()));
    static final DeferredHolder<BlockEntityType<?>, BlockEntityType<LifecycleChest>> LIFECYCLE_CHEST_BE =
            type("lifecycle_chest", LifecycleChest::new, () -> Set.of(LIFECYCLE_CHEST.get()));
    static final DeferredHolder<BlockEntityType<?>, BlockEntityType<Store>> STORE_BE =
            type("store", (pos, state) -> new Store(MenusMod.STORE_BE.get(), pos, state, 9, "none"),
                    () -> Set.of(BAD_CLOCK.get(), METER.get(), OLD_METER.get(), NO_MENU.get(), NO_SCREEN.get(), BAD_MOVE.get(), BAD_SCREEN.get(), ODD_SCREEN.get(), BAD_ITEMS.get()));

    static final DeferredHolder<MenuType<?>, MenuType<BinMenu>> BIN_MENU =
            menu("bin", (id, inventory) -> new BinMenu(id, inventory, new SimpleContainer(9), ContainerLevelAccess.NULL));
    static final DeferredHolder<MenuType<?>, MenuType<StoreMenu>> NO_SCREEN_MENU = storeMenu("no_screen");
    static final DeferredHolder<MenuType<?>, MenuType<StoreMenu>> BAD_MOVE_MENU = storeMenu("bad_move");
    static final DeferredHolder<MenuType<?>, MenuType<StoreMenu>> BAD_SCREEN_MENU = storeMenu("bad_screen");
    static final DeferredHolder<MenuType<?>, MenuType<StoreMenu>> ODD_SCREEN_MENU = storeMenu("odd_screen");

    static final DeferredHolder<EntityType<?>, EntityType<Seat>> SEAT = seat("seat", Seat::new);
    static final DeferredHolder<EntityType<?>, EntityType<BadSeat>> BAD_SEAT = seat("bad_seat", BadSeat::new);
    static final DeferredHolder<EntityType<?>, EntityType<Mob>> MOB = seat("mob", Mob::new);

    static DeferredHolder<MenuType<?>, MenuType<StoreMenu>> storeMenu(String name) {
        return menu(name, (id, inventory) -> new StoreMenu(menuOf(name), id, inventory, new SimpleContainer(9)));
    }

    static MenuType<StoreMenu> menuOf(String name) {
        return switch (name) {
            case "no_screen" -> NO_SCREEN_MENU.get();
            case "bad_move" -> BAD_MOVE_MENU.get();
            case "bad_screen" -> BAD_SCREEN_MENU.get();
            default -> ODD_SCREEN_MENU.get();
        };
    }

    static <T extends Entity> DeferredHolder<EntityType<?>, EntityType<T>> seat(String name, EntityType.EntityFactory<T> make) {
        ResourceKey<EntityType<?>> key = ResourceKey.create(Registries.ENTITY_TYPE, Identifier.fromNamespaceAndPath(ID, name));
        return SEATS.register(name, () -> EntityType.Builder.of(make, MobCategory.MISC).sized(0.0F, 0.0F).build(key));
    }

    public MenusMod(IEventBus bus) {
        // 只有 clock 要让玩家放
        ITEMS.registerSimpleBlockItem("clock", CLOCK);
        BLOCKS.register(bus);
        ITEMS.register(bus);
        ENTITIES.register(bus);
        MENUS.register(bus);
        SEATS.register(bus);
        bus.addListener((RegisterCapabilitiesEvent e) -> {
            e.registerBlockEntity(Capabilities.Item.BLOCK, BIN_BE.get(), (be, side) -> new OwnHandler());
            e.registerBlockEntity(Capabilities.Item.BLOCK, CLOCK_BE.get(), (be, side) -> new OwnHandler());
        });
        bus.addListener((RegisterMenuScreensEvent e) -> {
            e.register(BIN_MENU.get(), BinScreen::new);
            e.register(BAD_MOVE_MENU.get(), StoreScreen::new);
            e.register(BAD_SCREEN_MENU.get(), BadScreen::new);
            e.register(ODD_SCREEN_MENU.get(), OddScreen::new);
        });
    }

    /** 自己写的处理器，里面什么都没有。 */
    static class OwnHandler implements ResourceHandler<ItemResource> {
        @Override
        public int size() {
            return 0;
        }

        @Override
        public ItemResource getResource(int index) {
            return ItemResource.EMPTY;
        }

        @Override
        public long getAmountAsLong(int index) {
            return 0;
        }

        @Override
        public long getCapacityAsLong(int index, ItemResource resource) {
            return 0;
        }

        @Override
        public boolean isValid(int index, ItemResource resource) {
            return false;
        }
    }

    // ---- 带格子的 ----

    interface MakeStore {
        Store make(BlockPos pos, BlockState state);
    }

    /** 几格东西；menu 决定打开什么。 */
    static class Store extends BaseContainerBlockEntity {
        private NonNullList<ItemStack> items;
        final String menu;

        Store(BlockEntityType<?> type, BlockPos pos, BlockState state, int size, String menu) {
            super(type, pos, state);
            this.items = NonNullList.withSize(size, ItemStack.EMPTY);
            this.menu = menu;
        }

        @Override
        protected Component getDefaultName() {
            return Component.translatable("rmc_test_menus.container." + this.menu);
        }

        @Override
        protected NonNullList<ItemStack> getItems() {
            return this.items;
        }

        @Override
        protected void setItems(NonNullList<ItemStack> items) {
            this.items = items;
        }

        @Override
        public int getContainerSize() {
            return this.items.size();
        }

        @Override
        protected void loadAdditional(ValueInput input) {
            super.loadAdditional(input);
            ContainerHelper.loadAllItems(input, this.items);
        }

        @Override
        protected void saveAdditional(ValueOutput output) {
            super.saveAdditional(output);
            ContainerHelper.saveAllItems(output, this.items);
        }

        @Override
        protected AbstractContainerMenu createMenu(int id, Inventory inventory) {
            return switch (this.menu) {
                case "none" -> null;
                case "crate" -> ChestMenu.threeRows(id, inventory, this);
                default -> new StoreMenu(menuOf(this.menu), id, inventory, this);
            };
        }
    }

    /** 右键打开自己的界面。 */
    static class StoreBlock extends Block implements EntityBlock {
        private final MakeStore make;

        StoreBlock(Properties p, MakeStore make) {
            super(p);
            this.make = make;
        }

        @Override
        public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
            return this.make.make(pos, state);
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            if (level.getBlockEntity(pos) instanceof MenuProvider m) {
                player.openMenu(m);
            }
            return InteractionResult.SUCCESS;
        }
    }

    /** 27 格，记录移除回调和这个 Java 对象本身的读次数。 */
    static class LifecycleChest extends Store {
        int reads;

        LifecycleChest(BlockPos pos, BlockState state) {
            super(LIFECYCLE_CHEST_BE.get(), pos, state, 27, "crate");
        }

        @Override
        public void setRemoved() {
            super.setRemoved();
            say("箱子已移除");
        }
    }

    /** 空手读取第一格，剪刀换成计时方块，上方放石头时试着在只读回调里读取自己。 */
    static class LifecycleChestBlock extends StoreBlock {
        LifecycleChestBlock(Properties p) {
            super(p, LifecycleChest::new);
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            LifecycleChest chest = (LifecycleChest) level.getBlockEntity(pos);
            chest.reads++;
            say("箱子读到 " + chest.getItem(0).getCount() + " 个，第 " + chest.reads + " 次");
            return InteractionResult.SUCCESS;
        }

        @Override
        protected InteractionResult useItemOn(
                ItemStack held, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand, BlockHitResult hit) {
            if (!held.is(Items.SHEARS)) {
                return InteractionResult.TRY_WITH_EMPTY_HAND;
            }
            if (level.getBlockEntity(pos) instanceof LifecycleChest) {
                level.setBlockAndUpdate(pos, CLOCK.get().defaultBlockState());
            }
            return InteractionResult.SUCCESS;
        }

        @Override
        protected BlockState updateShape(BlockState state, LevelReader level, ScheduledTickAccess ticks, BlockPos pos,
                Direction direction, BlockPos neighbor, BlockState neighborState, RandomSource random) {
            if (direction == Direction.UP && neighborState.getBlock() == Blocks.STONE) {
                say(level.getBlockEntity(pos) == null ? "只读回调没有读到箱子" : "只读回调读到了箱子");
            }
            return state;
        }
    }

    /** 9 格；{@link #fail} 以后第一次 getItems 抛 IllegalStateException，再往后照常。 */
    static class BadItems extends Store {
        boolean fail;

        BadItems(BlockPos pos, BlockState state) {
            super(STORE_BE.get(), pos, state, 9, "none");
        }

        @Override
        protected NonNullList<ItemStack> getItems() {
            if (this.fail) {
                this.fail = false;
                throw new IllegalStateException("bad items");
            }
            return super.getItems();
        }
    }

    /**
     * 手拿木棍右键，说 "bad_items 5"（第 0 格几个）；空手右键，这次回调结束、写回格子时抛异常。空手是右键的最后一次回调，后面没有
     * 别的回调替它收拾。
     */
    static class BadItemsBlock extends StoreBlock {
        BadItemsBlock(Properties p) {
            super(p, BadItems::new);
        }

        @Override
        protected InteractionResult useItemOn(
                ItemStack held, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand, BlockHitResult hit) {
            if (!held.is(Items.STICK)) {
                return super.useItemOn(held, state, level, pos, player, hand, hit);
            }
            say("bad_items " + ((BadItems) level.getBlockEntity(pos)).getItem(0).getCount());
            return InteractionResult.SUCCESS;
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            ((BadItems) level.getBlockEntity(pos)).fail = true;
            return InteractionResult.SUCCESS;
        }
    }

    /** 9 格，打开、关上时说 "bin open"、"bin close"。 */
    static class Bin extends Store {
        Bin(BlockPos pos, BlockState state) {
            super(BIN_BE.get(), pos, state, 9, "bin");
        }

        @Override
        public void startOpen(net.minecraft.world.entity.ContainerUser user) {
            say("bin open");
        }

        @Override
        public void stopOpen(net.minecraft.world.entity.ContainerUser user) {
            say("bin close");
        }

        @Override
        protected AbstractContainerMenu createMenu(int id, Inventory inventory) {
            return new BinMenu(id, inventory, this, ContainerLevelAccess.create(this.level, this.worldPosition));
        }
    }

    /**
     * 空手右键打开菜单。手拿：
     * 木棍，说 "bin 0:minecraft:cobblestone*5 3:…"（只有不空的格子，空的箱子是 "bin"）；
     * 碗，从第 0 格拿走 2 个放进第 8 格；
     * 钻石，把第 0 格整叠挪到第 1 格；
     * 剪刀，先 Containers.dropContents，再把这一格换成空气。
     */
    static class BinBlock extends StoreBlock {
        BinBlock(Properties p) {
            super(p, Bin::new);
        }

        @Override
        protected InteractionResult useItemOn(
                ItemStack held, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand, BlockHitResult hit) {
            Container c = (Container) level.getBlockEntity(pos);
            if (held.is(Items.STICK)) {
                StringBuilder s = new StringBuilder("bin");
                for (int i = 0; i < c.getContainerSize(); i++) {
                    if (!c.getItem(i).isEmpty()) {
                        s.append(' ').append(i).append(':').append(c.getItem(i).getItem()).append('*').append(c.getItem(i).getCount());
                    }
                }
                say(s.toString());
            } else if (held.is(Items.BOWL)) {
                c.setItem(8, c.removeItem(0, 2));
            } else if (held.is(Items.DIAMOND)) {
                c.setItem(1, c.removeItemNoUpdate(0));
            } else if (held.is(Items.SHEARS)) {
                Containers.dropContents(level, pos, c);
                level.setBlockAndUpdate(pos, Blocks.AIR.defaultBlockState());
            } else {
                return InteractionResult.TRY_WITH_EMPTY_HAND;
            }
            return InteractionResult.SUCCESS;
        }
    }

    // ---- 每刻 ----

    /** 每刻 ticks 和 loose 加 1，每 5 刻 setChanged 一次；loose 不存。 */
    static class Clock extends BlockEntity {
        int ticks;
        int loose;
        String label = "new";
        int deep;

        Clock(BlockPos pos, BlockState state) {
            super(CLOCK_BE.get(), pos, state);
        }

        static void tick(Level level, BlockPos pos, BlockState state, Clock c) {
            c.ticks++;
            c.loose++;
            if (c.ticks % 5 == 0) {
                c.setChanged();
            }
        }

        @Override
        protected void loadAdditional(ValueInput input) {
            super.loadAdditional(input);
            this.ticks = input.getIntOr("ticks", 0);
            this.label = input.getStringOr("label", "missing");
            this.deep = input.childOrEmpty("more").getIntOr("deep", -1);
        }

        @Override
        protected void saveAdditional(ValueOutput output) {
            super.saveAdditional(output);
            output.putInt("ticks", this.ticks);
            output.putString("label", this.label);
            output.child("more").putInt("deep", this.deep);
        }
    }

    /**
     * 手拿木棍右键，说 "clock ticks=1 loose=1 label=new deep=0"；手拿碗右键，label 换成 "改过 \"的\""、deep 换成 42，并 setChanged。
     */
    static class ClockBlock extends Block implements EntityBlock {
        ClockBlock(Properties p) {
            super(p);
        }

        @Override
        public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
            return new Clock(pos, state);
        }

        @Override
        @SuppressWarnings("unchecked")
        public <T extends BlockEntity> BlockEntityTicker<T> getTicker(Level level, BlockState state, BlockEntityType<T> type) {
            return type == CLOCK_BE.get() ? (BlockEntityTicker<T>) (BlockEntityTicker<Clock>) Clock::tick : null;
        }

        @Override
        protected InteractionResult useItemOn(
                ItemStack held, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand, BlockHitResult hit) {
            Clock c = (Clock) level.getBlockEntity(pos);
            if (held.is(Items.STICK)) {
                say("clock ticks=" + c.ticks + " loose=" + c.loose + " label=" + c.label + " deep=" + c.deep);
            } else if (held.is(Items.BOWL)) {
                c.label = "改过 \"的\"";
                c.deep = 42;
                c.setChanged();
            }
            return InteractionResult.SUCCESS;
        }
    }

    /** 每刻先把第 0 格的一个挪到第 1 格，再抛 IllegalStateException。第 1 格只能是空的或同一种东西。 */
    static class BadClockBlock extends Block implements EntityBlock {
        BadClockBlock(Properties p) {
            super(p);
        }

        @Override
        public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
            return new Store(STORE_BE.get(), pos, state, 9, "none");
        }

        @Override
        public <T extends BlockEntity> BlockEntityTicker<T> getTicker(Level level, BlockState state, BlockEntityType<T> type) {
            return (l, pos, s, be) -> {
                Store c = (Store) be;
                ItemStack one = c.removeItem(0, 1);
                if (!one.isEmpty()) {
                    one.grow(c.getItem(1).getCount());
                    c.setItem(1, one);
                }
                throw new IllegalStateException("bad clock");
            };
        }
    }

    // ---- 比较器 ----

    /** 26.3 的四个参数：第 0 格的数量。 */
    static class MeterBlock extends Block implements EntityBlock {
        MeterBlock(Properties p) {
            super(p);
        }

        @Override
        public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
            return new Store(STORE_BE.get(), pos, state, 9, "none");
        }

        @Override
        protected boolean hasAnalogOutputSignal(BlockState state) {
            return true;
        }

        @Override
        protected int getAnalogOutputSignal(BlockState state, Level level, BlockPos pos, Direction direction) {
            return ((Container) level.getBlockEntity(pos)).getItem(0).getCount();
        }
    }

    /** 旧的三个参数：26.3 不会调。 */
    static class OldMeterBlock extends Block implements EntityBlock {
        OldMeterBlock(Properties p) {
            super(p);
        }

        @Override
        public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
            return new Store(STORE_BE.get(), pos, state, 9, "none");
        }

        @Override
        protected boolean hasAnalogOutputSignal(BlockState state) {
            return true;
        }

        public int getAnalogOutputSignal(BlockState state, Level level, BlockPos pos) {
            return 15;
        }
    }

    // ---- 菜单 ----

    /** 容器 3×3 在 (62, 17)，第 7 格最多 1 个，第 8 格只收圆石；Shift 点容器倒着搬到玩家，点玩家顺着搬到容器第 0 到 7 格。 */
    static class BinMenu extends AbstractContainerMenu {
        private final Container container;
        private final ContainerLevelAccess access;

        BinMenu(int id, Inventory inventory, Container container, ContainerLevelAccess access) {
            super(BIN_MENU.get(), id);
            checkContainerSize(container, 9);
            this.container = container;
            this.access = access;
            container.startOpen(inventory.player);
            for (int i = 0; i < 9; i++) {
                int slot = i;
                this.addSlot(new Slot(container, i, 62 + i % 3 * 18, 17 + i / 3 * 18) {
                    @Override
                    public boolean mayPlace(ItemStack stack) {
                        return slot != 8 || stack.is(Items.COBBLESTONE);
                    }

                    @Override
                    public int getMaxStackSize() {
                        return slot == 7 ? 1 : super.getMaxStackSize();
                    }
                });
            }
            this.addStandardInventorySlots(inventory, 8, 84);
        }

        @Override
        public ItemStack quickMoveStack(Player player, int index) {
            Slot slot = this.slots.get(index);
            if (!slot.hasItem()) {
                return ItemStack.EMPTY;
            }
            ItemStack stack = slot.getItem();
            ItemStack before = stack.copy();
            if (index < 9 ? !this.moveItemStackTo(stack, 9, 45, true) : !this.moveItemStackTo(stack, 0, 8, false)) {
                return ItemStack.EMPTY;
            }
            if (stack.isEmpty()) {
                slot.setByPlayer(ItemStack.EMPTY);
            } else {
                slot.setChanged();
            }
            return before;
        }

        @Override
        public boolean stillValid(Player player) {
            return stillValid(this.access, player, BIN.get());
        }

        @Override
        public void removed(Player player) {
            super.removed(player);
            this.container.stopOpen(player);
        }
    }

    /** 9 格一排加玩家物品栏；quickMoveStack 先清空点的格子再抛 IllegalStateException。 */
    static class StoreMenu extends AbstractContainerMenu {
        private final Container container;

        StoreMenu(MenuType<?> type, int id, Inventory inventory, Container container) {
            super(type, id);
            this.container = container;
            for (int i = 0; i < 9; i++) {
                this.addSlot(new Slot(container, i, 8 + i * 18, 18));
            }
            this.addStandardInventorySlots(inventory, 8, 84);
        }

        @Override
        public ItemStack quickMoveStack(Player player, int index) {
            this.slots.get(index).set(ItemStack.EMPTY);
            throw new IllegalStateException("bad move");
        }

        @Override
        public boolean stillValid(Player player) {
            return this.container.stillValid(player);
        }
    }

    // ---- 界面 ----

    static final Identifier BACKGROUND = Identifier.fromNamespaceAndPath(ID, "textures/gui/bin.png");

    /** 176×166：背景，(8, 6) 处不透明的标题（0xFF404040，没有阴影），格子，窗口里 (界面 x + 10, 界面 y + 70) 处 20×5 的 0xFF112233 色块。 */
    static class BinScreen extends AbstractContainerScreen<BinMenu> {
        BinScreen(BinMenu menu, Inventory inventory, Component title) {
            super(menu, inventory, title, 176, 166);
        }

        @Override
        public void extractContents(GuiGraphicsExtractor g, int mouseX, int mouseY, float a) {
            g.blit(RenderPipelines.GUI_TEXTURED, BACKGROUND, this.leftPos, this.topPos, 0.0F, 0.0F, this.imageWidth, this.imageHeight, 256, 256);
            super.extractContents(g, mouseX, mouseY, a);
            g.fill(this.leftPos + 10, this.topPos + 70, this.leftPos + 30, this.topPos + 75, 0xFF112233);
        }

        @Override
        protected void extractLabels(GuiGraphicsExtractor g, int xm, int ym) {
            g.text(this.font, this.title, 8, 6, 0xFF404040, false);
        }
    }

    /** 背景加原版的两行字。 */
    static class StoreScreen extends AbstractContainerScreen<StoreMenu> {
        StoreScreen(StoreMenu menu, Inventory inventory, Component title) {
            super(menu, inventory, title, 176, 166);
        }

        @Override
        public void extractContents(GuiGraphicsExtractor g, int mouseX, int mouseY, float a) {
            g.blit(RenderPipelines.GUI_TEXTURED, BACKGROUND, this.leftPos, this.topPos, 0.0F, 0.0F, this.imageWidth, this.imageHeight, 256, 256);
            super.extractContents(g, mouseX, mouseY, a);
        }
    }

    /** 画完背景就抛。 */
    static class BadScreen extends StoreScreen {
        BadScreen(StoreMenu menu, Inventory inventory, Component title) {
            super(menu, inventory, title);
        }

        @Override
        protected void extractLabels(GuiGraphicsExtractor g, int xm, int ym) {
            throw new IllegalStateException("bad screen");
        }
    }

    /** 不画原版那两行字；用 4210752（透明度是 0）画 "ghost"，用不透明的白色画 "solid"，再调没接的 GuiGraphicsExtractor.item。 */
    static class OddScreen extends StoreScreen {
        OddScreen(StoreMenu menu, Inventory inventory, Component title) {
            super(menu, inventory, title);
        }

        @Override
        protected void extractLabels(GuiGraphicsExtractor g, int xm, int ym) {
            g.text(this.font, "ghost", 8, 6, 4210752, false);
            g.text(this.font, "solid", 8, 16, 0xFFFFFFFF, false);
            g.item(new ItemStack(Items.STICK), 8, 26);
        }
    }

    // ---- 座位 ----

    /** 没有乘客、那一格是空气时移除自己。 */
    static class Seat extends Entity {
        Seat(EntityType<?> type, Level level) {
            super(type, level);
        }

        @Override
        public void tick() {
            super.tick();
            if (this.getPassengers().isEmpty() || this.level().getBlockState(this.blockPosition()).isAir()) {
                this.remove(RemovalReason.DISCARDED);
            }
        }
    }

    static class BadSeat extends Entity {
        BadSeat(EntityType<?> type, Level level) {
            super(type, level);
        }

        @Override
        public void tick() {
            throw new IllegalStateException("bad seat");
        }
    }

    static class Mob extends LivingEntity {
        Mob(EntityType<? extends Mob> type, Level level) {
            super(type, level);
        }

        @Override
        public float getHealth() {
            return 1.0F;
        }
    }

    /**
     * 右键在 (x + 0.5, y + 0.7, z + 0.5) 加一个实体，让玩家骑上去，返回 SUCCESS；那一格已经有同一种的就什么都不做，也返回 SUCCESS。
     * 手拿木棍右键，说 "seats=1 passengers=1"（这一格里 Seat 和 BadSeat 的个数、乘客一共几个）。
     */
    static class StoolBlock extends Block {
        private final Supplier<EntityType<? extends Entity>> type;

        StoolBlock(Properties p, Supplier<EntityType<? extends Entity>> type) {
            super(p);
            this.type = type;
        }

        private static List<Entity> seats(Level level, BlockPos pos) {
            return level.getEntitiesOfClass(Entity.class, new AABB(pos)).stream().filter(e -> e instanceof Seat || e instanceof BadSeat).toList();
        }

        @Override
        protected InteractionResult useItemOn(
                ItemStack held, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand, BlockHitResult hit) {
            if (!held.is(Items.STICK)) {
                return InteractionResult.TRY_WITH_EMPTY_HAND;
            }
            List<Entity> all = seats(level, pos);
            say("seats=" + all.size() + " passengers=" + all.stream().mapToInt(e -> e.getPassengers().size()).sum());
            return InteractionResult.SUCCESS;
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            if (level instanceof ServerLevel server && seats(level, pos).isEmpty()) {
                Entity e = this.type.get().create(server, null);
                e.setPos(pos.getX() + 0.5, pos.getY() + 0.7, pos.getZ() + 0.5);
                if (level.addFreshEntity(e)) {
                    player.startRiding(e);
                }
            }
            return InteractionResult.SUCCESS;
        }
    }
}
