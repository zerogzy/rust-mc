package net.neoforged.neoforge.common.world;

import net.minecraft.world.level.biome.MobSpawnSettings;
import net.rmc.Extra;

/**
 * NeoForge 的同名类：一个群系可以被修改器改的那部分。桥里只有生物生成这一项；
 * 气候、环境属性、特效、地物（getClimateSettings、getAttributes、getSpecialEffects、getGenerationSettings）都没做，
 * ModifiableBiomeInfo 本身的方法（get、applyBiomeModifiers 等）也没有。
 */
public class ModifiableBiomeInfo {
    private ModifiableBiomeInfo() {}

    /** NeoForge 里是带四个成分的记录，桥里只当外壳。 */
    public static final class BiomeInfo {
        private BiomeInfo() {}

        public static class Builder {
            private final MobSpawnSettingsBuilder mobSpawnSettings = new MobSpawnSettingsBuilder(new MobSpawnSettings.Builder().build());

            /** NeoForge 里只能 copyOf 一个现有的群系；桥里由 rmc.bridge.BiomeModifiers 建一个空的。 */
            @Extra
            public Builder() {}

            public MobSpawnSettingsBuilder getMobSpawnSettings() {
                return this.mobSpawnSettings;
            }
        }
    }
}
