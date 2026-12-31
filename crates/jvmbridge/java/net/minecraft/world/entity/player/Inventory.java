package net.minecraft.world.entity.player;

import net.minecraft.core.NonNullList;
import net.minecraft.network.chat.Component;
import net.minecraft.util.Prediction;
import net.minecraft.world.Container;
import net.minecraft.world.ContainerHelper;
import net.minecraft.world.Nameable;
import net.minecraft.world.item.ItemStack;
import net.rmc.Extra;
import net.rmc.Todo;
import rmc.bridge.Ids;
import rmc.bridge.Native;

/** 物品栏在引擎的客户端那边：平时只能往里放，读得到格子的只有界面里 Shift 点击的时候（compat-bridge-3 design.md D5）。 */
public class Inventory implements Container, Nameable {
    public static final int INVENTORY_SIZE = 36;
    public static final int SELECTION_SIZE = 9;
    public static final int SLOT_OFFHAND = 40;
    /** 加上四件盔甲、副手、身体、鞍。 */
    private static final int ALL = 43;

    public final Player player;
    private final NonNullList<ItemStack> items = NonNullList.withSize(ALL, ItemStack.EMPTY);
    private boolean loaded;

    @Extra
    public Inventory(Player player) {
        this.player = player;
    }

    /** 格子抄进来了（真）；用完清掉（假），免得读到旧的。 */
    @Extra
    public void rmcLoaded(boolean loaded) {
        this.loaded = loaded;
        if (!loaded) {
            this.items.clear();
        }
    }

    @Extra
    public void rmcSet(int slot, ItemStack stack) {
        this.items.set(slot, stack);
    }

    private boolean ready() {
        if (!this.loaded) {
            Todo.once("界面以外读写物品栏的格子（Inventory.getItem）");
        }
        return this.loaded;
    }

    /** 放不下的由引擎掉在脚下，所以总是返回 true。 */
    public boolean add(ItemStack itemStack) {
        if (itemStack.isEmpty() || !this.player.rmcPresent()) {
            return false;
        }
        Native.give(this.player.rmcTarget(), Ids.id(itemStack.getItem()), itemStack.getCount(), itemStack.rmcData());
        java.lang.ref.Reference.reachabilityFence(itemStack);
        itemStack.setCount(0);
        return true;
    }

    public void placeItemBackInInventory(ItemStack itemStack, Prediction prediction) {
        this.add(itemStack);
    }

    public ItemStack getSelectedItem() {
        return this.player.getMainHandItem();
    }

    @Override
    public int getContainerSize() {
        return ALL;
    }

    @Override
    public boolean isEmpty() {
        return !this.ready() || this.items.stream().allMatch(ItemStack::isEmpty);
    }

    @Override
    public ItemStack getItem(int slot) {
        return this.ready() ? this.items.get(slot) : ItemStack.EMPTY;
    }

    @Override
    public ItemStack removeItem(int slot, int count) {
        return this.ready() ? ContainerHelper.removeItem(this.items, slot, count) : ItemStack.EMPTY;
    }

    @Override
    public ItemStack removeItemNoUpdate(int slot) {
        return this.ready() ? ContainerHelper.takeItem(this.items, slot) : ItemStack.EMPTY;
    }

    @Override
    public void setItem(int slot, ItemStack itemStack) {
        if (this.ready()) {
            this.items.set(slot, itemStack);
        }
    }

    @Override
    public void setChanged() {}

    @Override
    public boolean stillValid(Player player) {
        return true;
    }

    @Override
    public void clearContent() {
        if (this.ready()) {
            this.items.clear();
        }
    }

    @Override
    public Component getName() {
        return Component.translatable("container.inventory");
    }
}
