package rmc.bridge;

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
        if (b == null) {
            throw new ClassNotFoundException(name);
        }
        return defineClass(name, b, 0, b.length);
    }
}
