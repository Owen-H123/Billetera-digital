//! Núcleo de la billetera no custodial.
//!
//! Un único secreto (la frase semilla BIP-39) produce las claves de Bitcoin y de EVM (USDC).
//! La semilla nunca sale de este crate sin cifrar.

pub mod bitcoin;
pub mod config;
pub mod error;
pub mod evm;
pub mod qr;
pub mod seed;
pub mod vault;

pub use config::Config;
pub use error::{Error, Result};
pub use seed::Seed;
pub use vault::Vault;

