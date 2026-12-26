package rmctest.bench;

import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.core.NonNullList;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.chat.Component;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.food.FoodProperties;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BaseContainerBlockEntity;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityTicker;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.tick.PlayerTickEvent;
import net.neoforged.neoforge.registries.DeferredBlock;
import net.neoforged.neoforge.registries.DeferredHolder;
import net.neoforged.neoforge.registries.DeferredRegister;

/** 计时用的模组（tests/integration/bench_bridge.rs）：每个回调只加一个数，不写日志，量到的就是进出 JVM 和抄数据的时间。 */
@Mod("rmc_test_bench")
public class BenchMod {
    static final String ID = "rmc_test_bench";
    static final DeferredRegister.Blocks BLOCKS = DeferredRegister.createBlocks(ID);
    static final DeferredRegister.Items ITEMS = DeferredRegister.createItems(ID);
    static final DeferredRegister<BlockEntityType<?>> ENTITIES = DeferredRegister.create(Registries.BLOCK_ENTITY_TYPE, ID);

    static final DeferredBlock<Ticking> BARE = BLOCKS.registerBlock("bare", p -> new Ticking(p, false));
    static final DeferredBlock<Ticking> CHEST = BLOCKS.registerBlock("chest", p -> new Ticking(p, true));
    static final DeferredHolder<BlockEntityType<?>, BlockEntityType<Bare>> BARE_BE =
            ENTITIES.register("bare", () -> new BlockEntityType<>(Bare::new, Set.of(BARE.get())));
    static final DeferredHolder<BlockEntityType<?>, BlockEntityType<Chest>> CHEST_BE =
            ENTITIES.register("chest", () -> new BlockEntityType<>(Chest::new, Set.of(CHEST.get())));

    static long count;

    public BenchMod(IEventBus bus) {
        ITEMS.registerItem("bite", Bite::new);
        BLOCKS.register(bus);
        ITEMS.register(bus);
        ENTITIES.register(bus);
        NeoForge.EVENT_BUS.addListener((PlayerTickEvent.Post e) -> count++);
    }

    static class Bite extends Item {
        Bite(Properties p) {
            super(p.food(new FoodProperties.Builder().nutrition(4).saturationModifier(0.5F).build()));
        }

        @Override
        public ItemStack finishUsingItem(ItemStack stack, Level level, LivingEntity eater) {
            count++;
            return super.finishUsingItem(stack, level, eater);
        }
    }

    /** 没有格子的方块实体。 */
    static class Bare extends BlockEntity {
        Bare(BlockPos pos, BlockState state) {
            super(BARE_BE.get(), pos, state);
        }
    }

    /** 27 格的方块实体。 */
    static class Chest extends BaseContainerBlockEntity {
        private NonNullList<ItemStack> items = NonNullList.withSize(27, ItemStack.EMPTY);

        Chest(BlockPos pos, BlockState state) {
            super(CHEST_BE.get(), pos, state);
        }

        @Override
        protected Component getDefaultName() {
            return Component.translatable("rmc_test_bench.chest");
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
            return 27;
        }

        @Override
        protected AbstractContainerMenu createMenu(int id, Inventory inventory) {
            return null;
        }
    }

    static class Ticking extends Block implements EntityBlock {
        private final boolean chest;

        Ticking(Properties p, boolean chest) {
            super(p);
            this.chest = chest;
        }

        @Override
        public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
            return this.chest ? new Chest(pos, state) : new Bare(pos, state);
        }

        @Override
        public <T extends BlockEntity> BlockEntityTicker<T> getTicker(Level level, BlockState state, BlockEntityType<T> type) {
            return (l, pos, s, be) -> count++;
        }
    }
}
