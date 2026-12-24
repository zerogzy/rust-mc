package net.neoforged.fml.loading;

import net.neoforged.api.distmarker.Dist;

public class FMLEnvironment {
    public static Dist getDist() {
        return Dist.CLIENT;
    }

    public static boolean isProduction() {
        return true;
    }
}
