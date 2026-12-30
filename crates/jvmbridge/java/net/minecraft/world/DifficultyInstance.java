package net.minecraft.world;

import net.rmc.Extra;

/** 照原版 26.3 的同名类；区域难度由引擎算好（openspec 变更 bridge-hooks，design.md D5）。 */
public class DifficultyInstance {
    private final Difficulty base;
    private final float effectiveDifficulty;

    @Extra
    public DifficultyInstance(Difficulty base, float effectiveDifficulty) {
        this.base = base;
        this.effectiveDifficulty = effectiveDifficulty;
    }

    public Difficulty getDifficulty() {
        return this.base;
    }

    public float getEffectiveDifficulty() {
        return this.effectiveDifficulty;
    }

    public boolean isHard() {
        return this.effectiveDifficulty >= Difficulty.HARD.ordinal();
    }

    public boolean isHarderThan(float requiredDifficulty) {
        return this.effectiveDifficulty > requiredDifficulty;
    }

    public float getSpecialMultiplier() {
        if (this.effectiveDifficulty < 2.0F) {
            return 0.0F;
        }
        return this.effectiveDifficulty > 4.0F ? 1.0F : (this.effectiveDifficulty - 2.0F) / 2.0F;
    }
}
