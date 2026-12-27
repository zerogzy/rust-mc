package io.netty.handler.codec;

/** netty 的同名异常。 */
public class EncoderException extends CodecException {
    public EncoderException() {}

    public EncoderException(String message, Throwable cause) {
        super(message, cause);
    }

    public EncoderException(String message) {
        super(message);
    }

    public EncoderException(Throwable cause) {
        super(cause);
    }
}
