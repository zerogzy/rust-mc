package net.neoforged.fml.loading;

/** FML 的同名类，只有模组用到的 getCurrent、isProduction。桥里总是正式环境。 */
public class FMLLoader {
    private static final FMLLoader CURRENT = new FMLLoader();

    private FMLLoader() {}

    public static FMLLoader getCurrent() {
        return CURRENT;
    }

    public boolean isProduction() {
        return true;
    }
}
