package net.minecraft.world.inventory;

import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.rmc.Extra;

/** 背包界面在引擎里，这个没有格子，只用来和 Player.containerMenu 比较。 */
public class InventoryMenu extends AbstractContainerMenu {
    @Extra
    public InventoryMenu() {
        super(null, 0);
    }

    @Override
    public ItemStack quickMoveStack(Player player, int slotIndex) {
        return ItemStack.EMPTY;
    }

    @Override
    public boolean stillValid(Player player) {
        return true;
    }
}
