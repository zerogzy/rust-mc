package net.neoforged.neoforge.event.level.block;

import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.state.BlockState;
import net.neoforged.bus.api.ICancellableEvent;
import net.neoforged.neoforge.event.level.BlockEvent;

public class BreakBlockEvent extends BlockEvent implements ICancellableEvent {
    private final Player player;
    private boolean notifyClient = false;

    public BreakBlockEvent(Level level, BlockPos pos, BlockState state, Player player) {
        super(level, pos, state);
        this.player = player;
    }

    public Player getPlayer() {
        return this.player;
    }

    @Override
    public void setCanceled(boolean canceled) {
        ICancellableEvent.super.setCanceled(canceled);
    }

    public boolean shouldNotifyClient() {
        return this.notifyClient;
    }

    public void setNotifyClient(boolean notify) {
        this.notifyClient = notify;
    }
}
