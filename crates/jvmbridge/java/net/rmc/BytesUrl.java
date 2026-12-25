package net.rmc;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.net.URI;
import java.net.URISyntaxException;
import java.net.URL;
import java.net.URLConnection;
import java.net.URLStreamHandler;

/**
 * 内存里一段字节当资源用的 URL。桥的类装载器不从盘上读 jar，模组 jar 里的资源（META-INF/services 下的文件等）
 * 字节向引擎要，要包成 URL 才能交给 ClassLoader.getResources、ServiceLoader。
 */
public final class BytesUrl {
    private BytesUrl() {}

    /**
     * @param name  资源名，如 META-INF/services/com.example.Service
     * @param index 同名资源里的第几份（几个 jar 各有一份时用来区分，URL 才不相等）
     */
    public static URL of(String name, int index, byte[] bytes) {
        try {
            return URL.of(new URI("rmc", null, "/" + index + "/" + name, null), new URLStreamHandler() {
                @Override
                protected URLConnection openConnection(URL url) {
                    return new URLConnection(url) {
                        @Override
                        public void connect() {}

                        @Override
                        public InputStream getInputStream() {
                            return new ByteArrayInputStream(bytes);
                        }

                        @Override
                        public int getContentLength() {
                            return bytes.length;
                        }
                    };
                }
            });
        } catch (URISyntaxException | java.net.MalformedURLException e) {
            throw new IllegalArgumentException("资源名做不成 URL：" + name, e);
        }
    }
}
