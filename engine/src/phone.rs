//! 등록된 폰의 지문 서명을 확인한다. 열쇠는 폰의 보안 칩에만 있고 여기에는 공개 열쇠만 있다.
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
use p256::pkcs8::DecodePublicKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Phone {
    /// 공개 열쇠 (SPKI DER, 16진수)
    pub key: String,
    #[serde(default)]
    pub name: String,
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) { return None; }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

pub fn random_hex(bytes: usize) -> String {
    let mut b = vec![0; bytes];
    getrandom::fill(&mut b).expect("난수를 만들 수 없음");
    hex(&b)
}

impl Phone {
    /// 열쇠로 쓸 수 있는 것만 받는다.
    pub fn new(key: &str, name: &str) -> Option<Phone> {
        VerifyingKey::from_public_key_der(&unhex(key)?).ok()?;
        let name = name.chars().filter(|c| !c.is_control()).take(40).collect();
        Some(Phone { key: key.to_lowercase(), name })
    }

    pub fn load(path: &Path) -> Option<Phone> {
        let p: Phone = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        Phone::new(&p.key, &p.name)
    }

    /// 폰 화면과 견주는 여덟 자리.
    pub fn digits(&self) -> String {
        let h = Sha256::digest(self.key.as_bytes());
        let n = u64::from_be_bytes(h[..8].try_into().unwrap()) % 100_000_000;
        format!("{n:08}")
    }

    /// 폰이 보여 준 내용 그대로에 한 서명인지.
    pub fn signed(&self, body: &str, sig: &str) -> bool { self.signed_as("pc-approve", body, sig) }

    /// `kind`는 무엇에 쓰는 서명인지. 승인에 쓴 서명을 원격 화면을 여는 데 돌려쓸 수 없다.
    pub fn signed_as(&self, kind: &str, body: &str, sig: &str) -> bool {
        let Some(key) = unhex(&self.key).and_then(|k| VerifyingKey::from_public_key_der(&k).ok()) else { return false };
        let Some(sig) = unhex(sig).and_then(|s| Signature::from_der(&s).ok()) else { return false };
        key.verify(format!("{kind}\n{body}").as_bytes(), &sig).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{SigningKey, signature::Signer};
    use p256::pkcs8::EncodePublicKey;

    fn pair(seed: u8) -> (SigningKey, Phone) {
        let k = SigningKey::from_slice(&[seed; 32]).unwrap();
        let der = k.verifying_key().to_public_key_der().unwrap();
        let p = Phone::new(&hex(der.as_bytes()), "시험 폰").unwrap();
        (k, p)
    }

    fn sign(k: &SigningKey, text: &str) -> String {
        let s: Signature = k.sign(text.as_bytes());
        hex(s.to_der().as_bytes())
    }

    #[test]
    fn only_the_same_words_and_key_pass() {
        let (k, p) = pair(7);
        let good = sign(&k, "pc-approve\n5만원");
        assert!(p.signed("5만원", &good));
        assert!(!p.signed("50만원", &good));
        assert!(!pair(8).1.signed("5만원", &good));
        assert!(!p.signed("5만원", &sign(&k, "5만원")));
        for bad in ["", "zz", "abc", "3006020101020101", "가나"] { assert!(!p.signed("5만원", bad), "{bad}"); }
    }

    /// 안드로이드(Java)가 만드는 열쇠·번호·서명의 모양. 앱의 Signer.java와 짝이다.
    #[test]
    fn java_signature_is_understood() {
        let p = Phone::new("3059301306072a8648ce3d020106082a8648ce3d03010703420004acb742a511f13adcee812059894b371fdb115eb67e423f6a0e81eec081710c8c59623131741b533a816898fafa852f9c04ef1675c5535f3d18c265c9ac3bad6a", "").unwrap();
        assert_eq!(p.digits(), "06848031");
        assert!(p.signed("받는 분: 김철수", "3046022100e3c241cb83380628a768e4682a2843f3ac4c4d1db8c96647ac54582666b52a97022100f391168d624d99479ba389523578d60c75505d14cdcf5656bd76008e914953ca"));
    }

    #[test]
    fn keys_are_checked() {
        assert!(Phone::new("00", "").is_none() && Phone::new("", "").is_none());
        let p = pair(7).1;
        assert_eq!(p.digits().len(), 8);
        assert_ne!(p.digits(), pair(8).1.digits());
    }
}
