//! Frase semilla BIP-39. Un solo secreto del que salen todas las claves.

use bip39::Mnemonic;
use zeroize::Zeroizing;

use crate::error::{Error, Result};

/// Frase semilla. La `Mnemonic` se borra de memoria al soltarse (feature `zeroize`).
pub struct Seed {
    mnemonic: Mnemonic,
}

impl Seed {
    /// Genera una frase nueva de 12 palabras (128 bits de entropía del sistema operativo).
    pub fn generate() -> Result<Self> {
        let mut entropy = Zeroizing::new([0u8; 16]);
        getrandom::fill(entropy.as_mut()).map_err(|_| Error::Randomness)?;
        Self::from_entropy(entropy.as_ref())
    }

    pub fn from_entropy(entropy: &[u8]) -> Result<Self> {
        let mnemonic =
            Mnemonic::from_entropy(entropy).map_err(|e| Error::InvalidMnemonic(e.to_string()))?;
        Ok(Self { mnemonic })
    }

    /// Recupera desde las palabras. Valida lista de palabras y checksum.
    pub fn from_phrase(phrase: &str) -> Result<Self> {
        let mnemonic =
            Mnemonic::parse(phrase.trim()).map_err(|e| Error::InvalidMnemonic(e.to_string()))?;
        Ok(Self { mnemonic })
    }

    /// Las palabras, en un buffer que se borra al soltarse.
    pub fn phrase(&self) -> Zeroizing<String> {
        Zeroizing::new(self.mnemonic.to_string())
    }

    /// Semilla binaria de 64 bytes (BIP-39, sin passphrase).
    pub fn to_bytes(&self) -> Zeroizing<[u8; 64]> {
        Zeroizing::new(self.mnemonic.to_seed(""))
    }
}

impl std::fmt::Debug for Seed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Seed(<oculta>)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Vector oficial BIP-39: entropía de ceros.
    const ABANDON: &str =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

    #[test]
    fn entropia_cero_da_frase_oficial() {
        let seed = Seed::from_entropy(&[0u8; 16]).unwrap();
        assert_eq!(seed.phrase().as_str(), ABANDON);
    }

    #[test]
    fn semilla_binaria_vector_oficial() {
        let seed = Seed::from_phrase(ABANDON).unwrap();
        let hex: String = seed.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
        assert!(hex.starts_with("5eb00bbddcf069084889a8ab9155568165f5c453ccb85e70811aaed6f6da5fc1"));
    }

    #[test]
    fn rechaza_checksum_malo() {
        let mala = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon";
        assert!(Seed::from_phrase(mala).is_err());
    }

    #[test]
    fn genera_12_palabras_distintas() {
        let a = Seed::generate().unwrap();
        let b = Seed::generate().unwrap();
        assert_eq!(a.phrase().split_whitespace().count(), 12);
        assert_ne!(a.phrase().as_str(), b.phrase().as_str());
    }

    #[test]
    fn debug_no_filtra_la_semilla() {
        let seed = Seed::from_phrase(ABANDON).unwrap();
        assert!(!format!("{seed:?}").contains("abandon"));
    }
}
