package net.minecraft.world.item;

import java.util.IdentityHashMap;
import java.util.Map;
import java.util.Objects;
import java.util.function.Consumer;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.component.DataComponentType;
import net.minecraft.core.component.DataComponents;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.food.FoodProperties;
import net.minecraft.world.item.component.Consumable;
import net.minecraft.world.item.component.Consumables;
import net.minecraft.world.item.component.TooltipDisplay;
import net.minecraft.world.item.context.UseOnContext;
import net.minecraft.world.level.ItemLike;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.rmc.Extra;
import net.rmc.Todo;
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

    /** 吃得下的开始吃，由引擎判断。 */
    public InteractionResult use(Level level, Player player, InteractionHand hand) {
        if (this.properties.consumable() == null) {
            return InteractionResult.PASS;
        }
        return switch (Native.superUseItem()) {
            case 2 -> InteractionResult.CONSUME;
            case 3 -> InteractionResult.FAIL;
            default -> InteractionResult.PASS;
        };
    }

    @Extra
    public final boolean rmcIsConsumable() {
        return this.properties.consumable() != null;
    }

    /** 默认结算（饥饿值、数量减 1）由引擎做，Consumable 带的效果在这里做。只在吃完的回调里有用。 */
    public ItemStack finishUsingItem(ItemStack itemStack, Level level, LivingEntity entity) {
        Consumable consumable = this.properties.consumable();
        if (consumable != null && itemStack.rmcHand() >= 0 && Native.superFinish()) {
            itemStack.rmcRefresh();
            consumable.onConsumeEffects().forEach(e -> e.apply(level, itemStack, entity));
        }
        return itemStack;
    }

    public InteractionResult interactLivingEntity(ItemStack itemStack, Player player, LivingEntity target, InteractionHand type) {
        return InteractionResult.PASS;
    }

    // 下面有几个引擎还不会调（rmc.bridge.Commit 启动时写日志），留着让 super 有得调

    public ItemUseAnimation getUseAnimation(ItemStack itemStack) {
        Consumable consumable = this.properties.consumable();
        return consumable == null ? ItemUseAnimation.NONE : consumable.animation();
    }

    public int getUseDuration(ItemStack itemStack, LivingEntity user) {
        Consumable consumable = this.properties.consumable();
        return consumable == null ? 0 : consumable.consumeTicks();
    }

    public boolean releaseUsing(ItemStack itemStack, Level level, LivingEntity entity, int remainingTime) {
        return false;
    }

    public void onUseTick(Level level, LivingEntity livingEntity, ItemStack itemStack, int ticksRemaining) {}

    public void inventoryTick(ItemStack itemStack, ServerLevel level, Entity owner, EquipmentSlot slot) {}

    public void hurtEnemy(ItemStack itemStack, LivingEntity mob, LivingEntity attacker) {}

    public void postHurtEnemy(ItemStack itemStack, LivingEntity mob, LivingEntity attacker) {}

    public boolean mineBlock(ItemStack itemStack, Level level, BlockState state, BlockPos pos, LivingEntity owner) {
        return false;
    }

    public void onCraftedBy(ItemStack itemStack, Player player) {}

    public boolean isFoil(ItemStack itemStack) {
        return false;
    }

    @Deprecated
    public void appendHoverText(
            ItemStack itemStack, TooltipContext context, TooltipDisplay display, Consumer<Component> builder, TooltipFlag tooltipFlag) {}

    public int getDefaultMaxStackSize() {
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
        /** 写了 food 才有。 */
        @Extra public FoodProperties food;
        /** 直接用 component(CONSUMABLE, …) 给的，或者 food 的第二个参数；没给时见 {@link #consumable()}。 */
        @Extra public Consumable consumable;
        /** 吃完换成什么，null 是不换。 */
        @Extra public Item convertsTo;

        /** 吃的方式；吃不了的是 null。 */
        @Extra
        public Consumable consumable() {
            return this.consumable != null || this.food == null ? this.consumable : Consumables.DEFAULT_FOOD;
        }

        public Properties food(FoodProperties foodProperties) {
            return this.food(foodProperties, Consumables.DEFAULT_FOOD);
        }

        public Properties food(FoodProperties foodProperties, Consumable consumable) {
            this.food = foodProperties;
            this.consumable = consumable;
            return this;
        }

        public Properties usingConvertsTo(Item item) {
            this.convertsTo = item;
            return this;
        }

        /** 桥认得的几个组件，别的写一条警告、不管。 */
        public <T> Properties component(DataComponentType<T> type, T value) {
            if (type == DataComponents.CONSUMABLE) {
                this.consumable = (Consumable) value;
            } else if (type == DataComponents.FOOD) {
                this.food = (FoodProperties) value;
            } else if (type == DataComponents.MAX_STACK_SIZE) {
                this.maxStackSize = (Integer) value;
            } else if (type == DataComponents.MAX_DAMAGE) {
                this.maxDamage = (Integer) value;
            } else {
                Todo.once("Item.Properties.component(" + type + ")");
            }
            return this;
        }

        public Properties setId(ResourceKey<Item> id) {
            this.id = id;
            return this;
        }

        /** 刷怪蛋放出哪种生物（原版存在物品的组件里）。 */
        @Extra public net.minecraft.world.entity.EntityType<?> spawnEggType;

        public Properties spawnEgg(net.minecraft.world.entity.EntityType<?> type) {
            this.spawnEggType = type;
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
