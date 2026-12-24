package net.neoforged.neoforge.event.entity.living;

import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.LivingEntity;
import net.rmc.Extra;

public abstract class LivingDamageEvent extends LivingEvent {
    private LivingDamageEvent(LivingEntity entity) {
        super(entity);
    }

    /** 引擎只给实际扣掉的血，原来的伤害、格挡掉的都不知道：几个数都用它，格挡算 0。 */
    public static class Post extends LivingDamageEvent {
        private final DamageSource source;
        private final float damage;

        @Extra
        public Post(LivingEntity entity, DamageSource source, float damage) {
            super(entity);
            this.source = source;
            this.damage = damage;
        }

        public DamageSource getSource() {
            return this.source;
        }

        public float getOriginalDamage() {
            return this.damage;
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
