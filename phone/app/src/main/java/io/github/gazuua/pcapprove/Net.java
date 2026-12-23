package io.github.gazuua.pcapprove;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.LinkAddress;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.Inet4Address;
import java.net.InetAddress;
import java.net.URL;
import java.nio.charset.StandardCharsets;

/** 서버 주소 · 보내기 · Tailscale 이 켜져 있나 · 폰이 인터넷에 닿아 있나 */
final class Net {
    private Net() {}

    /** 서버 주소 (빌드할 때 넣는다 · 끝에 / 없음 · 예: https://my-pc.example.ts.net) */
    static final String SERVER = BuildConfig.SERVER;

    /** 답 그대로 */
    static final class Raw {
        final int code;
        final byte[] body;

        Raw(int code, byte[] body) {
            this.code = code;
            this.body = body;
        }
    }

    /** 원격 화면용: 답이 글이 아니다 · 연결을 끊지 않고 다음에 다시 쓴다 */
    static Raw raw(String path, JSONObject body) throws IOException {
        HttpURLConnection c = (HttpURLConnection) new URL(SERVER + path).openConnection();
        c.setConnectTimeout(8_000);
        c.setReadTimeout(20_000);
        c.setUseCaches(false);
        c.setRequestProperty("X-Pc-Approve", "1");
        if (body != null) {
            c.setRequestMethod("POST");
            c.setDoOutput(true);
            c.setRequestProperty("Content-Type", "application/json");
            try (OutputStream o = c.getOutputStream()) {
                o.write(body.toString().getBytes(StandardCharsets.UTF_8));
            }
        }
        int code = c.getResponseCode();
        try (InputStream in = code < 400 ? c.getInputStream() : c.getErrorStream()) {
            ByteArrayOutputStream out = new ByteArrayOutputStream(64 * 1024);
            byte[] buf = new byte[16 * 1024];
            for (int n; in != null && (n = in.read(buf)) > 0; ) {
                out.write(buf, 0, n);
                if (out.size() > 16 * 1024 * 1024) throw new IOException("답이 너무 김");
            }
            return new Raw(code, out.toByteArray());
        }
    }

    static String read(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[4096];
        int n;
        while ((n = in.read(buf)) > 0) {
            out.write(buf, 0, n);
            if (out.size() > 512 * 1024) throw new IOException("답이 너무 김");
        }
        return out.toString(StandardCharsets.UTF_8.name());
    }

    /** PC 에 보내고 답을 받는다 (메인 스레드에서 부르지 않는다) */
    static JSONObject post(String path, JSONObject body) {
        HttpURLConnection c = null;
        try {
            c = (HttpURLConnection) new URL(SERVER + path).openConnection();
            c.setConnectTimeout(10_000);
            c.setReadTimeout(90_000); // 실행이 끝나야 답이 온다
            c.setRequestMethod("POST");
            c.setDoOutput(true);
            c.setRequestProperty("Content-Type", "application/json");
            c.setRequestProperty("X-Pc-Approve", "1");
            try (OutputStream o = c.getOutputStream()) {
                o.write(body.toString().getBytes(StandardCharsets.UTF_8));
            }
            InputStream in = c.getResponseCode() < 400 ? c.getInputStream() : c.getErrorStream();
            if (in == null) return new JSONObject();
            try (InputStream i = in) {
                return new JSONObject(read(i));
            }
        } catch (Exception e) {
            return new JSONObject();
        } finally {
            if (c != null) c.disconnect();
        }
    }

    /** 폰에 tailnet 주소(100.64.0.0/10)가 있으면 Tailscale 이 켜진 것 */
    @SuppressWarnings("deprecation")
    static boolean tailscaleOn(Context c) {
        try {
            ConnectivityManager cm = c.getSystemService(ConnectivityManager.class);
            for (Network n : cm.getAllNetworks()) {
                LinkProperties lp = cm.getLinkProperties(n);
                if (lp == null) continue;
                for (LinkAddress la : lp.getLinkAddresses()) {
                    InetAddress a = la.getAddress();
                    if (a instanceof Inet4Address) {
                        byte[] b = a.getAddress();
                        if ((b[0] & 0xff) == 100 && (b[1] & 0xc0) == 64) return true;
                    }
                }
            }
        } catch (Exception e) {
            // 못 읽으면 꺼진 것으로 본다
        }
        return false;
    }

    /** 폰이 인터넷에 닿아 있나 (VPN 이 아닌 네트워크 하나가 인터넷을 확인받았다) — 아니면 못 닿는 까닭은 PC 가 아니라 폰이다 */
    @SuppressWarnings("deprecation")
    static boolean online(Context c) {
        try {
            ConnectivityManager cm = c.getSystemService(ConnectivityManager.class);
            for (Network n : cm.getAllNetworks()) {
                NetworkCapabilities nc = cm.getNetworkCapabilities(n);
                if (nc != null && nc.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN) && nc.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) && nc.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)) return true;
            }
            return false;
        } catch (Exception e) {
            return true; // 못 읽으면 닿아 있는 것으로 (PC 쪽을 본다 · 전과 같다)
        }
    }
}
