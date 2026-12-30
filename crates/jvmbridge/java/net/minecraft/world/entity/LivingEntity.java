package net.minecraft.world.entity;

import net.minecraft.core.Holder;
import net.minecraft.util.Prediction;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.phys.Vec3;
import net.rmc.Extra;
import net.rmc.Todo;
import rmc.bridge.Native;

public abstract class LivingEntity extends Entity {
    @Extra
    protected LivingEntity() {}

    /** 模组自己的生物：造得出来，放不进世界（{@link rmc.bridge.Entities#add}）。 */
    protected LivingEntity(EntityType<? extends LivingEntity> type, Level level) {
        super(type, level);
    }

    // ---- 走桥的生物（compat-bridge-4）：下面这些由模组的子类重写，桥在注册时或回调里调 ----

    public static net.minecraft.world.entity.ai.attributes.AttributeSupplier.Builder createLivingAttributes() {
        // 和引擎的 `AttributeSupplier::mob()` 列的一样，只有这两个；原版另有击退抗性、护甲等十几个，引擎里没写的就是默认值，
        // 这里也不列，登记出来的属性表才和引擎自己的起点逐项相同
        return net.minecraft.world.entity.ai.attributes.AttributeSupplier.builder()
                .add(net.minecraft.world.entity.ai.attributes.Attributes.MAX_HEALTH)
                .add(net.minecraft.world.entity.ai.attributes.Attributes.MOVEMENT_SPEED);
    }

    public boolean isBaby() {
        return false;
    }

    public float getAgeScale() {
        return this.isBaby() ? 0.5F : 1.0F;
    }

    protected EntityDimensions getDefaultDimensions(Pose pose) {
        return this.getType().getDimensions().scale(this.getAgeScale());
    }

    /** 引擎自己走物理和 AI，这里什么都不做；模组重写的每刻调一次。 */
    public void aiStep() {}

    public void travel(Vec3 input) {}

    protected float getSoundVolume() {
        return 1.0F;
    }

    /** 原型上（注册时问音调的倍数，openspec 变更 bridge-hooks，design.md D7）没有随机的那一点。 */
    public float getVoicePitch() {
        float jitter = this.rmcTarget() == NO_TARGET ? 0.0F : (this.getRandom().nextFloat() - this.getRandom().nextFloat()) * 0.2F;
        return jitter + (this.isBaby() ? 1.5F : 1.0F);
    }

    @Extra
    public final float rmcSoundVolume() {
        return this.getSoundVolume();
    }

    protected net.minecraft.sounds.SoundEvent getHurtSound(net.minecraft.world.damagesource.DamageSource source) {
        return null;
    }

    protected net.minecraft.sounds.SoundEvent getDeathSound() {
        return null;
    }

    protected boolean shouldDropLoot(net.minecraft.server.level.ServerLevel level) {
        return !this.isBaby();
    }

    protected int getBaseExperienceReward(net.minecraft.server.level.ServerLevel level) {
        return 0;
    }

    @Extra
    public final EntityDimensions rmcDimensions() {
        return this.getDefaultDimensions(Pose.STANDING);
    }

    @Extra
    public final net.minecraft.sounds.SoundEvent rmcHurtSound() {
        return this.getHurtSound(net.minecraft.world.damagesource.DamageSources.rmcOf("generic"));
    }

    @Extra
    public final net.minecraft.sounds.SoundEvent rmcDeathSound() {
        return this.getDeathSound();
    }

    @Extra
    public final boolean rmcShouldDropLoot() {
        return this.shouldDropLoot(net.minecraft.server.level.ServerLevel.INSTANCE);
    }

    /** 开始按住用（openspec 变更 bridge-hooks，design.md D4）。只有正在用物品的玩家能，见 {@link net.minecraft.world.entity.player.Player}。 */
    public void startUsingItem(InteractionHand hand) {}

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

    /** 引擎的掉落没有扔的方向，掉在脚下；创造模式的玩家也照掉。返回的不在世界里，对它的改动不起作用。 */
    public ItemEntity drop(ItemStack itemStack, boolean thrownFromHand, Prediction prediction) {
        if (itemStack.isEmpty()) {
            return null;
        }
        Vec3 p = this.position();
        ItemEntity out = new ItemEntity(this.level(), p.x, p.y, p.z, itemStack);
        this.level().addFreshEntity(out);
        return out;
    }

    public boolean hasInfiniteMaterials() {
        return false;
    }

    public abstract float getHealth();

    /** 只有死亡事件里能改（取消死亡以后留多少血，openspec 变更 bridge-hooks）；NaN 是没改过。 */
    private boolean rmcDying;
    private float rmcRevived = Float.NaN;

    public void setHealth(float health) {
        if (!this.rmcDying) {
            Todo.once("死亡事件以外改血量（LivingEntity.setHealth）");
            return;
        }
        this.rmcRevived = Math.max(health, 0.0F);
    }

    /** 在死亡事件里做 body；返回它给的血量，没给是 NaN。 */
    @Extra
    public final float rmcWhileDying(Runnable body) {
        this.rmcDying = true;
        this.rmcRevived = Float.NaN;
        try {
            body.run();
            return this.rmcRevived;
        } finally {
            this.rmcDying = false;
        }
    }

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
        return this.rmcPresent() && Native.clearEffects(this.rmcTarget());
    }

    public boolean hasEffect(Holder<MobEffect> effect) {
        return this.getEffect(effect) != null;
    }

    public MobEffectInstance getEffect(Holder<MobEffect> effect) {
        if (!this.rmcPresent()) {
            Todo.once("查生物身上的效果（LivingEntity.getEffect）");
            return null;
        }
        int[] e = Native.effect(this.rmcTarget(), effect.getRegisteredName());
        return e == null ? null : new MobEffectInstance(effect, e[0], e[1]);
    }
}
