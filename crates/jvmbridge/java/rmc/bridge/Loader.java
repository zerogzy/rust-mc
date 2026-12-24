package rmc.bridge;

import java.lang.classfile.ClassFile;
import java.lang.constant.ClassDesc;

/**
 * 桥和全部模组共用的类装载器（design.md D4）。类不落盘，字节向 Rust 要。
 * 它自己由 JNI 的 DefineClass 定义，看不到经它装入的类，所以取字节的本地方法只能放在这里。
 */
public final class Loader extends ClassLoader {
    public Loader() {
        super("rmc", ClassLoader.getPlatformClassLoader());
    }

    /** 类的字节，名字用点分隔；没有是 null。 */
    private static native byte[] bytes(String name);

    @Override
    protected Class<?> findClass(String name) throws ClassNotFoundException {
        byte[] b = bytes(name);
        if (b == null && isEvent(name)) {
            b = absent(name);
        }
        if (b == null) {
            throw new ClassNotFoundException(name);
        }
        return defineClass(name, b, 0, b.length);
    }

    /** 桥里没有的 NeoForge 事件类：给一个空的顶上，不然监听类的方法都反射不了（compat-bridge-2 design.md D3）。 */
    private static boolean isEvent(String name) {
        return name.startsWith("net.neoforged.") && (name.endsWith("Event") || name.contains("Event$"));
    }

    private static byte[] absent(String name) {
        return ClassFile.of().build(ClassDesc.of(name), c -> c
                .withFlags(ClassFile.ACC_PUBLIC | ClassFile.ACC_SUPER)
                .withSuperclass(ClassDesc.of("net.rmc.AbsentEvent")));
    }
}
