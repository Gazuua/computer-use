package io.github.gazuua.pcphone

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import java.nio.ByteBuffer
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.Signature
import java.security.spec.ECGenParameterSpec
import java.security.spec.X509EncodedKeySpec
import javax.crypto.Cipher
import javax.crypto.KeyAgreement
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

fun ByteArray.hex() = joinToString("") { "%02x".format(it) }
fun String.unhex() = ByteArray(length / 2) { substring(it * 2, it * 2 + 2).toInt(16).toByte() }
private fun sha256(vararg parts: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").run { parts.forEach(::update); digest() }

/** 이 폰의 열쇠. 보안 칩 안에 있고 밖으로 나오지 않는다. PC는 등록한 열쇠로 서명한 폰만 받는다 */
object Ident {
    private const val ALIAS = "pc-phone"

    @Synchronized
    private fun entry(): KeyStore.PrivateKeyEntry {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        if (!store.containsAlias(ALIAS)) {
            try { make(true) } catch (e: StrongBoxUnavailableException) { make(false) }
        }
        return store.getEntry(ALIAS, null) as KeyStore.PrivateKeyEntry
    }

    private fun make(strong: Boolean) {
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1")).setDigests(KeyProperties.DIGEST_SHA256).setIsStrongBoxBacked(strong).build()
        KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore").apply { initialize(spec) }.generateKeyPair()
    }

    val key: String by lazy { entry().certificate.publicKey.encoded.hex() }

    /** PC와 견주는 여덟 자리 (engine/src/phone.rs 의 digits 와 같다) */
    val digits: String by lazy { "%08d".format(java.lang.Long.remainderUnsigned(ByteBuffer.wrap(sha256(key.toByteArray())).long, 100_000_000L)) }

    fun sign(text: String): String = Signature.getInstance("SHA256withECDSA").run { initSign(entry().privateKey); update(text.toByteArray()); sign() }.hex()
}

/** 붙을 때마다 PC와 새로 나누는 열쇠 (engine/src/hand.rs 의 Keys 와 짝). 보낼 때와 받을 때가 다르고 번호는 늘 커지기만 한다 */
class Session(val sid: String, private val shared: ByteArray, private val body: String, private val eph: String) {
    private fun key(way: String) = SecretKeySpec(sha256("pc-hand $way\n".toByteArray(), shared, sha256(body.toByteArray()), eph.toByteArray()), "AES")
    private val up = key("up")
    private val down = key("down")
    private var got = 0L
    var sent = 0L
        private set

    private fun crypt(mode: Int, k: SecretKeySpec, n: Long, tag: String, data: ByteArray): ByteArray = Cipher.getInstance("AES/GCM/NoPadding").run {
        init(mode, k, GCMParameterSpec(128, ByteBuffer.allocate(12).putInt(0).putLong(n).array()))
        updateAAD(tag.toByteArray())
        doFinal(data)
    }

    fun seal(data: ByteArray): ByteArray = crypt(Cipher.ENCRYPT_MODE, up, ++sent, "input", data)

    fun open(b: ByteArray): ByteArray {
        val n = ByteBuffer.wrap(b).long
        check(n > got) { "이미 받은 것" }
        return crypt(Cipher.DECRYPT_MODE, down, n, "job", b.copyOfRange(8, b.size)).also { got = n }
    }

    companion object {
        /** 이번에만 쓸 열쇠를 만들어 `ask`로 PC에 보내고, PC의 것과 합친다 */
        fun make(ask: (eph: String, sig: String) -> Pair<String, String>?): Session? {
            val mine = KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec("secp256r1")) }.generateKeyPair()
            val eph = mine.public.encoded.hex()
            val (sid, theirs) = ask(eph, Ident.sign("pc-droid\n$eph")) ?: return null
            val shared = KeyAgreement.getInstance("ECDH").run {
                init(mine.private)
                doPhase(KeyFactory.getInstance("EC").generatePublic(X509EncodedKeySpec(theirs.unhex())), true)
                generateSecret()
            }
            return Session(sid, shared, "pc-droid $sid $theirs", eph)
        }
    }
}
