package net.neoforged.fml.common;

import java.lang.annotation.ElementType;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.lang.annotation.Target;
import net.neoforged.api.distmarker.Dist;

@Retention(RetentionPolicy.RUNTIME)
@Target(ElementType.TYPE)
public @interface Mod {
    /** 模组 id。 */
    String value();

    /** 在哪一边加载，默认两边都加载。 */
    Dist[] dist() default {Dist.CLIENT, Dist.DEDICATED_SERVER};
}
