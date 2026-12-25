package rmctest.lonely;

import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.registries.DeferredBlock;
import net.neoforged.neoforge.registries.DeferredHolder;
import net.neoforged.neoforge.registries.DeferredRegister;

/** 装不上的测试模组：方块 lonely 的方块实体类型只列了 listed，没列它（规格 compat-bridge-block-entities「类型没有列出方块」）。 */
@Mod("rmc_test_lonely")
public class LonelyMod {
    static final DeferredRegister.Blocks BLOCKS = DeferredRegister.createBlocks("rmc_test_lonely");
    static final DeferredRegister<BlockEntityType<?>> ENTITIES = DeferredRegister.create(Registries.BLOCK_ENTITY_TYPE, "rmc_test_lonely");

    static final DeferredBlock<Block> LISTED = BLOCKS.registerBlock("listed", Block::new);
    static final DeferredBlock<Lonely> LONELY = BLOCKS.registerBlock("lonely", Lonely::new);
    static final DeferredHolder<BlockEntityType<?>, BlockEntityType<Be>> TYPE =
            ENTITIES.register("storage",() -> new BlockEntityType<>(Be::new, Set.of(LISTED.get())));

    public LonelyMod(IEventBus bus) {
        BLOCKS.register(bus);
        ENTITIES.register(bus);
    }

    static class Be extends BlockEntity {
        Be(BlockPos pos, BlockState state) {
            super(TYPE.get(), pos, state);
        }
    }

    static class Lonely extends Block implements EntityBlock {
        Lonely(Properties p) {
            super(p);
        }

        @Override
        public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
            return new Be(pos, state);
        }
    }
}
