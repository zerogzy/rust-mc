package net.minecraft.world.level.block.entity;

import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.ContainerUser;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.gameevent.GameEvent;
import rmc.bridge.People;

public abstract class ContainerOpenersCounter {
    private int openCount;
    private double maxInteractionRange;

    protected abstract void onOpen(Level level, BlockPos pos, BlockState blockState);

    protected abstract void onClose(Level level, BlockPos pos, BlockState blockState);

    protected abstract void openerCountChanged(Level level, BlockPos pos, BlockState blockState, int previous, int current);

    public abstract boolean isOwnContainer(Player player);

    public void incrementOpeners(LivingEntity entity, Level level, BlockPos pos, BlockState blockState, double maxInteractionRange) {
        int previous = this.openCount++;
        if (previous == 0) {
            this.onOpen(level, pos, blockState);
            level.gameEvent(entity, GameEvent.CONTAINER_OPEN, pos);
            scheduleRecheck(level, pos, blockState);
        }
        this.openerCountChanged(level, pos, blockState, previous, this.openCount);
        this.maxInteractionRange = Math.max(maxInteractionRange, this.maxInteractionRange);
    }

    public void decrementOpeners(LivingEntity entity, Level level, BlockPos pos, BlockState blockState) {
        int previous = this.openCount--;
        if (this.openCount == 0) {
            this.onClose(level, pos, blockState);
            level.gameEvent(entity, GameEvent.CONTAINER_CLOSE, pos);
            this.maxInteractionRange = 0.0;
        }
        this.openerCountChanged(level, pos, blockState, previous, this.openCount);
    }

    /** 原版还看离得多远，界面走远了自己会关。 */
    public List<ContainerUser> getEntitiesWithContainerOpen(Level level, BlockPos pos) {
        return People.all().stream().filter(p -> !p.isSpectator() && p.hasContainerOpen(this, pos)).map(p -> (ContainerUser) p).toList();
    }

    public void recheckOpeners(Level level, BlockPos pos, BlockState blockState) {
        List<ContainerUser> users = this.getEntitiesWithContainerOpen(level, pos);
        this.maxInteractionRange = 0.0;
        for (ContainerUser user : users) {
            this.maxInteractionRange = Math.max(user.getContainerInteractionRange(), this.maxInteractionRange);
        }
        int now = users.size();
        int before = this.openCount;
        if (before != now) {
            if (now != 0 && before == 0) {
                this.onOpen(level, pos, blockState);
                level.gameEvent(null, GameEvent.CONTAINER_OPEN, pos);
            } else if (now == 0) {
                this.onClose(level, pos, blockState);
                level.gameEvent(null, GameEvent.CONTAINER_CLOSE, pos);
            }
            this.openCount = now;
        }
        this.openerCountChanged(level, pos, blockState, before, now);
        if (now > 0) {
            scheduleRecheck(level, pos, blockState);
        }
    }

    public int getOpenerCount() {
        return this.openCount;
    }

    private static void scheduleRecheck(Level level, BlockPos blockPos, BlockState blockState) {
        level.scheduleTick(blockPos, blockState.getBlock(), 5);
    }
}
