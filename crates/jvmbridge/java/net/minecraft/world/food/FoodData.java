package net.minecraft.world.food;

import net.rmc.Extra;

/** 玩家的饥饿值，只读。 */
public class FoodData {
    private final int foodLevel;
    private final float saturationLevel;

    @Extra
    public FoodData(int foodLevel, float saturationLevel) {
        this.foodLevel = foodLevel;
        this.saturationLevel = saturationLevel;
    }

    public int getFoodLevel() {
        return this.foodLevel;
    }

    public float getSaturationLevel() {
        return this.saturationLevel;
    }

    public boolean needsFood() {
        return this.foodLevel < 20;
    }
}
