package net.minecraft.world.level.block.entity;

import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.rmc.Extra;

public class BlockEntityType<T extends BlockEntity> {
    private final BlockEntitySupplier<? extends T> factory;
    private final Set<Block> validBlocks;
    private Holder.Reference<BlockEntityType<?>> holder;

    public BlockEntityType(BlockEntitySupplier<? extends T> factory, Set<Block> validBlocks) {
        this.factory = factory;
        this.validBlocks = validBlocks;
    }

    /** NeoForge 加的。 */
    @Extra
    public BlockEntityType(BlockEntitySupplier<? extends T> factory, Block... validBlocks) {
        this(factory, Set.of(validBlocks));
    }

    /** 注册的时候给名字。 */
    @Extra
    public void rmcName(Identifier id) {
        this.holder = new Holder.Reference<>(ResourceKey.create(Registries.BLOCK_ENTITY_TYPE, id), this);
    }

    public T create(BlockPos worldPosition, BlockState blockState) {
        return this.factory.create(worldPosition, blockState);
    }

    public boolean isValid(BlockState state) {
        return this.validBlocks.contains(state.getBlock());
    }

    /** NeoForge 加的。 */
    @Extra
    public Set<Block> getValidBlocks() {
        return this.validBlocks;
    }

    public Holder.Reference<BlockEntityType<?>> builtInRegistryHolder() {
        return this.holder;
    }

    @SuppressWarnings("unchecked")
    public T getBlockEntity(BlockGetter level, BlockPos pos) {
        BlockEntity entity = level.getBlockEntity(pos);
        return entity != null && entity.getType() == this ? (T) entity : null;
    }

    @Override
    public String toString() {
        return this.holder == null ? "没注册的方块实体类型" : this.holder.key().identifier().toString();
    }

    @FunctionalInterface
    public interface BlockEntitySupplier<T extends BlockEntity> {
        T create(BlockPos worldPosition, BlockState blockState);
    }
}
