package net.neoforged.bus.api;

import java.lang.annotation.ElementType;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.lang.annotation.Target;

@Retention(RetentionPolicy.RUNTIME)
@Target(ElementType.METHOD)
public @interface SubscribeEvent {
    EventPriority priority() default EventPriority.NORMAL;

    /** 取消了的也要。只管同一个模组的：引擎里事件一被取消，后面的模组就收不到了（bridge-hooks 的 debt.md）。 */
    boolean receiveCanceled() default false;
}
