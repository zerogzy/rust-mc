package net.minecraft.world.item;

import io.netty.handler.codec.DecoderException;
import io.netty.handler.codec.EncoderException;
import java.lang.ref.Reference;
import java.util.List;
import net.minecraft.core.Holder;
import net.minecraft.core.TypedInstance;
import net.minecraft.core.component.DataComponentType;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.alchemy.PotionContents;
import net.minecraft.world.item.alchemy.Potions;
import net.minecraft.world.level.ItemLike;
import net.rmc.Extra;
import net.rmc.Todo;
import rmc.bridge.Ids;
import rmc.bridge.ItemData;
import rmc.bridge.Native;
import rmc.bridge.People;

/**
 * 一叠物品。从玩家手里拿来的带着是哪只手，减数量、磨损都写回引擎；copy() 和自己新建的只改自己。
 */
public final class ItemStack implements TypedInstance<Item> {
    public static final ItemStack EMPTY = new ItemStack(null, 0, 0, -1);

    private static final StreamCodec<RegistryFriendlyByteBuf, Item> ITEM = ByteBufCodecs.registry(Registries.ITEM);
    /** 个数，不空的后面是名字和磨损。原版写的是编号和全部组件，桥里没有。 */
    public static final StreamCodec<RegistryFriendlyByteBuf, ItemStack> OPTIONAL_STREAM_CODEC = StreamCodec.of((output, s) -> {
        output.writeVarInt(s.isEmpty() ? 0 : s.count);
        if (!s.isEmpty()) {
            ITEM.encode(output, s.item);
            output.writeVarInt(s.damage);
        }
    }, input -> {
        int count = input.readVarInt();
        return count <= 0 ? ItemStack.EMPTY : new ItemStack(ITEM.decode(input), count, input.readVarInt(), -1);
    });
    public static final StreamCodec<RegistryFriendlyByteBuf, ItemStack> STREAM_CODEC = StreamCodec.of((output, s) -> {
        if (s.isEmpty()) {
            throw new EncoderException("Empty ItemStack not allowed");
        }
        OPTIONAL_STREAM_CODEC.encode(output, s);
    }, input -> {
        ItemStack s = OPTIONAL_STREAM_CODEC.decode(input);
        if (s.isEmpty()) {
            throw new DecoderException("Empty ItemStack not allowed");
        }
        return s;
    });
    public static final StreamCodec<RegistryFriendlyByteBuf, List<ItemStack>> OPTIONAL_LIST_STREAM_CODEC = OPTIONAL_STREAM_CODEC.apply(ByteBufCodecs.list());

    private Item item;
    private int count;
    private int damage;
    /** 0 主手，1 副手，-1 不在手里。 */
    private final int hand;
    /** 引擎的 Stack.tag（哪张地图）和 Stack.data（名字、组件、装着的东西；null 是没有），只跟着搬。 */
    private int tag;
    private ItemData data;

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

    /** 从第 at 个数开始的 [物品, 数量, 磨损, tag, 句柄]；data 是句柄收下以后的。 */
    @Extra
    public static ItemStack rmcOf(int[] n, int at, ItemData data) {
        if (n[at] < 0 || n[at + 1] <= 0) {
            return EMPTY;
        }
        ItemStack out = new ItemStack(Ids.item(n[at]), n[at + 1], n[at + 2], -1);
        out.tag = n[at + 3];
        out.data = data;
        return out;
    }

    /** 反过来；空的是 [-1, 0, 0, 0, 0]。 */
    @Extra
    public int[] rmcNumbers() {
        return this.isEmpty() ? new int[] {-1, 0, 0, 0, 0} : new int[] {Ids.id(this.item), this.count, this.damage, this.tag, ItemData.number(this.data)};
    }

    @Extra
    public int rmcHand() {
        return this.hand;
    }

    /** 引擎改过手里这一叠以后，把数量和磨损读回来。 */
    @Extra
    public void rmcRefresh() {
        // 连着手的只有正在处理的那个人的（Player.getItemInHand）
        int[] now = Native.held(People.current().rmcTarget(), this.hand);
        ItemData.of(now[3]);
        this.count = now[0] < 0 ? 0 : now[1];
        this.damage = now[2];
    }

