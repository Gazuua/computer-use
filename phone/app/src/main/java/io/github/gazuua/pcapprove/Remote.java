package io.github.gazuua.pcapprove;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.KeyFactory;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.MessageDigest;
import java.security.spec.ECGenParameterSpec;
import java.security.spec.X509EncodedKeySpec;
import java.util.ArrayList;
import java.util.List;

import javax.crypto.Cipher;
import javax.crypto.KeyAgreement;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;

/**
 * PC 창 하나를 직접 보고 누르는 통로 (engine/src/hand.rs 와 짝)
 * - 열 때마다 새 열쇠를 만들고 지문으로 서명한다. 화면과 입력은 그 열쇠로 잠가 중계도 볼 수 없다
 * - 입력은 하나씩 차례로 보낸다. 밀린 것은 한 번에 묶는다
 */
final class Remote implements Runnable {
    interface Reply {
        void done(String json);
    }

    private static final class Item {
        final JSONObject event;
        final Reply reply;

        Item(JSONObject event, Reply reply) {
            this.event = event;
            this.reply = reply;
        }
    }

    static volatile Remote now;

    final String code;
    private final String body, pub;
    private final SecretKeySpec up, down;
    private final List<Item> queue = new ArrayList<>();
    private long sent;
    private volatile boolean over;
    volatile boolean mine; // 끝낸 것이 나인지 (아니면 PC 쪽에서 끝났다)

    Remote(JSONObject card) throws Exception {
        code = card.getString("code");
        body = card.getString("body");
        KeyPairGenerator g = KeyPairGenerator.getInstance("EC");
        g.initialize(new ECGenParameterSpec("secp256r1"));
        KeyPair mine = g.generateKeyPair();
        pub = Signer.hex(mine.getPublic().getEncoded());
        KeyAgreement a = KeyAgreement.getInstance("ECDH");
        a.init(mine.getPrivate());
        a.doPhase(KeyFactory.getInstance("EC").generatePublic(new X509EncodedKeySpec(unhex(new JSONObject(body).getString("key")))), true);
        byte[] shared = a.generateSecret();
        up = key("up", shared);
        down = key("down", shared);
    }

    private SecretKeySpec key(String way, byte[] shared) throws Exception {
        MessageDigest h = MessageDigest.getInstance("SHA-256");
        h.update(("pc-hand " + way + "\n").getBytes(StandardCharsets.UTF_8));
        h.update(shared);
        h.update(MessageDigest.getInstance("SHA-256").digest(body.getBytes(StandardCharsets.UTF_8)));
        h.update(pub.getBytes(StandardCharsets.US_ASCII));
        return new SecretKeySpec(h.digest(), "AES");
    }

    static byte[] unhex(String s) {
        byte[] b = new byte[s.length() / 2];
        for (int i = 0; i < b.length; i++) b[i] = (byte) Integer.parseInt(s.substring(i * 2, i * 2 + 2), 16);
        return b;
    }

    /** 지문으로 서명할 글: 받은 내용과 이번 열쇠 */
    String text() {
        return body + "\n" + pub;
    }

    private static Cipher cipher(int mode, SecretKeySpec k, long n, String tag) throws Exception {
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(mode, k, new GCMParameterSpec(128, ByteBuffer.allocate(12).putInt(0).putLong(n).array()));
        c.updateAAD(tag.getBytes(StandardCharsets.US_ASCII));
        return c;
    }

    private byte[] unseal(byte[] b, String tag) throws Exception {
        return cipher(Cipher.DECRYPT_MODE, down, ByteBuffer.wrap(b).getLong(), tag).doFinal(b, 8, b.length - 8);
    }

    /** 연다. 못 열면 까닭 · 열었으면 빈 글 */
    String open(String sig, int w, int h) throws Exception {
        JSONObject r = Net.post("/api/open", new JSONObject().put("code", code).put("key", pub).put("sig", sig).put("w", w).put("h", h));
        if (!r.optBoolean("ok")) return r.length() == 0 ? "응답 없음" : r.optString("text");
        now = this;
        new Thread(this, "pcapprove-hand").start();
        return "";
    }

    /** 다음 그림 (머리글 길이 · 머리글 · JPEG). 끝난 화면이면 null */
    byte[] frame(long since) throws Exception {
        Net.Raw r = Net.raw("/api/frame?code=" + code + "&since=" + since, null);
        if (r.code == 410) {
            mine = over;
            close();
            return null;
        }
        if (r.code != 200) throw new IOException("답 " + r.code);
        return unseal(r.body, "frame");
    }

    void send(JSONObject event, Reply reply) {
        synchronized (queue) {
            queue.add(new Item(event, reply));
            queue.notifyAll();
        }
    }

    /** 남은 것(「완료」)까지 보내고 끝낸다 */
    void close() {
        if (now == this) now = null;
        synchronized (queue) {
            over = true;
            queue.notifyAll();
        }
    }

    @Override
    public void run() {
        while (true) {
            List<Item> some;
            synchronized (queue) {
                while (queue.isEmpty()) {
                    if (over) return;
                    try {
                        queue.wait();
                    } catch (InterruptedException e) {
                        return;
                    }
                }
                some = new ArrayList<>(queue);
                queue.clear();
            }
            JSONArray events = new JSONArray();
            List<Reply> replies = new ArrayList<>();
            for (Item i : some) {
                events.put(i.event);
                if (i.reply != null) replies.add(i.reply);
            }
            String answer = push(events.toString());
            for (Reply r : replies) r.done(answer);
        }
    }

    /** 같은 번호로 다시 보내면 PC 가 두 번 하지 않는다 → 답을 못 받았을 때 한 번 더 */
    private String push(String events) {
        String none = "{\"ok\":false,\"text\":\"응답 없음\"}";
        long n = ++sent;
        try {
            String data = Signer.hex(cipher(Cipher.ENCRYPT_MODE, up, n, "input").doFinal(events.getBytes(StandardCharsets.UTF_8)));
            JSONObject b = new JSONObject().put("code", code).put("n", n).put("data", data);
            for (int i = 0; i < 2; i++) {
                try {
                    Net.Raw r = Net.raw("/api/input", b);
                    if (r.code == 200) return new String(unseal(r.body, "input " + n), StandardCharsets.UTF_8);
                    if (r.code == 410) return i > 0 ? "{\"ok\":true}" : none;
                } catch (IOException e) {
                    // 한 번 더
                }
            }
        } catch (Exception e) {
            // 아래에서
        }
        return none;
    }
}
