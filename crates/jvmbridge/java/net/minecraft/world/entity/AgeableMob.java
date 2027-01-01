package net.minecraft.world.entity;

import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.ServerLevelAccessor;
import net.rmc.Todo;
import rmc.bridge.Native;

/** 照原版 26.3 的同名类；年龄在引擎里，这里只知道是不是幼年。 */
public abstract class AgeableMob extends PathfinderMob {
    protected AgeableMob(EntityType<? extends AgeableMob> type, Level level) {
        super(type, level);
    }

    /** 引擎的繁殖自己生同一种，不调它（compat-bridge-4 design.md D5）。 */
    public abstract AgeableMob getBreedOffspring(ServerLevel level, AgeableMob partner);

    @Override
    public boolean isBaby() {
        return this.rmcBaby();
    }

    /** 一群有几只引擎记着，groupData 原样往上传。 */
    @Override
    public SpawnGroupData finalizeSpawn(
            ServerLevelAccessor level, DifficultyInstance difficulty, EntitySpawnReason spawnReason, SpawnGroupData groupData) {
        this.rmcBaby = Native.mobSuperFinalizeSpawn();
        return super.finalizeSpawn(level, difficulty, spawnReason, groupData);
    }

    /** 只分幼年和成年：幼年 -1，成年 0。 */
    public int getAge() {
        return this.isBaby() ? -1 : 0;
    }

    public void setBaby(boolean baby) {
        Todo.once("改生物是不是幼年（AgeableMob.setBaby）");
    }

    public void setAge(int newAge) {
        Todo.once("改生物的年龄（AgeableMob.setAge）");
    }
}
