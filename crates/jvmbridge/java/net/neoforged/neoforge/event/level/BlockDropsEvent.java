package net.neoforged.neoforge.event.level;

import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.state.BlockState;
import net.neoforged.bus.api.ICancellableEvent;
import net.rmc.Extra;
import net.rmc.Todo;

public class BlockDropsEvent extends BlockEvent implements ICancellableEvent {
    private final List<ItemEntity> drops;
    private final Entity breaker;
    private final ItemStack tool;

    @Extra
    public BlockDropsEvent(ServerLevel level, BlockPos pos, BlockState state, List<ItemEntity> drops, Entity breaker, ItemStack tool) {
        super(level, pos, state);
        this.drops = drops;
        this.breaker = breaker;
        this.tool = tool;
    }

    public List<ItemEntity> getDrops() {
        return this.drops;
    }

    public Entity getBreaker() {
        return this.breaker;
    }

    public ItemStack getTool() {
        return this.tool;
    }

    @Override
    public void setCanceled(boolean canceled) {
        ICancellableEvent.super.setCanceled(canceled);
    }

    @Override
    public ServerLevel getLevel() {
        return (ServerLevel) super.getLevel();
    }

    /** 引擎的事件不带经验。 */
    public int getDroppedExperience() {
        Todo.once("BlockDropsEvent 的经验");
        return 0;
    }

    public void setDroppedExperience(int experience) {
        if (experience < 0) {
            throw new IllegalArgumentException("May not set a negative experience drop.");
        }
        Todo.once("BlockDropsEvent 的经验");
    }
}
