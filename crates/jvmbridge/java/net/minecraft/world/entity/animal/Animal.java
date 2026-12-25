package net.minecraft.world.entity.animal;

import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.AgeableMob;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.BlockAndLightGetter;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelReader;
import net.rmc.Extra;
import rmc.bridge.Mobs;

/** 照原版 26.3 的同名类；求偶、繁殖在引擎里。 */
public abstract class Animal extends AgeableMob {
    protected Animal(EntityType<? extends Animal> type, Level level) {
        super(type, level);
    }

    public static AttributeSupplier.Builder createAnimalAttributes() {
        return Mob.createMobAttributes().add(net.minecraft.world.entity.ai.attributes.Attributes.TEMPT_RANGE, 10.0);
    }

    @Override
    public void aiStep() {
        super.aiStep();
    }

    /** 脚下是草方块 10，否则看亮度：引擎的 `WalkTarget::animal`。 */
    @Override
    public float getWalkTargetValue(BlockPos pos, LevelReader level) {
        return Mobs.superWalkTarget(0);
    }

    protected static boolean isBrightEnoughToSpawn(BlockAndLightGetter level, BlockPos pos) {
        return level.getRawBrightness(pos, 0) > 8;
    }

    @Override
    protected int getBaseExperienceReward(ServerLevel level) {
        return 1 + this.getRandom().nextInt(3);
    }

    public abstract boolean isFood(ItemStack itemStack);

    @Extra
    public final boolean rmcIsFood(ItemStack itemStack) {
        return this.isFood(itemStack);
    }
}
