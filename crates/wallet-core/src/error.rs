//! Errores del núcleo. Los mensajes nunca incluyen secretos (semilla, contraseña).

use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("frase semilla inválida: {0}")]
    InvalidMnemonic(String),

    #[error("contraseña incorrecta o bóveda dañada")]
    BadPasswordOrCorrupt,

    #[error("formato de bóveda no soportado")]
    UnsupportedVault,

    #[error("error criptográfico: {0}")]
    Crypto(String),

    #[error("el generador de aleatoriedad del sistema falló")]
    Randomness,

    #[error("dirección inválida: {0}")]
    InvalidAddress(String),

    #[error("monto inválido: {0}")]
    InvalidAmount(String),

    #[error("fondos insuficientes")]
    InsufficientFunds,

    #[error("error de red: {0}")]
    Network(String),

    #[error("error de Bitcoin: {0}")]
    Bitcoin(String),

    #[error("error de EVM: {0}")]
    Evm(String),

    #[error("error de serialización: {0}")]
    Serde(#[from] serde_json::Error),
}
