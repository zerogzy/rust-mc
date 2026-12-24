package net.minecraft.world.item.context;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.phys.BlockHitResult;
import net.rmc.Extra;

public class BlockPlaceContext extends UseOnContext {
    private final BlockPos placePos;
    protected boolean replaceClicked;
    private final boolean sneaking;

    /** 引擎已经判断过点中的方块能不能被替换、新方块落在哪一格，直接收结果。 */
    @Extra
    public BlockPlaceContext(
            BlockHitResult hit, BlockPos pos, boolean replaceClicked, float yaw, float pitch, boolean sneaking, ItemStack stack) {
        super(ServerLevel.INSTANCE, Player.rmcCurrent(), stack.rmcHand() == 1 ? InteractionHand.OFF_HAND : InteractionHand.MAIN_HAND, stack, hit);
        this.placePos = pos;
        this.replaceClicked = replaceClicked;
        this.sneaking = sneaking;
        this.getPlayer().setYRot(yaw);
        this.getPlayer().setXRot(pitch);
    }

    @Override
    public BlockPos getClickedPos() {
        return this.placePos;
    }

    public boolean canPlace() {
        return this.replaceClicked || this.getLevel().getBlockState(this.getClickedPos()).canBeReplaced(this);
    }

    public boolean replacingClickedOnBlock() {
        return this.replaceClicked;
    }

    @Extra
    @Override
    public boolean isSecondaryUseActive() {
        return this.sneaking;
    }

    public Direction getNearestLookingDirection() {
        return Direction.orderedByNearest(this.getPlayer())[0];
    }

    public Direction getNearestLookingVerticalDirection() {
        return Direction.getFacingAxis(this.getPlayer(), Direction.Axis.Y);
    }

    /** 贴着别的方块放时，朝那个方块的方向排第一个，其余顺序不变。 */
    public Direction[] getNearestLookingDirections() {
        Direction[] directions = Direction.orderedByNearest(this.getPlayer());
        if (!this.replaceClicked) {
            Direction first = this.getClickedFace().getOpposite();
            int at = java.util.Arrays.asList(directions).indexOf(first);
            System.arraycopy(directions, 0, directions, 1, at);
            directions[0] = first;
        }
        return directions;
    }
}
