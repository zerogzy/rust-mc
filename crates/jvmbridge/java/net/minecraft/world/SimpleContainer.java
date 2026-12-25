package net.minecraft.world;

import java.util.List;
import net.minecraft.core.NonNullList;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;

public class SimpleContainer implements Container {
    private final int size;
    private final NonNullList<ItemStack> items;

    public SimpleContainer(int size) {
        this.size = size;
        this.items = NonNullList.withSize(size, ItemStack.EMPTY);
    }

    public SimpleContainer(ItemStack... itemstacks) {
        this.size = itemstacks.length;
        this.items = NonNullList.of(ItemStack.EMPTY, itemstacks);
    }

    @Override
    public ItemStack getItem(int slot) {
        return slot >= 0 && slot < this.items.size() ? this.items.get(slot) : ItemStack.EMPTY;
    }

    public List<ItemStack> removeAllItems() {
        List<ItemStack> removed = this.items.stream().filter(item -> !item.isEmpty()).toList();
        this.clearContent();
        return removed;
    }

    @Override
    public ItemStack removeItem(int slot, int count) {
        ItemStack result = ContainerHelper.removeItem(this.items, slot, count);
        if (!result.isEmpty()) {
            this.setChanged();
        }
        return result;
    }

    public ItemStack addItem(ItemStack itemStack) {
        if (itemStack.isEmpty()) {
            return ItemStack.EMPTY;
        }
        ItemStack remaining = itemStack.copy();
        for (int slot = 0; slot < this.size && !remaining.isEmpty(); slot++) {
            ItemStack target = this.getItem(slot);
            if (ItemStack.isSameItemSameComponents(target, remaining)) {
                int diff = Math.min(remaining.getCount(), this.getMaxStackSize(target) - target.getCount());
                if (diff > 0) {
                    target.grow(diff);
                    remaining.shrink(diff);
                    this.setChanged();
                }
            }
        }
        for (int slot = 0; slot < this.size && !remaining.isEmpty(); slot++) {
            if (this.getItem(slot).isEmpty()) {
                this.setItem(slot, remaining.copyAndClear());
            }
        }
        return remaining.isEmpty() ? ItemStack.EMPTY : remaining;
    }

    public boolean canAddItem(ItemStack itemStack) {
        for (ItemStack target : this.items) {
            if (target.isEmpty() || ItemStack.isSameItemSameComponents(target, itemStack) && target.getCount() < target.getMaxStackSize()) {
                return true;
            }
        }
        return false;
    }

    @Override
    public ItemStack removeItemNoUpdate(int slot) {
        ItemStack itemStack = this.items.get(slot);
        if (itemStack.isEmpty()) {
            return ItemStack.EMPTY;
        }
        this.items.set(slot, ItemStack.EMPTY);
        return itemStack;
    }

    @Override
    public void setItem(int slot, ItemStack itemStack) {
        this.items.set(slot, itemStack);
        itemStack.limitSize(this.getMaxStackSize(itemStack));
        this.setChanged();
    }

    @Override
    public void setChanged() {}

    @Override
    public int getContainerSize() {
        return this.size;
    }

    @Override
    public boolean isEmpty() {
        return this.items.stream().allMatch(ItemStack::isEmpty);
    }

    @Override
    public boolean stillValid(Player player) {
        return true;
    }

    @Override
    public void clearContent() {
        this.items.clear();
        this.setChanged();
    }

    @Override
    public String toString() {
        return this.items.stream().filter(item -> !item.isEmpty()).toList().toString();
    }

    public NonNullList<ItemStack> getItems() {
        return this.items;
    }
}
