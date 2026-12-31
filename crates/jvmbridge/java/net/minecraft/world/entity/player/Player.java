package net.minecraft.world.entity.player;

import java.util.OptionalInt;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerLevel;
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
 * 对它的改动什么也不做，读到的是作废以前最后一次的数（compat-bridge-2 design.md D6）。每人一个（openspec 变更 bridge-players），
 * 引擎在办别人的事时他的照样读得到、改得动，读到的最多晚一刻（openspec 变更 bridge-threading，design.md D5）；只有换手上的东西、
 * 开菜单、坐下要正在办他的事。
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

    /** 引擎现在办的就是他的事，而且他没有换过新对象。 */
    private boolean live() {
        return this == People.current();
    }

    /** 客户端的玩家，或者在预测里（两边在同一条线程上时共用一个对象）。 */
    private boolean client() {
        return this.person.client() || Sides.client();
    }

    @Override
    public Level level() {
        return this.client() ? ClientLevel.INSTANCE : ServerLevel.INSTANCE;
    }

    /** 坐没坐着由服务端说，客户端不改。 */
    @Override
    public boolean startRiding(Entity entityToRide, boolean force, boolean sendEventAndTriggers) {
        return !this.client() && super.startRiding(entityToRide, force, sendEventAndTriggers);
    }

    @Override
    public void stopRiding() {
        if (!this.client()) {
            super.stopRiding();
        }
    }

    /** 客户端的看服务端的他。 */
    @Override
    public Entity getVehicle() {
        if (!this.person.client()) {
            return super.getVehicle();
        }
        Player p = People.onServer(this);
        return p == null ? null : p.getVehicle();
    }

    @Override
    public boolean isPassenger() {
        return this.getVehicle() != null;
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
        return People.target(this);
    }

    private double num(int i) {
        int target = this.rmcTarget();
        if (target != NO_TARGET) {
            double[] now = Native.playerNums(target);
            if (now != null) {
                this.nums = now;
            } else if (this.live()) {
                throw new IllegalStateException("方块的回调里还拿不到玩家的位置和状态");
            }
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
        return this.rmcPresent() && Native.creative(this.rmcTarget());
    }

    @Override
    public boolean hasInfiniteMaterials() {
        return this.isCreative();
    }

    @Override
    public boolean isShiftKeyDown() {
        return this.rmcPresent() && Native.sneaking(this.rmcTarget());
    }

    public boolean isSecondaryUseActive() {
        return this.isShiftKeyDown();
    }

    @Override
    public ItemStack getItemInHand(InteractionHand hand) {
        if (!this.rmcPresent()) {
            return ItemStack.EMPTY;
        }
        int[] held = Native.held(this.rmcTarget(), hand.ordinal());
        // 别人手里的是一份抄件，改了不算
        int from = this.live() ? hand.ordinal() : -1;
        return held[0] < 0 || held[1] <= 0 ? ItemStack.EMPTY : ItemStack.rmcHeld(held, from);
    }

    @Override
    public void setItemInHand(InteractionHand hand, ItemStack itemStack) {
        if (!this.live()) {
            return;
        }
        if (itemStack.isEmpty()) {
            Native.setHeld(hand.ordinal(), -1, 0, 0, 0);
        } else {
            Native.setHeld(hand.ordinal(), Ids.id(itemStack.getItem()), itemStack.getCount(), itemStack.getDamageValue(), itemStack.rmcData());
            java.lang.ref.Reference.reachabilityFence(itemStack);
        }
    }

    /** 不在 stepOn、entityInside 里时 Native 那边什么都不做，接着走别的路。 */
    @Extra
    @Override
    public boolean rmcTouching() {
        return this.live();
    }

    /** 照 NeoForge：时长是负数的不开始，0 的下一刻就用完。吃得下的食物走引擎的吃，用完了才结算得了（bridge-hooks design.md D4）。 */
    @Override
    public void startUsingItem(InteractionHand hand) {
        ItemStack itemStack = this.getItemInHand(hand);
        int ticks = itemStack.isEmpty() ? -1 : itemStack.getItem().getUseDuration(itemStack, this);
        if (ticks < 0 || !this.live()) {
            return;
        }
        if (!itemStack.getItem().rmcIsConsumable() || Native.superUseItem() != 2) {
            Native.startUsing(ticks);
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
        if (this.rmcPresent()) {
            Native.message(this.rmcTarget(), message.getString());
        }
    }

    public void sendOverlayMessage(Component message) {
        this.sendSystemMessage(message);
    }
}
