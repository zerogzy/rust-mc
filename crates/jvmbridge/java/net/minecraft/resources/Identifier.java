package net.minecraft.resources;

import io.netty.buffer.ByteBuf;
import java.util.function.UnaryOperator;
import net.minecraft.IdentifierException;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;

public final class Identifier implements Comparable<Identifier> {
    public static final StreamCodec<ByteBuf, Identifier> STREAM_CODEC = ByteBufCodecs.STRING_UTF8.map(Identifier::parse, Identifier::toString);
    public static final char NAMESPACE_SEPARATOR = ':';
    public static final String DEFAULT_NAMESPACE = "minecraft";

    private final String namespace;
    private final String path;

    private Identifier(String namespace, String path) {
        this.namespace = namespace;
        this.path = path;
    }

    public static Identifier fromNamespaceAndPath(String namespace, String path) {
        if (!isValidNamespace(namespace)) {
            throw new IdentifierException("Non [a-z0-9_.-] character in namespace of identifier: " + namespace + ":" + path);
        }
        if (!isValidPath(path)) {
            throw new IdentifierException("Non [a-z0-9/._-] character in path of location: " + namespace + ":" + path);
        }
        return new Identifier(namespace, path);
    }

    public static Identifier withDefaultNamespace(String path) {
        return fromNamespaceAndPath(DEFAULT_NAMESPACE, path);
    }

    public static Identifier parse(String identifier) {
        return bySeparator(identifier, NAMESPACE_SEPARATOR);
    }

    /** 没有分隔符、分隔符前面是空的，都算 minecraft。 */
    public static Identifier bySeparator(String identifier, char separator) {
        int at = identifier.indexOf(separator);
        if (at < 0) {
            return withDefaultNamespace(identifier);
        }
        String path = identifier.substring(at + 1);
        return at == 0 ? withDefaultNamespace(path) : fromNamespaceAndPath(identifier.substring(0, at), path);
    }

    public static Identifier tryParse(String identifier) {
        try {
            return parse(identifier);
        } catch (IdentifierException e) {
            return null;
        }
    }

    public static Identifier tryBuild(String namespace, String path) {
        return isValidNamespace(namespace) && isValidPath(path) ? new Identifier(namespace, path) : null;
    }

    public String getPath() {
        return this.path;
    }

    public String getNamespace() {
        return this.namespace;
    }

    public Identifier withPath(String newPath) {
        return fromNamespaceAndPath(this.namespace, newPath);
    }

    public Identifier withPath(UnaryOperator<String> modifier) {
        return this.withPath(modifier.apply(this.path));
    }

    public Identifier withPrefix(String prefix) {
        return this.withPath(prefix + this.path);
    }

    public Identifier withSuffix(String suffix) {
        return this.withPath(this.path + suffix);
    }

    public String toLanguageKey() {
        return this.namespace + "." + this.path;
    }

    public String toLanguageKey(String prefix) {
        return prefix + "." + this.toLanguageKey();
    }

    public static boolean isValidPath(String path) {
        return path.chars().allMatch(c -> validPathChar((char) c));
    }

    public static boolean isValidNamespace(String namespace) {
        return namespace.chars().allMatch(c -> c != '/' && validPathChar((char) c));
    }

    public static boolean validPathChar(char c) {
        return c == '_' || c == '-' || c == '/' || c == '.' || c >= 'a' && c <= 'z' || c >= '0' && c <= '9';
    }

    @Override
    public boolean equals(Object o) {
        return this == o || o instanceof Identifier that && this.namespace.equals(that.namespace) && this.path.equals(that.path);
    }

    @Override
    public int hashCode() {
        return 31 * this.namespace.hashCode() + this.path.hashCode();
    }

    /** 先比路径，再比命名空间。 */
    @Override
    public int compareTo(Identifier o) {
        int byPath = this.path.compareTo(o.path);
        return byPath != 0 ? byPath : this.namespace.compareTo(o.namespace);
    }

    @Override
    public String toString() {
        return this.namespace + ":" + this.path;
    }
}
