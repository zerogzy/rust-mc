package net.neoforged.neoforge.transfer.item;

import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.ItemLike;
import net.neoforged.neoforge.transfer.resource.Resource;

public final class ItemResource implements Resource {
    public static final ItemResource EMPTY = new ItemResource(ItemStack.EMPTY);

    private final ItemStack innerStack;

    private ItemResource(ItemStack stack) {
        this.innerStack = stack;
    }

    public static ItemResource of(ItemStack stack) {
        return stack.isEmpty() ? EMPTY : new ItemResource(stack.copyWithCount(1));
    }

    public static ItemResource of(ItemLike item) {
        return of(new ItemStack(item));
    }

    public Item getItem() {
        return this.innerStack.getItem();
    }

    @Override
    public boolean isEmpty() {
        return this.innerStack.isEmpty();
    }

    public int getMaxStackSize() {
        return this.innerStack.getMaxStackSize();
    }

    public ItemStack toStack(int count) {
        return this.innerStack.copyWithCount(count);
    }

    public boolean matches(ItemStack stack) {
        return ItemStack.isSameItemSameComponents(stack, this.innerStack);
    }

    @Override
    public boolean equals(Object o) {
        return o instanceof ItemResource other && other.matches(this.innerStack);
    }

    @Override
    public int hashCode() {
        return this.getItem().hashCode();
    }

    @Override
    public String toString() {
        return this.getItem().toString();
    }
}
