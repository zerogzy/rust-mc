package net.neoforged.neoforge.capabilities;

import net.minecraft.core.Direction;
import net.minecraft.resources.Identifier;
import net.neoforged.neoforge.transfer.ResourceHandler;
import net.neoforged.neoforge.transfer.item.ItemResource;

public final class Capabilities {
    private Capabilities() {}

    public static final class Item {
        public static final BlockCapability<ResourceHandler<ItemResource>, Direction> BLOCK =
                BlockCapability.createSided(Identifier.fromNamespaceAndPath("neoforge", "item_handler"), ResourceHandler.asClass());

        private Item() {}
    }
}
