package net.minecraft.world.item;

import java.util.IdentityHashMap;
import java.util.Map;
import java.util.Objects;
import java.util.function.Consumer;
import net.minecraft.core.Holder;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.component.TooltipDisplay;
import net.minecraft.world.item.context.UseOnContext;
import net.minecraft.world.level.ItemLike;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.rmc.Extra;
import rmc.bridge.Ids;
import rmc.bridge.Native;

public class Item implements ItemLike {
    /** 方块对应的物品，BlockItem 建好时登记；原版方块的在引擎里，用到再问。 */
    static final Map<Block, Item> BY_BLOCK = new IdentityHashMap<>();

    @Extra
    public final Properties properties;
    private final Holder.Reference<Item> holder;
    private final String descriptionId;

    public Item(Properties properties) {
        this.properties = properties;
        this.descriptionId = properties.effectiveDescriptionId();
        this.holder = new Holder.Reference<>(properties.id, this);
    }

    /** 没有物品的方块给空气。 */
    public static Item byBlock(Block block) {
        synchronized (BY_BLOCK) {
            Item own = BY_BLOCK.get(block);
            if (own != null) {
                return own;
            }
        }
        int index = block.rmcIndex();
        return index < 0 ? Items.AIR : Ids.item(Native.itemOfBlock(index));
    }

    public InteractionResult useOn(UseOnContext context) {
        return InteractionResult.PASS;
    }

    public InteractionResult use(Level level, Player player, InteractionHand hand) {
        return InteractionResult.PASS;
    }

    @Deprecated
    public void appendHoverText(
            ItemStack itemStack, TooltipContext context, TooltipDisplay display, Consumer<Component> builder, TooltipFlag tooltipFlag) {}

    public final int getDefaultMaxStackSize() {
        return this.properties.maxStackSize;
    }

    public final String getDescriptionId() {
        return this.descriptionId;
    }

    public Component getName(ItemStack itemStack) {
        return Component.translatable(this.descriptionId);
    }

    public ItemStack getDefaultInstance() {
        return new ItemStack(this);
    }

    @Override
    public Item asItem() {
        return this;
    }

    public Holder.Reference<Item> builtInRegistryHolder() {
        return this.holder;
    }

    @Override
    public String toString() {
        return this.holder.getRegisteredName();
    }

    /** appendHoverText 的参数类型，里面的东西模组没有用到。 */
    public interface TooltipContext {
        TooltipContext EMPTY = new TooltipContext() {};
    }

    /** 物品的设置。字段放宽成公开，rmc.bridge 注册时直接读。 */
    public static class Properties {
        @Extra public ResourceKey<Item> id;
        @Extra public int maxStackSize = 64;
        /** 耐久，0 是不会坏。 */
        @Extra public int maxDamage;
        /** 名字用方块的翻译键（block. 开头）。 */
        @Extra public boolean blockDescription;
        /** 写死的翻译键，null 时由 id 得出。 */
        @Extra public String descriptionId;

        public Properties setId(ResourceKey<Item> id) {
            this.id = id;
            return this;
        }

        public Properties stacksTo(int max) {
            this.maxStackSize = max;
            return this;
        }

        public Properties durability(int maxDamage) {
            this.maxDamage = maxDamage;
            this.maxStackSize = 1;
            return this;
        }

        public Properties overrideDescription(String descriptionId) {
            this.descriptionId = descriptionId;
            return this;
        }

        public Properties useBlockDescriptionPrefix() {
            this.blockDescription = true;
            this.descriptionId = null;
            return this;
        }

        public Properties useItemDescriptionPrefix() {
            this.blockDescription = false;
            this.descriptionId = null;
            return this;
        }

        protected String effectiveDescriptionId() {
            Objects.requireNonNull(this.id, "Item id not set");
            if (this.descriptionId != null) {
                return this.descriptionId;
            }
            return (this.blockDescription ? "block." : "item.")
                    + this.id.identifier().getNamespace() + "." + this.id.identifier().getPath().replace('/', '.');
        }
    }
}
