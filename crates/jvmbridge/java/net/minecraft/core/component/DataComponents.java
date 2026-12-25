package net.minecraft.core.component;

import net.minecraft.world.food.FoodProperties;
import net.minecraft.world.item.DyeColor;
import net.minecraft.world.item.alchemy.PotionContents;
import net.minecraft.world.item.component.Consumable;

public class DataComponents {
    public static final DataComponentType<Integer> MAX_STACK_SIZE = type("max_stack_size");
    public static final DataComponentType<Integer> MAX_DAMAGE = type("max_damage");
    public static final DataComponentType<Integer> DAMAGE = type("damage");
    public static final DataComponentType<DyeColor> DYE = type("dye");
    public static final DataComponentType<FoodProperties> FOOD = type("food");
    public static final DataComponentType<Consumable> CONSUMABLE = type("consumable");
    public static final DataComponentType<PotionContents> POTION_CONTENTS = type("potion_contents");

    private static <T> DataComponentType<T> type(String name) {
        return new DataComponentType<>() {
            @Override
            public String toString() {
                return "minecraft:" + name;
            }
        };
    }
}
