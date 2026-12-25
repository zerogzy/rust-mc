package rmc.bridge;

import java.util.ArrayList;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.Container;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BaseContainerBlockEntity;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityTicker;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;

/** 一个模组的方块实体类型，换成引擎要的数（compat-bridge-3 design.md D2）：哪个方块带哪种，问方块自己。 */
final class BlockEntityDefs {
    /** 引擎的箱子界面最多 6 排。 */
    private static final int MOST = 54;

    private static final class Def {
        final String path;
        final String title;
        final int slots;
        final boolean container;
        boolean ticker;
        final List<Block> blocks = new ArrayList<>();

        Def(String path, String title, int slots, boolean container) {
            this.path = path;
            this.title = title;
            this.slots = slots;
            this.container = container;
        }
    }

    private final List<Def> defs;

    private BlockEntityDefs(List<Def> defs) {
        this.defs = defs;
    }

    static BlockEntityDefs prepare(String modId, ModLoading.Content c) {
        Map<BlockEntityType<?>, String> paths = new IdentityHashMap<>();
        c.blockEntities().forEach((path, type) -> paths.put(type, path));
        Map<BlockEntityType<?>, Def> defs = new IdentityHashMap<>();
        List<Def> order = new ArrayList<>();
        c.blocks().forEach((name, block) -> {
            if (!(block instanceof EntityBlock e)) {
                return;
            }
            BlockState state = block.defaultBlockState();
            BlockEntity be = e.newBlockEntity(BlockPos.ZERO, state);
            if (be == null) {
                return;
            }
            String path = paths.get(be.getType());
            if (path == null) {
                throw new IllegalStateException("方块 " + name + " 的方块实体类型 " + be.getType() + " 不是这个模组注册的，兼容桥还不支持");
            }
            Def d = defs.get(be.getType());
            if (d == null) {
                d = def(modId, path, be);
                defs.put(be.getType(), d);
                order.add(d);
            } else if (d.container && round(be.rmcSize()) != d.slots) {
                throw new IllegalStateException("方块实体类型 " + be.getType() + " 在不同的方块上格子数不一样，兼容桥还不支持");
            }
            d.ticker |= ticker(e, state, be) != null;
            d.blocks.add(block);
        });
        return new BlockEntityDefs(order);
    }

    private static Def def(String modId, String path, BlockEntity be) {
        boolean container = be instanceof Container;
        int slots = container ? round(be.rmcSize()) : 9;
        if (slots > MOST) {
            throw new IllegalStateException("方块实体类型 " + be.getType() + " 有 " + be.rmcSize() + " 格，引擎最多 " + MOST + " 格");
        }
        if (container && slots != be.rmcSize()) {
            Native.log(1, "模组 " + modId + " 的方块实体类型 " + be.getType() + " 有 " + be.rmcSize() + " 格，引擎里是 " + slots + " 格，多出来的只有漏斗用得到");
        }
        Component title = be instanceof BaseContainerBlockEntity b ? b.rmcDefaultName() : be instanceof MenuProvider m ? m.getDisplayName() : null;
        return new Def(path, title == null ? "" : Commit.title(title), slots, container);
    }

    /** 进到 9 的倍数，至少 9。 */
    private static int round(int slots) {
        return Math.max(9, (slots + 8) / 9 * 9);
    }

    @SuppressWarnings("unchecked")
    private static <T extends BlockEntity> BlockEntityTicker<T> ticker(EntityBlock block, BlockState state, T be) {
        return block.getTicker(ServerLevel.INSTANCE, state, (BlockEntityType<T>) be.getType());
    }

    /** 方块注册完以后调；bases 是各个方块的第一个状态。 */
    void commit(Map<Block, Integer> bases) {
        for (Def d : this.defs) {
            int[] blocks = d.blocks.stream().map(bases::get).filter(b -> b != null).mapToInt(Integer::intValue).toArray();
            Native.registerBlockEntity(d.path, d.title, d.slots, d.container, d.ticker, blocks);
        }
    }
}
