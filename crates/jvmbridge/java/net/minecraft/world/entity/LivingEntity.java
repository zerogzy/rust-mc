package net.minecraft.world.entity;

import net.minecraft.world.InteractionHand;
import net.minecraft.world.item.ItemStack;
import net.rmc.Extra;

public abstract class LivingEntity extends Entity {
    @Extra
    protected LivingEntity() {}

    public ItemStack getItemInHand(InteractionHand hand) {
        return ItemStack.EMPTY;
    }

    public void setItemInHand(InteractionHand hand, ItemStack itemStack) {}

    public ItemStack getMainHandItem() {
        return this.getItemInHand(InteractionHand.MAIN_HAND);
    }

    public ItemStack getOffhandItem() {
        return this.getItemInHand(InteractionHand.OFF_HAND);
    }

    public boolean hasInfiniteMaterials() {
        return false;
    }
}
