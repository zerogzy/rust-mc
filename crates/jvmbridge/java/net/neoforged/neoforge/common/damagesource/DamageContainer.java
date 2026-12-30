package net.neoforged.neoforge.common.damagesource;

import net.minecraft.world.damagesource.DamageSource;
import net.rmc.Todo;

/**
 * 照 NeoForge 26.3 的同名类。一次受伤里每个事件、每个模组拿到的是新的一份，数值接着上一个的；护甲、格挡减了多少引擎不说，
 * 都是 0（openspec 变更 bridge-hooks 的 debt.md）。
 */
public class DamageContainer {
    public enum Reduction {
        INVULNERABILITY,
        ARMOR,
        ENCHANTMENTS,
        MOB_EFFECTS,
        ABSORPTION,
        INNATE_RESISTANCE
    }

    private final float originalDamage;
    private final DamageSource source;
    private float newDamage;
    private int invulnerabilityTicksAfterAttack = 20;
    private boolean sideEffects = true;

    public DamageContainer(DamageSource source, float originalDamage) {
        this.source = source;
        this.originalDamage = originalDamage;
        this.newDamage = originalDamage;
    }

    public float getOriginalDamage() {
        return this.originalDamage;
    }

    public DamageSource getSource() {
        return this.source;
    }

    public void setNewDamage(float damage) {
        if (!(damage >= 0.0F)) {
            throw new IllegalArgumentException("Damage cannot be negative.");
        }
        this.newDamage = damage;
    }

    public float getNewDamage() {
        return this.newDamage;
    }

    public void addModifier(Reduction type, IReductionFunction reductionFunction) {
        Todo.once("改护甲、附魔减多少伤害（DamageContainer.addModifier）");
    }

    public float getBlockedDamage() {
        return 0.0F;
    }

    public float getShieldDamage() {
        return 0.0F;
    }

    public void setPostAttackInvulnerabilityTicks(int ticks) {
        if (ticks < 0) {
            throw new IllegalArgumentException("Ticks cannot be negative.");
        }
        this.invulnerabilityTicksAfterAttack = ticks;
    }

    public int getPostAttackInvulnerabilityTicks() {
        return this.invulnerabilityTicksAfterAttack;
    }

    public void setShouldCauseSideEffects(boolean sideEffects) {
        Todo.once("受伤不出声、不击退（DamageContainer.setShouldCauseSideEffects）");
        this.sideEffects = sideEffects;
    }

    public boolean shouldCauseSideEffects() {
        return this.sideEffects;
    }

    public float getReduction(Reduction type) {
        return 0.0F;
    }
}
