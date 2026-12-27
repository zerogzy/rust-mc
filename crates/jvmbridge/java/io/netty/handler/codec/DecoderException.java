package io.netty.handler.codec;

/** netty 的同名异常。 */
public class DecoderException extends CodecException {
    public DecoderException() {}

    public DecoderException(String message, Throwable cause) {
        super(message, cause);
    }

    public DecoderException(String message) {
        super(message);
    }

    public DecoderException(Throwable cause) {
        super(cause);
    }
}
