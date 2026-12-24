package net.minecraft.world.item;

import net.minecraft.core.Holder;
import net.minecraft.core.TypedInstance;
import net.minecraft.core.component.DataComponentType;
import net.minecraft.core.component.DataComponents;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.level.ItemLike;
import net.rmc.Extra;
import rmc.bridge.Ids;
import rmc.bridge.Native;

/**
 * 一叠物品。从玩家手里拿来的带着是哪只手，减数量、磨损都写回引擎；copy() 和自己新建的只改自己。
 */
public final class ItemStack implements TypedInstance<Item> {
    public static final ItemStack EMPTY = new ItemStack(null, 0, 0, -1);

    private final Item item;
    private int count;
    private int damage;
    /** 0 主手，1 副手，-1 不在手里。 */
    private final int hand;

    public ItemStack(ItemLike item) {
        this(item, 1);
    }

    public ItemStack(ItemLike item, int count) {
        this(item.asItem(), count, 0, -1);
    }

    @Extra
    public ItemStack(Item item, int count, int damage, int hand) {
        this.item = item;
        this.count = count;
        this.damage = damage;
        this.hand = hand;
    }

    @Extra
    public int rmcHand() {
        return this.hand;
    }

    /** 引擎改过手里这一叠以后，把数量和磨损读回来。 */
    @Extra
    public void rmcRefresh() {
        int[] now = Native.held(this.hand);
        this.count = now[0] < 0 ? 0 : now[1];
        this.damage = now[2];
    }

    public boolean isEmpty() {
        return this == EMPTY || this.item == Items.AIR || this.count <= 0;
    }

    public Item getItem() {
        return this.isEmpty() ? Items.AIR : this.item;
    }

    @Override
    public Holder<Item> typeHolder() {
        return this.getItem().builtInRegistryHolder();
    }

    public ItemStack copy() {
        return this.isEmpty() ? EMPTY : new ItemStack(this.item, this.count, this.damage, -1);
    }

    public ItemStack copyWithCount(int count) {
        if (this.isEmpty()) {
            return EMPTY;
        }
        ItemStack copy = this.copy();
        copy.count = count;
        return copy;
    }

    public ItemStack split(int amount) {
        int taken = Math.min(amount, this.getCount());
        ItemStack out = this.copyWithCount(taken);
        this.shrink(taken);
        return out;
    }

    public int getCount() {
        return this.isEmpty() ? 0 : this.count;
    }

    public void setCount(int count) {
        if (this.hand >= 0 && count < this.count) {
            Native.shrinkHeld(this.hand, this.count - Math.max(count, 0));
        } else if (this.hand >= 0 && count > this.count) {
            Native.setHeld(this.hand, Ids.id(this.item), count, this.damage);
        }
        this.count = count;
    }

    public void grow(int amount) {
        this.setCount(this.getCount() + amount);
    }

    public void shrink(int amount) {
        this.grow(-amount);
    }

    public void consume(int amount, LivingEntity owner) {
        if (owner == null || !owner.hasInfiniteMaterials()) {
            this.shrink(amount);
        }
    }

    public int getMaxStackSize() {
        return this.getItem().getDefaultMaxStackSize();
    }

    public boolean isStackable() {
        return this.getMaxStackSize() > 1 && (!this.isDamageableItem() || !this.isDamaged());
    }

    public boolean isDamageableItem() {
        return this.getMaxDamage() > 0;
    }

    public boolean isDamaged() {
        return this.isDamageableItem() && this.damage > 0;
    }

    public int getDamageValue() {
        return this.damage;
    }

    public int getMaxDamage() {
        return this.getItem().properties.maxDamage;
    }

    public void hurtAndBreak(int amount, LivingEntity owner, InteractionHand hand) {
        this.hurtAndBreak(amount, owner, hand.asEquipmentSlot());
    }

    /** 创造模式不磨损，耐久附魔由引擎算；坏掉的声音也是引擎放。 */
    public void hurtAndBreak(int amount, LivingEntity owner, EquipmentSlot slot) {
        if (!this.isDamageableItem() || owner.hasInfiniteMaterials()) {
            return;
        }
        if (this.hand >= 0) {
            Native.hurtHeld(this.hand, amount);
            this.rmcRefresh();
        } else {
            this.damage += amount;
            if (this.damage >= this.getMaxDamage()) {
                this.count--;
                this.damage = 0;
            }
        }
    }

    /** 只有模组用到的几个组件，值由物品得出。 */
    @SuppressWarnings("unchecked")
    public <T> T get(DataComponentType<? extends T> type) {
        if (this.isEmpty()) {
            return null;
        }
        Object value = null;
        if (type == DataComponents.DYE) {
            value = dye(this.item);
        } else if (type == DataComponents.MAX_STACK_SIZE) {
            value = this.getMaxStackSize();
        } else if (this.isDamageableItem() && type == DataComponents.MAX_DAMAGE) {
            value = this.getMaxDamage();
        } else if (this.isDamageableItem() && type == DataComponents.DAMAGE) {
            value = this.damage;
        } else if (type == DataComponents.FOOD) {
            value = this.item.properties.food;
        } else if (type == DataComponents.CONSUMABLE) {
            value = this.item.properties.consumable();
        }
        return (T) value;
    }

    private static DyeColor dye(Item item) {
        String name = item.toString();
        for (DyeColor color : DyeColor.values()) {
            if (name.equals("minecraft:" + color.getName() + "_dye")) {
                return color;
            }
        }
        return null;
    }

    @Override
    public String toString() {
        return this.getCount() + " " + this.getItem();
    }
}
