package net.minecraft.world.inventory;

import java.util.OptionalInt;
import net.minecraft.core.NonNullList;
import net.minecraft.world.Container;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.BlockEntity;

/**
 * 点格子、拖着分、鼠标上拿着的东西由引擎做（compat-bridge-3 design.md D5），所以没有 clicked 和同步那一套；
 * Shift 点击交给 quickMoveStack。
 */
public abstract class AbstractContainerMenu {
    public static final int SLOT_CLICKED_OUTSIDE = -999;
    public static final int SLOTS_PER_ROW = 9;
    public static final int SLOT_SIZE = 18;

    public final NonNullList<Slot> slots = NonNullList.create();
    private final MenuType<?> menuType;
    public final int containerId;
    private ItemStack carried = ItemStack.EMPTY;

    protected AbstractContainerMenu(MenuType<?> menuType, int containerId) {
        this.menuType = menuType;
        this.containerId = containerId;
    }

    protected void addInventoryHotbarSlots(Container inventory, int left, int top) {
        for (int x = 0; x < 9; x++) {
            this.addSlot(new Slot(inventory, x, left + x * 18, top));
        }
    }

    protected void addInventoryExtendedSlots(Container inventory, int left, int top) {
        for (int y = 0; y < 3; y++) {
            for (int x = 0; x < 9; x++) {
                this.addSlot(new Slot(inventory, x + (y + 1) * 9, left + x * 18, top + y * 18));
            }
        }
    }

    protected void addStandardInventorySlots(Container container, int left, int top) {
        this.addInventoryExtendedSlots(container, left, top);
        this.addInventoryHotbarSlots(container, left, top + 58);
    }

    protected static boolean stillValid(ContainerLevelAccess access, Player player, Block block) {
        return access.evaluate(
                (level, pos) -> level.getBlockState(pos).is(block) && player.isWithinBlockInteractionRange(pos, 4.0), true);
    }

    public MenuType<?> getType() {
        if (this.menuType == null) {
            throw new UnsupportedOperationException("Unable to construct this menu by type");
        }
        return this.menuType;
    }

    protected static void checkContainerSize(Container container, int expected) {
        int actual = container.getContainerSize();
        if (actual < expected) {
            throw new IllegalArgumentException("Container size " + actual + " is smaller than expected " + expected);
        }
    }

    public boolean isValidSlotIndex(int slotIndex) {
        return slotIndex == -1 || slotIndex == SLOT_CLICKED_OUTSIDE || slotIndex < this.slots.size();
    }

    protected Slot addSlot(Slot slot) {
        slot.index = this.slots.size();
        this.slots.add(slot);
        return slot;
    }

    public NonNullList<ItemStack> getItems() {
        NonNullList<ItemStack> items = NonNullList.create();
        for (Slot slot : this.slots) {
            items.add(slot.getItem());
        }
        return items;
    }

    /** 改动由引擎每次操作后读回，这里不用另外同步。 */
    public void broadcastChanges() {}

    public void slotsChanged(Container container) {
        this.broadcastChanges();
    }

    public boolean clickMenuButton(Player player, int buttonId) {
        return false;
    }

    public Slot getSlot(int index) {
        return this.slots.get(index);
    }

    public abstract ItemStack quickMoveStack(Player player, int slotIndex);

    public boolean canTakeItemForPickAll(ItemStack carried, Slot target) {
        return true;
    }

    public boolean canDragTo(Slot slot) {
        return true;
    }

    /** 鼠标上拿着的东西由引擎还给玩家。 */
    public void removed(Player player) {}

    public abstract boolean stillValid(Player player);

    protected boolean moveItemStackTo(ItemStack itemStack, int startSlot, int endSlot, boolean backwards) {
        boolean anythingChanged = false;
        int destSlot = backwards ? endSlot - 1 : startSlot;
        if (itemStack.isStackable()) {
            while (!itemStack.isEmpty() && (backwards ? destSlot >= startSlot : destSlot < endSlot)) {
                Slot slot = this.slots.get(destSlot);
                ItemStack target = slot.getItem();
                if (!target.isEmpty() && ItemStack.isSameItemSameComponents(itemStack, target)) {
                    int totalStack = target.getCount() + itemStack.getCount();
                    int maxStackSize = slot.getMaxStackSize(target);
                    if (totalStack <= maxStackSize) {
                        itemStack.setCount(0);
                        target.setCount(totalStack);
                        slot.setChanged();
                        anythingChanged = true;
                    } else if (target.getCount() < maxStackSize) {
                        itemStack.shrink(maxStackSize - target.getCount());
                        target.setCount(maxStackSize);
                        slot.setChanged();
                        anythingChanged = true;
                    }
                }
                destSlot += backwards ? -1 : 1;
            }
        }
        if (!itemStack.isEmpty()) {
            destSlot = backwards ? endSlot - 1 : startSlot;
            while (backwards ? destSlot >= startSlot : destSlot < endSlot) {
                Slot slot = this.slots.get(destSlot);
                if (slot.getItem().isEmpty() && slot.mayPlace(itemStack)) {
                    int maxStackSize = slot.getMaxStackSize(itemStack);
                    slot.setByPlayer(itemStack.split(Math.min(itemStack.getCount(), maxStackSize)));
                    slot.setChanged();
                    anythingChanged = true;
                    break;
                }
                destSlot += backwards ? -1 : 1;
            }
        }
        return anythingChanged;
    }

    public static boolean canItemQuickReplace(Slot slot, ItemStack itemStack, boolean ignoreSize) {
        boolean slotIsEmpty = slot == null || !slot.hasItem();
        return !slotIsEmpty && ItemStack.isSameItemSameComponents(itemStack, slot.getItem())
                ? slot.getItem().getCount() + (ignoreSize ? 0 : itemStack.getCount()) <= itemStack.getMaxStackSize()
                : slotIsEmpty;
    }

    public static int getRedstoneSignalFromBlockEntity(BlockEntity blockEntity) {
        return blockEntity instanceof Container container ? getRedstoneSignalFromContainer(container) : 0;
    }

    public static int getRedstoneSignalFromContainer(Container container) {
        if (container == null) {
            return 0;
        }
        float totalPercent = 0.0F;
        for (int i = 0; i < container.getContainerSize(); i++) {
            ItemStack itemStack = container.getItem(i);
            if (!itemStack.isEmpty()) {
                totalPercent += (float) itemStack.getCount() / container.getMaxStackSize(itemStack);
            }
        }
        totalPercent /= container.getContainerSize();
        // Mth.lerpDiscrete(totalPercent, 0, 15)
        return (int) Math.floor(totalPercent * 14.0F) + (totalPercent > 0.0F ? 1 : 0);
    }

    public void setCarried(ItemStack carried) {
        this.carried = carried;
    }

    public ItemStack getCarried() {
        return this.carried;
    }

    public OptionalInt findSlot(Container inventory, int slotIndex) {
        for (int i = 0; i < this.slots.size(); i++) {
            Slot slot = this.slots.get(i);
            if (slot.container == inventory && slotIndex == slot.getContainerSlot()) {
                return OptionalInt.of(i);
            }
        }
        return OptionalInt.empty();
    }
}
