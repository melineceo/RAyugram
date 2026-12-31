//! Only the randomly generated vault key is wrapped by the passcode. Changing
//! it does not require rewriting all Telegram keys. Never serialize a raw key.
use std::num::NonZeroU32;

use anyhow::{Result, anyhow, ensure};
use ring::{
    aead::{self, Aad, LessSafeKey, Nonce, UnboundKey},
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

const WRAP: &[u8] = b"RAyugram/1/passcode";
const ITERATIONS: u32 = 220_000;
const KEY_LEN: usize = 32;
const NONCE: usize = 12;
const TAG: usize = 16;
pub(super) type Key = Zeroizing<[u8; KEY_LEN]>;

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub(super) struct Envelope {
    version: u32,
    salt: [u8; 32],
    ciphertext: Vec<u8>,
}

fn fill(buffer: &mut [u8]) -> Result<()> {
    SystemRandom::new().fill(buffer).map_err(|_| anyhow!("Источник случайных чисел недоступен"))
}

pub(super) fn new_key() -> Result<Key> {
    let mut key = Key::default();
    fill(&mut key[..])?;
    Ok(key)
}

fn derive(passcode: &[u8], salt: &[u8]) -> Key {
    let mut wrapping = Key::default();
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA512, NonZeroU32::new(ITERATIONS).unwrap(), salt, passcode, &mut wrapping[..]);
    wrapping
}

fn cipher(key: &Key) -> LessSafeKey {
    let key = UnboundKey::new(&aead::AES_256_GCM, &key[..]).expect("32-byte AES-256 key");
    LessSafeKey::new(key)
}

pub(super) fn seal(key: &Key, aad: &[u8], secret: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0u8; NONCE];
    fill(&mut nonce)?;
    let mut buffer = Zeroizing::new(Vec::with_capacity(secret.len() + TAG));
    buffer.extend_from_slice(secret);
    cipher(key)
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad), &mut *buffer)
        .map_err(|_| anyhow!("Не удалось зашифровать ключ"))?;
    let mut bytes = nonce.to_vec();
    bytes.extend_from_slice(&buffer);
    Ok(bytes)
}

pub(super) fn open<const N: usize>(key: &Key, aad: &[u8], bytes: &[u8]) -> Option<Zeroizing<[u8; N]>> {
    if bytes.len() != NONCE + N + TAG { return None; }
    let nonce = Nonce::try_assume_unique_for_key(&bytes[..NONCE]).ok()?;
    let mut buffer = Zeroizing::new(bytes[NONCE..].to_vec());
    let plain = cipher(key).open_in_place(nonce, Aad::from(aad), &mut buffer).ok()?;
    let mut value = Zeroizing::new([0; N]);
    value.copy_from_slice(plain);
    Some(value)
}

impl Envelope {
    pub(super) fn wrap(key: &Key, passcode: &[u8]) -> Result<Self> {
        ensure!(!passcode.is_empty(), "Пустой код-пароль");
        let mut salt = [0; 32];
        fill(&mut salt)?;
        let ciphertext = seal(&derive(passcode, &salt), WRAP, &key[..])?;
        Ok(Self { version: 1, salt, ciphertext })
    }

    pub(super) fn valid(&self) -> bool {
        self.version == 1 && self.ciphertext.len() == NONCE + KEY_LEN + TAG
    }

    pub(super) fn unwrap(&self, passcode: &[u8]) -> Option<Key> {
        if !self.valid() || passcode.is_empty() { return None; }
        open(&derive(passcode, &self.salt), WRAP, &self.ciphertext)
    }
}
