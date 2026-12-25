package javax.annotation;

import java.lang.annotation.Documented;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;

/** JSR 305 的同名注解：模组的类文件里引用了它，正式环境由 NeoForge 带的库提供。 */
@Documented
@Retention(RetentionPolicy.RUNTIME)
public @interface ParametersAreNonnullByDefault {
}
