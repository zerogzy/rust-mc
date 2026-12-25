package net.neoforged.neoforge.event;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.neoforged.bus.api.Event;
import net.neoforged.fml.event.IModBusEvent;
import net.rmc.Extra;

/**
 * 照 NeoForge 26.3 的同名类。引擎现在只接了刷怪蛋那一页，所以只对那一页发（compat-bridge-4 design.md D1）；
 * 插到某个物品前后、去掉物品的方法没有。
 */
public final class BuildCreativeModeTabContentsEvent extends Event implements IModBusEvent, CreativeModeTab.Output {
    private final ResourceKey<CreativeModeTab> tabKey;
    private final List<Item> accepted = new ArrayList<>();

    @Extra
    public BuildCreativeModeTabContentsEvent(ResourceKey<CreativeModeTab> tabKey) {
        this.tabKey = tabKey;
    }

    public ResourceKey<CreativeModeTab> getTabKey() {
        return this.tabKey;
    }

    public boolean hasPermissions() {
        return true;
    }

    @Override
    public void accept(ItemStack newEntry, CreativeModeTab.TabVisibility visibility) {
        if (newEntry.getCount() != 1) {
            throw new IllegalArgumentException("The stack count must be 1");
        }
        this.accepted.add(newEntry.getItem());
    }

    @Extra
    public List<Item> rmcAccepted() {
        return this.accepted;
    }
}
