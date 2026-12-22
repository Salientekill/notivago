//! Everything both sides need comes from one 32-byte secret, shown as a QR
//! code. The relay only ever sees random topic names and sealed bytes.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, KeyType, Prk, Salt};
use ring::rand::{SecureRandom, SystemRandom};

#[derive(Clone)]
pub struct Secret([u8; 32]);

#[derive(Clone, Copy)]
pub enum Direction {
    ToPhone,
    ToPc,
}

pub struct Channel {
    pub topic: String,
    key: LessSafeKey,
}

struct Length(usize);
impl KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

fn derive<const N: usize>(prk: &Prk, info: &str) -> [u8; N] {
    let mut out = [0; N];
    prk.expand(&[info.as_bytes()], Length(N)).and_then(|okm| okm.fill(&mut out)).expect("length is valid");
    out
}

impl Secret {
    pub fn generate() -> Self {
        let mut bytes = [0; 32];
        SystemRandom::new().fill(&mut bytes).expect("no system randomness");
        Self(bytes)
    }

    pub fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }

    pub fn decode(text: &str) -> Option<Self> {
        URL_SAFE_NO_PAD.decode(text).ok()?.try_into().ok().map(Self)
    }

    pub fn pairing_link(&self, server: &str) -> String {
        format!("notivago://pair?v=1&s={}&r={}", self.encode(), URL_SAFE_NO_PAD.encode(server))
    }

    pub fn channel(&self, direction: Direction) -> Channel {
        let prk = Salt::new(HKDF_SHA256, b"notivago-v1").extract(&self.0);
        let name = match direction {
            Direction::ToPhone => "to-phone",
            Direction::ToPc => "to-pc",
        };
        let topic: [u8; 16] = derive(&prk, &format!("{name}-topic"));
        let key: [u8; 32] = derive(&prk, &format!("{name}-key"));
        Channel {
            topic: topic.iter().fold("nv".into(), |text, b| format!("{text}{b:02x}")),
            key: LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).expect("key length")),
        }
    }
}

impl Channel {
    pub fn seal(&self, plain: &[u8]) -> String {
        let mut nonce = [0; NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).expect("no system randomness");
        let mut data = plain.to_vec();
        self.key
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut data)
            .expect("message is far below the size limit");
        STANDARD.encode([&nonce[..], &data].concat())
    }

    /// `None` for anything not sealed with the same key.
    pub fn open(&self, sealed: &str) -> Option<Vec<u8>> {
        let bytes = STANDARD.decode(sealed).ok()?;
        let (nonce, data) = bytes.split_at_checked(NONCE_LEN)?;
        let mut data = data.to_vec();
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        self.key.open_in_place(nonce, Aad::empty(), &mut data).ok().map(|plain| plain.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed() -> Secret {
        Secret(std::array::from_fn(|i| i as u8))
    }

    #[test]
    fn opens_what_it_sealed() {
        let channel = fixed().channel(Direction::ToPhone);
        let sealed = channel.seal("olá 🦉".as_bytes());
        assert_eq!(channel.open(&sealed).unwrap(), "olá 🦉".as_bytes());
        assert_ne!(sealed, channel.seal("olá 🦉".as_bytes()), "a new nonce every time");
    }

    #[test]
    fn rejects_tampering_other_keys_and_garbage() {
        let channel = fixed().channel(Direction::ToPhone);
        let sealed = channel.seal(b"suspend");
        let mut bytes = STANDARD.decode(&sealed).unwrap();
        bytes[14] ^= 1;
        assert!(channel.open(&STANDARD.encode(bytes)).is_none());
        assert!(fixed().channel(Direction::ToPc).open(&sealed).is_none());
        assert!(Secret::generate().channel(Direction::ToPhone).open(&sealed).is_none());
        for bad in ["", "abc", "not base64!", "AAAA"] {
            assert!(channel.open(bad).is_none());
        }
    }

    /// Computed separately with Node's crypto; the phone must match it too.
    #[test]
    fn matches_the_reference_implementation() {
        let channel = fixed().channel(Direction::ToPhone);
        assert_eq!(channel.topic, "nv89a74fb17525ba2cabf0c8b4086fdfe4");
        assert_eq!(channel.open("BwcHBwcHBwcHBwcHS8WwZcS9oOzspKkGASqcANDP2j/PHOGI").unwrap(), b"notivago");
        assert_ne!(channel.topic, fixed().channel(Direction::ToPc).topic);
    }

    #[test]
    fn the_secret_survives_the_qr_code() {
        let secret = Secret::generate();
        let link = secret.pairing_link("https://relay.example");
        let (text, server) = link.strip_prefix("notivago://pair?v=1&s=").unwrap().split_once("&r=").unwrap();
        assert_eq!(URL_SAFE_NO_PAD.decode(server).unwrap(), b"https://relay.example");
        assert_eq!(Secret::decode(text).unwrap().0, secret.0);
        assert!(Secret::decode("short").is_none());
    }
}
