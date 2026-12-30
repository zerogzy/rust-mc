package net.neoforged.neoforge.event.entity.living;

import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.LivingEntity;
import net.neoforged.neoforge.common.damagesource.DamageContainer;
import net.rmc.Extra;

public abstract class LivingDamageEvent extends LivingEvent {
    private LivingDamageEvent(LivingEntity entity) {
        super(entity);
    }

    /** 扣血之前，能改扣多少。 */
    public static class Pre extends LivingDamageEvent {
        private final DamageContainer container;

        public Pre(LivingEntity entity, DamageContainer container) {
            super(entity);
            this.container = container;
        }

        public DamageContainer getContainer() {
            return this.container;
        }

        public DamageSource getSource() {
            return this.container.getSource();
        }

        public float getNewDamage() {
            return this.container.getNewDamage();
        }

        public float getOriginalDamage() {
            return this.container.getOriginalDamage();
        }

        public void setNewDamage(float newDamage) {
            this.container.setNewDamage(newDamage);
        }
    }

    /** 引擎给原来的伤害和实际扣掉的血；格挡掉的不知道，算 0。 */
    public static class Post extends LivingDamageEvent {
        private final DamageSource source;
        private final float damage;
        private final float original;

        @Extra
        public Post(LivingEntity entity, DamageSource source, float damage, float original) {
            super(entity);
            this.source = source;
            this.damage = damage;
            this.original = original;
        }

        public DamageSource getSource() {
            return this.source;
        }

        public float getOriginalDamage() {
            return this.original;
        }

        public float getInflictedDamage() {
            return this.damage;
        }

        public float getHealthDamage() {
            return this.damage;
        }

        public float getBlockedDamage() {
            return 0.0F;
        }

        /** 引擎不能关掉受伤的声音、击退。 */
        public boolean shouldCauseSideEffects() {
            return true;
        }

        /** 引擎没给，原版的默认值。 */
        public int getPostAttackInvulnerabilityTicks() {
            return 20;
        }

        /** 引擎没给。 */
        public float getReduction(DamageContainer.Reduction reduction) {
            return 0.0F;
        }

        public float getShieldDamage() {
            return 0.0F;
        }
    }
}
