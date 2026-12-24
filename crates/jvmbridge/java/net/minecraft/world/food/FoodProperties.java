package net.minecraft.world.food;

public record FoodProperties(int nutrition, float saturation, boolean canAlwaysEat) {
    public static class Builder {
        private int nutrition;
        private float saturationModifier;
        private boolean canAlwaysEat;

        public Builder nutrition(int nutrition) {
            this.nutrition = nutrition;
            return this;
        }

        public Builder saturationModifier(float saturationModifier) {
            this.saturationModifier = saturationModifier;
            return this;
        }

        public Builder alwaysEdible() {
            this.canAlwaysEat = true;
            return this;
        }

        /** 饱和 = 营养 × 系数 × 2（FoodConstants.saturationByModifier）。 */
        public FoodProperties build() {
            return new FoodProperties(this.nutrition, this.nutrition * this.saturationModifier * 2.0F, this.canAlwaysEat);
        }
    }
}
