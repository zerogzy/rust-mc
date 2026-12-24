package net.minecraft.world.item.consume_effects;

import net.minecraft.core.Holder;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;

/** 原版的参数是一组效果（HolderSet），桥只有给一个的那种写法。 */
public final class RemoveStatusEffectsConsumeEffect implements ConsumeEffect {
    private final Holder<MobEffect> effect;

    public RemoveStatusEffectsConsumeEffect(Holder<MobEffect> only) {
        this.effect = only;
    }

    @Override
    public boolean apply(Level level, ItemStack stack, LivingEntity user) {
        return user.removeEffect(this.effect);
    }
}