    /** Native.held 说的手上那一叠。 */
    @Extra
    public static ItemStack rmcHeld(int[] now, int hand) {
        ItemStack out = new ItemStack(Ids.item(now[0]), now[1], now[2], hand);
        out.data = ItemData.of(now[3]);
        return out;
    }

    /** 句柄。交给本地方法的，后面要跟一句 Reference.reachabilityFence(这一叠)。 */
    @Extra
    public int rmcData() {
        return this.isEmpty() ? 0 : ItemData.number(this.data);
    }

    @Extra
    public ItemData rmcItemData() {
        return this.isEmpty() ? null : this.data;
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
        if (this.isEmpty()) {
            return EMPTY;
        }
        ItemStack copy = new ItemStack(this.item, this.count, this.damage, -1);
        copy.tag = this.tag;
        copy.data = this.data;
        return copy;
    }

    public ItemStack copyAndClear() {
        if (this.isEmpty()) {
            return EMPTY;
        }
        ItemStack copy = this.copy();
        this.setCount(0);
        return copy;
    }

    public static boolean isSameItem(ItemStack a, ItemStack b) {
        return a.getItem() == b.getItem();
    }

    /** 引擎的组件是磨损、tag 和 data；内容一样的是同一个对象。 */
    public static boolean isSameItemSameComponents(ItemStack a, ItemStack b) {
        return isSameItem(a, b) && (a.isEmpty() && b.isEmpty() || a.damage == b.damage && a.tag == b.tag && a.data == b.data);
    }

    public void limitSize(int maxStackSize) {
        if (!this.isEmpty() && this.getCount() > maxStackSize) {
            this.setCount(maxStackSize);
        }
    }

    public Component getHoverName() {
        String title = this.data != null && !this.isEmpty() ? Native.titleText(this.data.number) : null;
        Reference.reachabilityFence(this);
        return title != null ? Component.literal(title) : this.getItem().getName(this);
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
            Native.setHeld(this.hand, Ids.id(this.item), count, this.damage, ItemData.number(this.data));
            Reference.reachabilityFence(this);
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
        } else if (type == DataComponents.POTION_CONTENTS) {
            value = this.item.toString().equals(WATER_BOTTLE) ? new PotionContents(Potions.WATER) : this.potion();
        }
        return (T) value;
    }

    /** 没装原版扩展模组时没有药水，装水的瓶子是农夫琐事2 的（sim::item::WATER_BOTTLE）；它也没装就没有水瓶。 */
    private static final String WATER_BOTTLE = "farmers_dislikes:water_bottle";

    /** 只有磨损，和指名的药水（没装原版扩展模组时只有水）；别的组件引擎还存不了。返回原来的值。 */
    public <T> T set(DataComponentType<T> type, T value) {
        T old = this.get(type);
        if (this.isEmpty()) {
            return old;
        }
        if (type == DataComponents.DAMAGE && this.hand < 0) {
            this.damage = (Integer) value;
        } else if (type != DataComponents.POTION_CONTENTS || this.hand >= 0 || !this.setPotion((PotionContents) value)) {
            Todo.once("改物品的组件 " + type + "（ItemStack.set）");
        }
        return old;
    }

    private PotionContents potion() {
        int id = Ids.idOrMissing(this.item);
        PotionContents out = id < 0 ? null : PotionContents.rmcOf(Native.potion(id, ItemData.number(this.data)));
        Reference.reachabilityFence(this);
        return out;
    }

    private boolean setPotion(PotionContents value) {
        int id = Ids.idOrMissing(this.item);
        int now = id >= 0 && value != null && value.potion().isPresent() ? Native.withPotion(id, ItemData.number(this.data), value.potion().get().getRegisteredName()) : -1;
        Reference.reachabilityFence(this);
        if (now >= 0) {
            this.data = ItemData.of(now);
            return true;
        }
        if (value != null && this.item == Items.POTION && value.is(Potions.WATER) && Native.itemByName(WATER_BOTTLE) >= 0) {
            this.item = Ids.item(WATER_BOTTLE);
            return true;
        }
        return false;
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
