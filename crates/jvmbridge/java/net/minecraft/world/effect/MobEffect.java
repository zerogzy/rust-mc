package net.minecraft.world.effect;

/** 只当名字用：效果做什么在引擎里。 */
public class MobEffect {
    private final MobEffectCategory category;

    protected MobEffect(MobEffectCategory category, int color) {
        this.category = category;
    }

    public MobEffectCategory getCategory() {
        return this.category;
    }

    public boolean isBeneficial() {
        return this.category == MobEffectCategory.BENEFICIAL;
    }
}
