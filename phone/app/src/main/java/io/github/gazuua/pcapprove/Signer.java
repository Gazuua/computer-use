package io.github.gazuua.pcapprove;

import android.app.Activity;
import android.app.KeyguardManager;
import android.content.Context;
import android.hardware.biometrics.BiometricManager.Authenticators;
import android.hardware.biometrics.BiometricPrompt;
import android.os.CancellationSignal;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyPermanentlyInvalidatedException;
import android.security.keystore.KeyProperties;
import android.security.keystore.StrongBoxUnavailableException;

import org.json.JSONObject;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.KeyPairGenerator;
import java.security.KeyStore;
import java.security.MessageDigest;
import java.security.PrivateKey;
import java.security.Signature;
import java.security.cert.Certificate;
import java.security.spec.ECGenParameterSpec;
import java.util.Locale;

/**
 * 지문으로만 쓸 수 있는 열쇠. 보안 칩 안에서 만들어지고 밖으로 나오지 않는다
 * - 승인 한 번에 지문 한 번 (지문이 안 되면 화면 잠금)
 * - PC 의 엔진이 서명을 직접 확인한다 (engine/src/phone.rs)
 */
final class Signer {
    private Signer() {}

    interface Done {
        /** sig 가 null 이면 승인하지 않은 것 · why 는 보여 줄 까닭 (사용자가 닫았으면 빈 글) */
        void done(String sig, String why);
    }

    private static final String STORE = "AndroidKeyStore", ALIAS = "approve";
    private static final int WHO = Authenticators.BIOMETRIC_STRONG | Authenticators.DEVICE_CREDENTIAL;
    private static volatile String key = "", digits = "", error = "";

    static String keyHex() {
        return key;
    }

    /** PC 와 견줄 여덟 자리 (phone.rs 의 digits 와 같은 셈) */
    static String digits() {
        return digits;
    }

    static String error() {
        return error;
    }

    static String hex(byte[] b) {
        StringBuilder sb = new StringBuilder(b.length * 2);
        for (byte x : b) sb.append(Character.forDigit((x >> 4) & 0xf, 16)).append(Character.forDigit(x & 0xf, 16));
        return sb.toString();
    }

    static String digitsOf(String keyHex) throws Exception {
        byte[] h = MessageDigest.getInstance("SHA-256").digest(keyHex.getBytes(StandardCharsets.US_ASCII));
        return String.format(Locale.ROOT, "%08d", Long.remainderUnsigned(ByteBuffer.wrap(h).getLong(), 100_000_000L));
    }

    private static void make(boolean strongBox) throws Exception {
        KeyPairGenerator g = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, STORE);
        g.initialize(new KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_SIGN)
                .setAlgorithmParameterSpec(new ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_SHA256)
                .setUserAuthenticationRequired(true)
                .setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG | KeyProperties.AUTH_DEVICE_CREDENTIAL) // 0 = 쓸 때마다
                .setIsStrongBoxBacked(strongBox)
                .build());
        g.generateKeyPair();
    }

    /** 열쇠를 준비한다 (처음에는 몇 초 걸린다 · 메인 스레드에서 부르지 않는다) */
    static synchronized void prepare(Context c) {
        if (!digits.isEmpty()) return;
        try {
            if (!c.getSystemService(KeyguardManager.class).isDeviceSecure()) {
                error = "lock";
                return;
            }
            KeyStore ks = KeyStore.getInstance(STORE);
            ks.load(null);
            if (!ks.containsAlias(ALIAS)) {
                try {
                    make(true);
                } catch (StrongBoxUnavailableException e) {
                    make(false);
                }
            }
            Certificate cert = ks.getCertificate(ALIAS);
            key = hex(cert.getPublicKey().getEncoded());
            digits = digitsOf(key);
            error = "";
        } catch (Exception e) {
            error = "key";
        }
    }

    /** 화면 잠금을 없앴다 다시 만들면 열쇠가 죽는다 → 새로 만들고 다시 등록한다 */
    private static synchronized void reset(Context c) {
        try {
            KeyStore ks = KeyStore.getInstance(STORE);
            ks.load(null);
            ks.deleteEntry(ALIAS);
        } catch (Exception e) {
            // 없으면 그만
        }
        key = digits = "";
        new Thread(() -> {
            prepare(c.getApplicationContext());
            LinkService.fresh(c.getApplicationContext());
        }).start();
    }

    /** 지문 창에 무엇을 승인하는지 보여 주고, 화면에 보여 준 글 그대로 서명한다 */
    static void ask(Activity a, JSONObject open, Done done) {
        ask(a, open, "pc-approve\n" + open.optString("body"), done);
    }

    /** text 는 서명할 글 전부 (무엇에 쓰는 서명인지 첫 줄에 적는다) */
    static void ask(Activity a, JSONObject open, String text, Done done) {
        final JSONObject b = Board.body(open);
        final Signature s;
        try {
            KeyStore ks = KeyStore.getInstance(STORE);
            ks.load(null);
            s = Signature.getInstance("SHA256withECDSA");
            s.initSign((PrivateKey) ks.getKey(ALIAS, null));
        } catch (KeyPermanentlyInvalidatedException e) {
            reset(a);
            done.done(null, "열쇠가 바뀜 · 다시 등록 필요");
            return;
        } catch (Exception e) {
            done.done(null, "안 됨 · 열쇠를 못 씀");
            return;
        }
        BiometricPrompt.Builder p = new BiometricPrompt.Builder(a).setTitle(b.optString("what")).setSubtitle(b.optString("place")).setAllowedAuthenticators(WHO).setConfirmationRequired(true);
        String facts = Board.facts(b, "\n");
        if (!facts.isEmpty()) p.setDescription(facts);
        p.build().authenticate(new BiometricPrompt.CryptoObject(s), new CancellationSignal(), a.getMainExecutor(), new BiometricPrompt.AuthenticationCallback() {
            @Override
            public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult r) {
                try {
                    Signature ok = r.getCryptoObject().getSignature();
                    ok.update(text.getBytes(StandardCharsets.UTF_8));
                    done.done(hex(ok.sign()), "");
                } catch (Exception e) {
                    done.done(null, "안 됨 · 서명 실패");
                }
            }

            @Override
            public void onAuthenticationError(int code, CharSequence msg) {
                boolean closed = code == BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED || code == BiometricPrompt.BIOMETRIC_ERROR_CANCELED;
                done.done(null, closed ? "" : "안 됨 · " + msg);
            }
        });
    }
}
