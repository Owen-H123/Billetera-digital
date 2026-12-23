//! Bóveda: la frase semilla cifrada con una contraseña.
//!
//! Argon2id (derivación de clave) + ChaCha20-Poly1305 (cifrado autenticado).
//! Solo se usan primitivas auditadas; no hay criptografía propia.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    ChaCha20Poly1305,
    aead::{Aead, KeyInit},
};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::error::{Error, Result};
use crate::seed::Seed;

const VERSION: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;

/// Parámetros Argon2id guardados junto a la bóveda, para poder subirlos en el futuro.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct KdfParams {
    m_kib: u32,
    t: u32,
    p: u32,
}

impl KdfParams {
    /// 64 MiB, 3 pasadas: razonable para un teléfono.
    const DEFAULT: Self = Self { m_kib: 64 * 1024, t: 3, p: 1 };
}

/// Contenido serializable de la bóveda (esto es lo que se guarda en disco).
#[derive(Debug, Serialize, Deserialize)]
pub struct Vault {
    version: u8,
    kdf: KdfParams,
    salt: String,
    nonce: String,
    ciphertext: String,
}

impl Vault {
    /// Cifra la semilla con la contraseña.
    pub fn seal(seed: &Seed, password: &str) -> Result<Self> {
        let mut salt = [0u8; SALT_LEN];
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut salt).map_err(|_| Error::Randomness)?;
        getrandom::fill(&mut nonce).map_err(|_| Error::Randomness)?;

        let kdf = KdfParams::DEFAULT;
        let key = derive_key(password, &salt, &kdf)?;
        let cipher = ChaCha20Poly1305::new_from_slice(key.as_ref())
            .map_err(|e| Error::Crypto(e.to_string()))?;

        let phrase = seed.phrase();
        let ciphertext = cipher
            .encrypt(&nonce.into(), phrase.as_bytes())
            .map_err(|_| Error::Crypto("no se pudo cifrar".into()))?;

        Ok(Self {
            version: VERSION,
            kdf,
            salt: hex(&salt),
            nonce: hex(&nonce),
            ciphertext: hex(&ciphertext),
        })
    }

    /// Descifra con la contraseña. Un error de contraseña y uno de datos dañados
    /// son indistinguibles a propósito.
    pub fn open(&self, password: &str) -> Result<Seed> {
        if self.version != VERSION {
            return Err(Error::UnsupportedVault);
        }
        let salt = unhex(&self.salt)?;
        let nonce: [u8; NONCE_LEN] = unhex(&self.nonce)?
            .try_into()
            .map_err(|_| Error::BadPasswordOrCorrupt)?;
        let ciphertext = unhex(&self.ciphertext)?;

        let key = derive_key(password, &salt, &self.kdf)?;
        let cipher = ChaCha20Poly1305::new_from_slice(key.as_ref())
            .map_err(|e| Error::Crypto(e.to_string()))?;

        let plain = Zeroizing::new(
            cipher
                .decrypt(&nonce.into(), ciphertext.as_ref())
                .map_err(|_| Error::BadPasswordOrCorrupt)?,
        );
        let phrase = std::str::from_utf8(&plain).map_err(|_| Error::BadPasswordOrCorrupt)?;
        Seed::from_phrase(phrase)
    }

    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_json(json: &str) -> Result<Self> {
        Ok(serde_json::from_str(json)?)
    }
}

fn derive_key(password: &str, salt: &[u8], kdf: &KdfParams) -> Result<Zeroizing<[u8; KEY_LEN]>> {
    let params = Params::new(kdf.m_kib, kdf.t, kdf.p, Some(KEY_LEN))
        .map_err(|e| Error::Crypto(e.to_string()))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    argon
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e| Error::Crypto(e.to_string()))?;
    Ok(key)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>> {
    if s.len() % 2 != 0 {
        return Err(Error::BadPasswordOrCorrupt);
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| Error::BadPasswordOrCorrupt))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRASE: &str =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

    #[test]
    fn ida_y_vuelta() {
        let seed = Seed::from_phrase(FRASE).unwrap();
        let vault = Vault::seal(&seed, "clave-correcta").unwrap();
        let json = vault.to_json().unwrap();
        let abierta = Vault::from_json(&json).unwrap().open("clave-correcta").unwrap();
        assert_eq!(abierta.phrase().as_str(), FRASE);
    }

    #[test]
    fn clave_incorrecta_falla() {
        let seed = Seed::from_phrase(FRASE).unwrap();
        let vault = Vault::seal(&seed, "clave-correcta").unwrap();
        assert!(matches!(vault.open("otra"), Err(Error::BadPasswordOrCorrupt)));
    }

    #[test]
    fn el_json_no_contiene_la_frase() {
        let seed = Seed::from_phrase(FRASE).unwrap();
        let json = Vault::seal(&seed, "x").unwrap().to_json().unwrap();
        assert!(!json.contains("abandon"));
    }

    #[test]
    fn dos_cifrados_son_distintos() {
        let seed = Seed::from_phrase(FRASE).unwrap();
        let a = Vault::seal(&seed, "x").unwrap().to_json().unwrap();
        let b = Vault::seal(&seed, "x").unwrap().to_json().unwrap();
        assert_ne!(a, b);
    }
}
