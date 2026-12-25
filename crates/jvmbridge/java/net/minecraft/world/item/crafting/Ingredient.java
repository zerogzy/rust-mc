package net.minecraft.world.item.crafting;

import java.util.List;
import java.util.function.Predicate;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.ItemLike;

/** 一串物品里的任一种。配方引擎自己读，这里只给模组当谓词用（`TemptGoal`、`isFood`）。 */
public final class Ingredient implements Predicate<ItemStack> {
    private final List<Item> items;

    private Ingredient(List<Item> items) {
        this.items = items;
    }

    public static Ingredient of(ItemLike item) {
        return new Ingredient(List.of(item.asItem()));
    }

    public static Ingredient of(ItemLike... items) {
        return new Ingredient(java.util.Arrays.stream(items).map(ItemLike::asItem).toList());
    }

    @Override
    public boolean test(ItemStack input) {
        return this.items.stream().anyMatch(input::is);
    }

    public boolean isEmpty() {
        return this.items.isEmpty();
    }
}
