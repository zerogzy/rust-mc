package rmctest.gone;

import net.minecraft.world.InteractionResult;

/** 编的时候在、装的时候不在：build.rs 压 jar 时去掉 `gone/` 目录，用来测"找不到类"。 */
public final class Gone {
    private Gone() {}

    public static InteractionResult answer() {
        return InteractionResult.SUCCESS;
    }
}
