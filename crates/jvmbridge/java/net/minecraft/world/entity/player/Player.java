package net.minecraft.world.entity.player;

import java.util.OptionalInt;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.entity.ContainerUser;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.food.FoodData;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.InventoryMenu;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.entity.ContainerOpenersCounter;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import net.rmc.Extra;
import rmc.bridge.Ids;
import rmc.bridge.Menus;
import rmc.bridge.Native;

/**
 * 玩家。手里的东西、模式、潜行、位置每次现问；朝向由回调的入口先设好。重生、进世界时换一个新对象，旧的作废：
 * 对它的改动什么也不做，读到的是作废以前最后一次的数（compat-bridge-2 design.md D6）。
 */
public abstract class Player extends LivingEntity implements ContainerUser {
    private static Player current = new ServerPlayer();

    private final Abilities abilities = new Abilities();
    private final Inventory inventory = new Inventory(this);
    /** 没开界面时 containerMenu 是它。 */
    public final InventoryMenu inventoryMenu = new InventoryMenu();
    public AbstractContainerMenu containerMenu = this.inventoryMenu;
    /** 界面每刻问能不能开着时，引擎带过来的眼睛位置。 */
    private Vec3 eye;
    /** 最近一次问到的数，见 Native.playerNums。 */
    private double[] nums = new double[12];

    @Extra
    protected Player() {}

    /** 现在的玩家。 */
    @Extra
    public static Player rmcCurrent() {
        return current;
    }

    private static Player previous = current;

    /** 换一个新的玩家对象，旧的停在给的位置。 */
    @Extra
    public static void rmcReplace(double x, double y, double z) {
        previous = current;
        previous.rmcLeave();
        previous.nums = previous.nums.clone();
        previous.nums[0] = x;
        previous.nums[1] = y;
        previous.nums[2] = z;
        current = new ServerPlayer();
    }

    /** 上一个玩家对象（PlayerEvent.Clone 的 getOriginal）。 */
    @Extra
    public static Player rmcPrevious() {
        return previous;
    }

    @Extra
    @Override
    public int rmcTarget() {
        return this == current ? PLAYER_TARGET : NO_TARGET;
    }

    private double num(int i) {
        if (this == current) {
            double[] now = Native.playerNums();
            if (now == null) {
                throw new IllegalStateException("方块的回调里还拿不到玩家的位置和状态");
            }
            this.nums = now;
        }
        return this.nums[i];
    }

    @Override
    public EntityType<?> getType() {
        return EntityTypes.PLAYER;
    }

    @Override
    public Vec3 position() {
        double x = this.num(0);
        return new Vec3(x, this.nums[1], this.nums[2]);
    }

    @Override
    public float getHealth() {
        return (float) this.num(3);
    }

    public FoodData getFoodData() {
        int food = (int) this.num(5);
        return new FoodData(food, (float) this.nums[6]);
    }

    public boolean canEat(boolean canAlwaysEat) {
        return this.isCreative() || canAlwaysEat || this.getFoodData().needsFood();
    }

    public int getTicksFrozen() {
        return (int) this.num(10);
    }

    @Override
    public SoundSource getSoundSource() {
        return SoundSource.PLAYERS;
    }

    /** 每次调都按当前的模式更新；模组只读不写。 */
    public Abilities getAbilities() {
        boolean creative = this.isCreative();
        this.abilities.instabuild = creative;
        this.abilities.invulnerable = creative;
        this.abilities.mayfly = creative;
        return this.abilities;
    }

    public boolean isCreative() {
        return this == current && Native.creative();
    }

    @Override
    public boolean hasInfiniteMaterials() {
        return this.isCreative();
    }

    @Override
    public boolean isShiftKeyDown() {
        return this == current && Native.sneaking();
    }

    public boolean isSecondaryUseActive() {
        return this.isShiftKeyDown();
    }

    @Override
    public ItemStack getItemInHand(InteractionHand hand) {
        if (this != current) {
            return ItemStack.EMPTY;
        }
        int[] held = Native.held(hand.ordinal());
        return held[0] < 0 || held[1] <= 0 ? ItemStack.EMPTY : new ItemStack(Ids.item(held[0]), held[1], held[2], hand.ordinal());
    }

    @Override
    public void setItemInHand(InteractionHand hand, ItemStack itemStack) {
        if (this != current) {
            return;
        }
        if (itemStack.isEmpty()) {
            Native.setHeld(hand.ordinal(), -1, 0, 0);
        } else {
            Native.setHeld(hand.ordinal(), Ids.id(itemStack.getItem()), itemStack.getCount(), itemStack.getDamageValue());
        }
    }

    // ---- 菜单（compat-bridge-3 design.md D5） ----

    /** 打不开时是空的。 */
    public OptionalInt openMenu(MenuProvider provider) {
        return provider == null || this != current ? OptionalInt.empty() : Menus.open(this, provider);
    }

    public boolean hasContainerOpen() {
        return this.containerMenu != this.inventoryMenu;
    }

    @Override
    public boolean hasContainerOpen(ContainerOpenersCounter container, BlockPos blockPos) {
        return container.isOwnContainer(this);
    }

    @Override
    public double getContainerInteractionRange() {
        return this.blockInteractionRange();
    }

    /** 原版的属性默认 4.5，创造模式加 0.5。 */
    public double blockInteractionRange() {
        return this.isCreative() ? 5.0 : 4.5;
    }

    @Extra
    public void rmcEye(Vec3 eye) {
        this.eye = eye;
    }

    /** 方块的回调里拿不到位置，按够得着算：刚点到的。 */
    public boolean isWithinBlockInteractionRange(BlockPos pos, double buffer) {
        double maxRange = this.blockInteractionRange() + buffer;
        return this.eye == null || new AABB(pos).distanceToSqr(this.eye) < maxRange * maxRange;
    }

    public Inventory getInventory() {
        return this.inventory;
    }

    public boolean addItem(ItemStack itemStack) {
        return this.inventory.add(itemStack);
    }

    /** 引擎只有快捷栏上方的提示，聊天栏的也放那里。 */
    public void sendSystemMessage(Component message) {
        if (this == current) {
            Native.message(message.getString());
        }
    }

    public void sendOverlayMessage(Component message) {
        this.sendSystemMessage(message);
    }
}
