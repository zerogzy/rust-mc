package net.rmc;

import java.lang.annotation.ElementType;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.lang.annotation.Target;

/** 桥自己要用、原版 26.3 没有（或者原版不公开）的成员。链接检查工具靠它区分"故意加的"和"写错了的"。 */
@Retention(RetentionPolicy.CLASS)
@Target({ElementType.TYPE, ElementType.FIELD, ElementType.METHOD, ElementType.CONSTRUCTOR})
public @interface Extra {
}
