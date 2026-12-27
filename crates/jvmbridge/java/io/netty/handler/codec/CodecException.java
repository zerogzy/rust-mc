package io.netty.handler.codec;

/** netty 的同名异常。 */
public class CodecException extends RuntimeException {
    public CodecException() {}

    public CodecException(String message, Throwable cause) {
        super(message, cause);
    }

    public CodecException(String message) {
        super(message);
    }

    public CodecException(Throwable cause) {
        super(cause);
    }
}
