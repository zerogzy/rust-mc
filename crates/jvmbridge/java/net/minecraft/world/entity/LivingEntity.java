package net.minecraft.world.entity;

import net.minecraft.core.Holder;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.item.ItemStack;
import net.rmc.Extra;
import net.rmc.Todo;
import rmc.bridge.Native;

public abstract class LivingEntity extends Entity {
    @Extra
    protected LivingEntity() {}

    public ItemStack getItemInHand(InteractionHand hand) {
        return ItemStack.EMPTY;
    }

    public void setItemInHand(InteractionHand hand, ItemStack itemStack) {}

    public ItemStack getMainHandItem() {
        return this.getItemInHand(InteractionHand.MAIN_HAND);
    }

    public ItemStack getOffhandItem() {
        return this.getItemInHand(InteractionHand.OFF_HAND);
    }

    public boolean hasInfiniteMaterials() {
        return false;
    }

    public abstract float getHealth();

    public boolean isDeadOrDying() {
        return this.getHealth() <= 0.0F;
    }

    @Override
    public boolean isAlive() {
        return super.isAlive() && !this.isDeadOrDying();
    }

    public final boolean addEffect(MobEffectInstance newEffect) {
        return this.addEffect(newEffect, null);
    }

    /** 引擎里没有这个效果时返回 false；别的都算加上了（真的加在命令执行的时候）。 */
    public boolean addEffect(MobEffectInstance e, Entity source) {
        return this.rmcTarget() != NO_TARGET
                && Native.addEffect(this.rmcTarget(), e.getEffect().getRegisteredName(), e.getDuration(), e.getAmplifier(), e.isVisible(), e.showIcon());
    }

    public boolean removeEffect(Holder<MobEffect> effect) {
        return this.rmcTarget() != NO_TARGET && Native.removeEffect(this.rmcTarget(), effect.getRegisteredName());
    }

    public boolean removeAllEffects() {
        if (this.rmcTarget() >= 0) {
            Todo.once("对生物的 LivingEntity.removeAllEffects");
        }
        return this.rmcTarget() == PLAYER_TARGET && Native.clearEffects();
    }

    public boolean hasEffect(Holder<MobEffect> effect) {
        return this.getEffect(effect) != null;
    }

    public MobEffectInstance getEffect(Holder<MobEffect> effect) {
        if (this.rmcTarget() != PLAYER_TARGET) {
            Todo.once("查生物身上的效果（LivingEntity.getEffect）");
            return null;
        }
        int[] e = Native.effect(effect.getRegisteredName());
        return e == null ? null : new MobEffectInstance(effect, e[0], e[1]);
    }
}
