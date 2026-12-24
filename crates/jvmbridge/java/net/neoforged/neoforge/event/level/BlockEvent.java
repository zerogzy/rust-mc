package net.neoforged.neoforge.event.level;

import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.state.BlockState;
import net.neoforged.bus.api.Event;
import net.neoforged.bus.api.ICancellableEvent;
import net.rmc.Extra;

public abstract class BlockEvent extends Event {
    private final LevelAccessor level;
    private final BlockPos pos;
    private final BlockState state;

    public BlockEvent(LevelAccessor level, BlockPos pos, BlockState state) {
        this.pos = pos;
        this.level = level;
        this.state = state;
    }

    public LevelAccessor getLevel() {
        return this.level;
    }

    public BlockPos getPos() {
        return this.pos;
    }

    public BlockState getState() {
        return this.state;
    }

    /** 引擎不给原来是什么方块、点的是哪个方块，所以没有 getBlockSnapshot、getPlacedAgainst。 */
    public static class EntityPlaceEvent extends BlockEvent implements ICancellableEvent {
        private final Entity entity;

        @Extra
        public EntityPlaceEvent(LevelAccessor level, BlockPos pos, BlockState placed, Entity entity) {
            super(level, pos, placed);
            this.entity = entity;
        }

        public Entity getEntity() {
            return this.entity;
        }

        public BlockState getPlacedBlock() {
            return this.getState();
        }
    }
}
