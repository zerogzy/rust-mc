package net.minecraft.world.entity.player;

import net.minecraft.util.Prediction;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.item.ItemStack;
import net.rmc.Extra;
import rmc.bridge.Ids;
import rmc.bridge.Native;

/** 只能往里放：物品栏在引擎的客户端那边，读不到别的格子。 */
public class Inventory {
    public final Player player;

    @Extra
    public Inventory(Player player) {
        this.player = player;
    }

    /** 放不下的由引擎掉在脚下，所以总是返回 true。 */
    public boolean add(ItemStack itemStack) {
        if (itemStack.isEmpty() || this.player.rmcTarget() == Entity.NO_TARGET) {
            return false;
        }
        Native.give(Ids.id(itemStack.getItem()), itemStack.getCount());
        itemStack.setCount(0);
        return true;
    }

    public void placeItemBackInInventory(ItemStack itemStack, Prediction prediction) {
        this.add(itemStack);
    }

    public ItemStack getSelectedItem() {
        return this.player.getMainHandItem();
    }
}
