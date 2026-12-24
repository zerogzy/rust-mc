package net.neoforged.neoforge.event.entity.player;

import java.util.Objects;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.util.TriState;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;
import net.neoforged.bus.api.ICancellableEvent;

public abstract class PlayerInteractEvent extends PlayerEvent {
    private final InteractionHand hand;
    private final BlockPos pos;
    private final Direction face;

    protected PlayerInteractEvent(Player player, InteractionHand hand, BlockPos pos, Direction face) {
        super(Objects.requireNonNull(player, "Null player in PlayerInteractEvent!"));
        this.hand = Objects.requireNonNull(hand, "Null hand in PlayerInteractEvent!");
        this.pos = Objects.requireNonNull(pos, "Null position in PlayerInteractEvent!");
        this.face = face;
    }

    public InteractionHand getHand() {
        return this.hand;
    }

    public ItemStack getItemStack() {
        return this.getEntity().getItemInHand(this.hand);
    }

    public BlockPos getPos() {
        return this.pos;
    }

    /** 左键方块时引擎不给是哪一面，是 null。 */
    public Direction getFace() {
        return this.face;
    }

    public Level getLevel() {
        return this.getEntity().level();
    }

    public static class EntityInteract extends PlayerInteractEvent implements ICancellableEvent {
        private InteractionResult cancellationResult = InteractionResult.PASS;
        private final Entity target;
        private final Vec3 location;

        public EntityInteract(Player player, InteractionHand hand, Entity target, Vec3 location) {
            super(player, hand, target.blockPosition(), null);
            this.target = target;
            this.location = location;
        }

        public Entity getTarget() {
            return this.target;
        }

        public Vec3 getLocation() {
            return this.location;
        }

        public InteractionResult getCancellationResult() {
            return this.cancellationResult;
        }

        public void setCancellationResult(InteractionResult result) {
            this.cancellationResult = result;
        }
    }

    public static class RightClickBlock extends PlayerInteractEvent implements ICancellableEvent {
        private InteractionResult cancellationResult = InteractionResult.PASS;
        private TriState useBlock = TriState.DEFAULT;
        private TriState useItem = TriState.DEFAULT;
        private final BlockHitResult hitVec;

        public RightClickBlock(Player player, InteractionHand hand, BlockPos pos, BlockHitResult hitVec) {
            super(player, hand, pos, hitVec.getDirection());
            this.hitVec = hitVec;
        }

        public TriState getUseBlock() {
            return this.useBlock;
        }

        public TriState getUseItem() {
            return this.useItem;
        }

        public BlockHitResult getHitVec() {
            return this.hitVec;
        }

        public void setUseBlock(TriState triggerBlock) {
            this.useBlock = triggerBlock;
        }

        public void setUseItem(TriState triggerItem) {
            this.useItem = triggerItem;
        }

        @Override
        public void setCanceled(boolean canceled) {
            ICancellableEvent.super.setCanceled(canceled);
            if (canceled) {
                this.useBlock = TriState.FALSE;
                this.useItem = TriState.FALSE;
            }
        }

        public InteractionResult getCancellationResult() {
            return this.cancellationResult;
        }

        public void setCancellationResult(InteractionResult result) {
            this.cancellationResult = result;
        }
    }

    public static class RightClickItem extends PlayerInteractEvent implements ICancellableEvent {
        private InteractionResult cancellationResult = InteractionResult.PASS;

        public RightClickItem(Player player, InteractionHand hand) {
            super(player, hand, player.blockPosition(), null);
        }

        public InteractionResult getCancellationResult() {
            return this.cancellationResult;
        }

        public void setCancellationResult(InteractionResult result) {
            this.cancellationResult = result;
        }
    }

    public static class LeftClickBlock extends PlayerInteractEvent implements ICancellableEvent {
        private TriState useBlock = TriState.DEFAULT;
        private TriState useItem = TriState.DEFAULT;
        private final Action action;

        public LeftClickBlock(Player player, BlockPos pos, Direction face, Action action) {
            super(player, InteractionHand.MAIN_HAND, pos, face);
            this.action = action;
        }

        public TriState getUseBlock() {
            return this.useBlock;
        }

        public TriState getUseItem() {
            return this.useItem;
        }

        public Action getAction() {
            return this.action;
        }

        public void setUseBlock(TriState triggerBlock) {
            this.useBlock = triggerBlock;
        }

        public void setUseItem(TriState triggerItem) {
            this.useItem = triggerItem;
        }

        @Override
        public void setCanceled(boolean canceled) {
            ICancellableEvent.super.setCanceled(canceled);
            if (canceled) {
                this.useBlock = TriState.FALSE;
                this.useItem = TriState.FALSE;
            }
        }

        public enum Action {
            START,
            STOP,
            ABORT,
            CLIENT_HOLD
        }
    }
}
