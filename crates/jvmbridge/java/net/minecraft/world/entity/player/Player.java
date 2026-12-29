package net.minecraft.world.entity.player;

import java.util.OptionalInt;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.entity.ContainerUser;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.food.FoodData;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.InventoryMenu;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.entity.ContainerOpenersCounter;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import net.rmc.Extra;
import rmc.bridge.Ids;
import rmc.bridge.Menus;
import rmc.bridge.Native;
import rmc.bridge.People;
import rmc.bridge.Sides;

/**
 * 玩家。手里的东西、模式、潜行、位置每次现问；朝向由回调的入口先设好。重生、进世界时换一个新对象，旧的作废：
 * 对它的改动什么也不做，读到的是作废以前最后一次的数（compat-bridge-2 design.md D6）。每人一个，引擎在办别人的事时，
 * 他的也像作废的那样（openspec 变更 bridge-players）。
 */
public abstract class Player extends LivingEntity implements ContainerUser {
    private final Abilities abilities = new Abilities();
    private final Inventory inventory = new Inventory(this);
    /** 没开界面时 containerMenu 是它。 */
    public final InventoryMenu inventoryMenu = new InventoryMenu();
    public AbstractContainerMenu containerMenu = this.inventoryMenu;
    /** 界面每刻问能不能开着时，引擎带过来的眼睛位置。 */
    private Vec3 eye;
    /** 最近一次问到的数，见 Native.playerNums。 */
    private double[] nums = new double[12];

    /** 这个对象是谁的，重生以后的新对象还是他的。 */
    private final People.Person person = People.person();

    @Extra
    protected Player() {}

    /** 现在的玩家。 */
    @Extra
    public static Player rmcCurrent() {
        return People.current();
    }

    /** 引擎现在办的就是他的事，而且他没有换过新对象：只有这时读得到、改得动。 */
    private boolean live() {
        return this == People.current();
    }

    /** 服务端和客户端的预测共用这一个玩家对象，世界跟着现在是哪一边走。 */
    @Override
    public Level level() {
        return Sides.level();
    }

    /** 坐没坐着由服务端说，预测里不改两边共用的这一份。 */
    @Override
    public boolean startRiding(Entity entityToRide, boolean force, boolean sendEventAndTriggers) {
        return !Sides.client() && super.startRiding(entityToRide, force, sendEventAndTriggers);
    }

    @Override
    public void stopRiding() {
        if (!Sides.client()) {
            super.stopRiding();
        }
    }

    @Extra
    public People.Person rmcPerson() {
        return this.person;
    }

    /** 作废，停在给的位置。 */
    @Extra
    public void rmcPark(double x, double y, double z) {
        this.rmcLeave();
        this.nums = this.nums.clone();
        this.nums[0] = x;
        this.nums[1] = y;
        this.nums[2] = z;
    }

    @Extra
    @Override
    public int rmcTarget() {
        return this.live() ? PLAYER_TARGET : NO_TARGET;
    }

    private double num(int i) {
        if (this.live()) {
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
        Vec3 at = this.live() ? null : People.at(this);
        if (at != null) {
            return at;
        }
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
        return this.live() && Native.creative();
    }

    @Override
    public boolean hasInfiniteMaterials() {
        return this.isCreative();
    }

    @Override
    public boolean isShiftKeyDown() {
        return this.live() && Native.sneaking();
    }

    public boolean isSecondaryUseActive() {
        return this.isShiftKeyDown();
    }

    @Override
    public ItemStack getItemInHand(InteractionHand hand) {
        if (!this.live()) {
            return ItemStack.EMPTY;
        }
        int[] held = Native.held(hand.ordinal());
        return held[0] < 0 || held[1] <= 0 ? ItemStack.EMPTY : new ItemStack(Ids.item(held[0]), held[1], held[2], hand.ordinal());
    }

    @Override
    public void setItemInHand(InteractionHand hand, ItemStack itemStack) {
        if (!this.live()) {
            return;
        }
        if (itemStack.isEmpty()) {
            Native.setHeld(hand.ordinal(), -1, 0, 0);
        } else {
            Native.setHeld(hand.ordinal(), Ids.id(itemStack.getItem()), itemStack.getCount(), itemStack.getDamageValue());
        }
    }

    // ---- 菜单（compat-bridge-3 design.md D5） ----

    /** 打不开时是空的；客户端那边原版也什么都不做。 */
    public OptionalInt openMenu(MenuProvider provider) {
        return provider == null || Sides.client() || !this.live() ? OptionalInt.empty() : Menus.open(this, provider);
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
        if (this.live()) {
            Native.message(message.getString());
        }
    }

    public void sendOverlayMessage(Component message) {
        this.sendSystemMessage(message);
    }
}
