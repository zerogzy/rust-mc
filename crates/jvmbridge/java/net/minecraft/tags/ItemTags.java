package net.minecraft.tags;

import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.item.Item;

public final class ItemTags {
    public static final TagKey<Item> SWORDS = create("swords");
    public static final TagKey<Item> AXES = create("axes");
    public static final TagKey<Item> HOES = create("hoes");
    public static final TagKey<Item> PICKAXES = create("pickaxes");
    public static final TagKey<Item> SHOVELS = create("shovels");

    private ItemTags() {}

    private static TagKey<Item> create(String name) {
        return TagKey.create(Registries.ITEM, Identifier.withDefaultNamespace(name));
    }
}
