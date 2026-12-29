package rmctest.early;

import java.util.Set;
import java.util.concurrent.CompletableFuture;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityTicker;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.event.lifecycle.FMLClientSetupEvent;
import net.neoforged.fml.event.lifecycle.FMLCommonSetupEvent;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.level.LevelEvent;
import net.neoforged.neoforge.event.tick.LevelTickEvent;
import net.neoforged.neoforge.event.tick.ServerTickEvent;
import net.neoforged.neoforge.registries.DeferredBlock;
import net.neoforged.neoforge.registries.DeferredHolder;
import net.neoforged.neoforge.registries.DeferredRegister;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/**
 * 排在 rmc_test_events 前面的模组（规格 compat-bridge-events）：启动阶段排的头一个任务抛异常（「两个模组的任务」）；
 * 每刻事件里说 {@link #FLIPPER} 上面那一格是什么（「世界走之前和之后」）。
 */
@Mod("rmc_test_early")
public class EarlyMod {
    private static final Logger LOG = LogManager.getLogger("rmc_test_early");

    private static final DeferredRegister.Blocks BLOCKS = DeferredRegister.createBlocks("rmc_test_early");
    private static final DeferredRegister<BlockEntityType<?>> BLOCK_ENTITIES = DeferredRegister.create(Registries.BLOCK_ENTITY_TYPE, "rmc_test_early");
    private static final DeferredBlock<FlipperBlock> FLIPPER = BLOCKS.registerBlock("flipper", FlipperBlock::new);
    private static final DeferredHolder<BlockEntityType<?>, BlockEntityType<Flipper>> FLIPPER_BE =
            BLOCK_ENTITIES.register("flipper", () -> new BlockEntityType<>(Flipper::new, Set.of(FLIPPER.get())));

    /** 测试把 flipper 放在这里。 */
    private static final BlockPos AT = new BlockPos(5, 64, 5);

    private static CompletableFuture<Void> broken;
    private static CompletableFuture<String> answer;

    public EarlyMod(IEventBus bus) {
        BLOCKS.register(bus);
        BLOCK_ENTITIES.register(bus);
        bus.addListener((FMLCommonSetupEvent e) -> {
            LOG.warn("@@ first setup");
            broken = e.enqueueWork(() -> {
                LOG.warn("@@ first task");
                throw new IllegalStateException("测试用的任务错误");
            });
            answer = e.enqueueWork(() -> {
                // 桥来不及替它订阅，会写一条带模组名字的警告
                NeoForge.EVENT_BUS.addListener((LevelEvent.Load l) -> {});
                return "早";
            });
            LOG.warn("@@ first queued " + broken.isDone() + " " + answer.isDone());
        });
        bus.addListener((FMLClientSetupEvent e) -> LOG.warn("@@ first client " + broken.isCompletedExceptionally() + " " + answer.join()));
        NeoForge.EVENT_BUS.addListener((ServerTickEvent.Pre e) -> around("server.pre", e.getServer().overworld()));
        NeoForge.EVENT_BUS.addListener((LevelTickEvent.Pre e) -> around("level.pre", e.getLevel()));
        NeoForge.EVENT_BUS.addListener((LevelTickEvent.Post e) -> around("level.post", e.getLevel()));
        NeoForge.EVENT_BUS.addListener((ServerTickEvent.Post e) -> around("server.post", e.getServer().overworld()));
    }

    /** "around <事件> early <上面那格>"；没放 flipper 时不说。 */
    private static void around(String event, Level level) {
        if (level.getBlockState(AT).is(FLIPPER.get())) {
            LOG.warn("@@ around " + event + " early " + level.getBlockState(AT.above()).getBlock());
        }
    }

    /** 每刻把上面一格换一次：空气换成石头，别的换成空气。 */
    static class FlipperBlock extends Block implements EntityBlock {
        FlipperBlock(Properties p) {
            super(p);
        }

        @Override
        public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
            return new Flipper(pos, state);
        }

        @Override
        public <T extends BlockEntity> BlockEntityTicker<T> getTicker(Level level, BlockState state, BlockEntityType<T> type) {
            return (l, pos, s, be) -> l.setBlock(pos.above(), (l.getBlockState(pos.above()).isAir() ? Blocks.STONE : Blocks.AIR).defaultBlockState(), 3);
        }
    }

    static class Flipper extends BlockEntity {
        Flipper(BlockPos pos, BlockState state) {
            super(FLIPPER_BE.get(), pos, state);
        }
    }
}
