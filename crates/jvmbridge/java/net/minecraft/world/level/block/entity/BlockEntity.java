package net.minecraft.world.level.block.entity;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.TypedInstance;
import net.minecraft.world.Container;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.storage.ValueOutput;
import net.rmc.Extra;
import rmc.bridge.BlockEntities;

/** 引擎里那一份的副本，由 {@link BlockEntities} 按位置缓存、抄进抄出（compat-bridge-3 design.md D3）。 */
public abstract class BlockEntity implements TypedInstance<BlockEntityType<?>> {
    private final BlockEntityType<?> type;
    protected Level level;
    protected final BlockPos worldPosition;
    protected boolean remove;
    private BlockState blockState;

    public BlockEntity(BlockEntityType<?> type, BlockPos worldPosition, BlockState blockState) {
        this.type = type;
        this.worldPosition = worldPosition.immutable();
        this.validateBlockState(blockState);
        this.blockState = blockState;
    }

    private void validateBlockState(BlockState blockState) {
        if (!this.isValidBlockState(blockState)) {
            throw new IllegalStateException(
                    "Invalid block entity " + this.getNameForReporting() + " state at " + this.worldPosition + ", got " + blockState);
        }
    }

    public boolean isValidBlockState(BlockState blockState) {
        return this.type.isValid(blockState);
    }

    public Level getLevel() {
        return this.level;
    }

    public void setLevel(Level level) {
        this.level = level;
    }

    public boolean hasLevel() {
        return this.level != null;
    }

    protected void loadAdditional(ValueInput input) {}

    public final void loadCustomOnly(ValueInput input) {
        this.loadAdditional(input);
    }

    protected void saveAdditional(ValueOutput output) {}

    public void saveCustomOnly(ValueOutput output) {
        this.saveAdditional(output);
    }

    /** 真的存、通知比较器在这次回调结束的时候。 */
    public void setChanged() {
        if (this.level != null) {
            BlockEntities.changed(this);
        }
    }

    public BlockPos getBlockPos() {
        return this.worldPosition;
    }

    public BlockState getBlockState() {
        return this.blockState;
    }

    public boolean isRemoved() {
        return this.remove;
    }

    public void setRemoved() {
        this.remove = true;
    }

    public void clearRemoved() {
        this.remove = false;
    }

    /** 里面的东西由引擎撒出来，桥不调它。 */
    public void preRemoveSideEffects(BlockPos pos, BlockState state) {}

    public boolean triggerEvent(int b0, int b1) {
        return false;
    }

    public String getNameForReporting() {
        return this.type + " // " + this.getClass().getCanonicalName();
    }

    public BlockEntityType<?> getType() {
        return this.type;
    }

    @Override
    public Holder<BlockEntityType<?>> typeHolder() {
        return this.type.builtInRegistryHolder();
    }

    public void setBlockState(BlockState blockState) {
        this.validateBlockState(blockState);
        this.blockState = blockState;
    }

    /** 对到引擎格子的有几格；不是 Container 的是 0。 */
    @Extra
    public int rmcSize() {
        return this instanceof Container c ? c.getContainerSize() : 0;
    }

    @Extra
    public ItemStack rmcItem(int slot) {
        return ((Container) this).getItem(slot);
    }

    @Extra
    public void rmcSetItem(int slot, ItemStack stack) {
        ((Container) this).setItem(slot, stack);
    }
}
