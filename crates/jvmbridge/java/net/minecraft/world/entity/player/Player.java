package net.minecraft.world.entity.player;

import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.ItemStack;
import net.rmc.Extra;
import rmc.bridge.Ids;
import rmc.bridge.Native;

/** 引擎正在处理的那次操作的玩家。手里的东西、模式、潜行每次现问；朝向由回调的入口先设好。 */
public abstract class Player extends LivingEntity {
    @Extra
    public static final Player INSTANCE = new ServerPlayer();

    private final Abilities abilities = new Abilities();

    @Extra
    protected Player() {}

    /** 每次调都按当前的模式更新；模组只读不写。 */
    public Abilities getAbilities() {
        boolean creative = this.isCreative();
        this.abilities.instabuild = creative;
        this.abilities.invulnerable = creative;
        this.abilities.mayfly = creative;
        return this.abilities;
    }

    public boolean isCreative() {
        return Native.creative();
    }

    @Override
    public boolean hasInfiniteMaterials() {
        return Native.creative();
    }

    @Override
    public boolean isShiftKeyDown() {
        return Native.sneaking();
    }

    public boolean isSecondaryUseActive() {
        return this.isShiftKeyDown();
    }

    @Override
    public ItemStack getItemInHand(InteractionHand hand) {
        int[] held = Native.held(hand.ordinal());
        return held[0] < 0 || held[1] <= 0 ? ItemStack.EMPTY : new ItemStack(Ids.item(held[0]), held[1], held[2], hand.ordinal());
    }

    @Override
    public void setItemInHand(InteractionHand hand, ItemStack itemStack) {
        if (itemStack.isEmpty()) {
            Native.setHeld(hand.ordinal(), -1, 0, 0);
        } else {
            Native.setHeld(hand.ordinal(), Ids.id(itemStack.getItem()), itemStack.getCount(), itemStack.getDamageValue());
        }
    }
}
