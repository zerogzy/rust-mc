package net.minecraft.world.inventory;

import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;

@FunctionalInterface
public interface MenuConstructor {
    AbstractContainerMenu createMenu(int containerId, Inventory inventory, Player player);
}
