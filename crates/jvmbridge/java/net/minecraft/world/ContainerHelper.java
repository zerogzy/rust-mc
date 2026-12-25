package net.minecraft.world;

import java.util.List;
import net.minecraft.core.NonNullList;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.storage.ValueOutput;
import rmc.bridge.Ids;
import rmc.bridge.Native;

public class ContainerHelper {
    public static final String TAG_ITEMS = "Items";

    public static ItemStack removeItem(List<ItemStack> itemStacks, int slot, int count) {
        return slot >= 0 && slot < itemStacks.size() && !itemStacks.get(slot).isEmpty() && count > 0
                ? itemStacks.get(slot).split(count)
                : ItemStack.EMPTY;
    }

    public static ItemStack takeItem(List<ItemStack> itemStacks, int slot) {
        return slot >= 0 && slot < itemStacks.size() ? itemStacks.set(slot, ItemStack.EMPTY) : ItemStack.EMPTY;
    }

    public static void saveAllItems(ValueOutput output, NonNullList<ItemStack> itemStacks) {
        saveAllItems(output, itemStacks, true);
    }

    /** 物品的组件只有磨损；里面装的东西和铁砧起的名字存不了（debt.md）。对到引擎格子的不走这份，由引擎存。 */
    public static void saveAllItems(ValueOutput output, NonNullList<ItemStack> itemStacks, boolean alsoWhenEmpty) {
        ValueOutput.ValueOutputList list = output.childrenList(TAG_ITEMS);
        for (int i = 0; i < itemStacks.size(); i++) {
            ItemStack stack = itemStacks.get(i);
            if (!stack.isEmpty()) {
                ValueOutput one = list.addChild();
                one.putInt("Slot", i);
                one.putString("id", Native.itemName(Ids.id(stack.getItem())));
                one.putInt("count", stack.getCount());
                if (stack.isDamaged()) {
                    one.child("components").putInt("minecraft:damage", stack.getDamageValue());
                }
            }
        }
        if (list.isEmpty() && !alsoWhenEmpty) {
            output.discard(TAG_ITEMS);
        }
    }

    public static void loadAllItems(ValueInput input, NonNullList<ItemStack> itemStacks) {
        for (ValueInput one : input.childrenListOrEmpty(TAG_ITEMS)) {
            int slot = one.getIntOr("Slot", -1);
            int item = Native.itemByName(one.getStringOr("id", ""));
            if (slot >= 0 && slot < itemStacks.size() && item >= 0) {
                int damage = one.childOrEmpty("components").getIntOr("minecraft:damage", 0);
                itemStacks.set(slot, new ItemStack(Ids.item(item), one.getIntOr("count", 1), damage, -1));
            }
        }
    }
}
