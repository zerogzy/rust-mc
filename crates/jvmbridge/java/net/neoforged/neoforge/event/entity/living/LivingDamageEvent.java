package net.neoforged.neoforge.event.entity.living;

import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.LivingEntity;
import net.rmc.Extra;

public abstract class LivingDamageEvent extends LivingEvent {
    private LivingDamageEvent(LivingEntity entity) {
        super(entity);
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

        public float getShieldDamage() {
            return 0.0F;
        }
    }
}
