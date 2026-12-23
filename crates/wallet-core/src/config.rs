//! Configuración de redes. Por ahora solo testnets: no se usan fondos reales.

use bdk_wallet::bitcoin::Network;

/// Dirección del contrato USDC en Base Sepolia (testnet).
pub const USDC_BASE_SEPOLIA: &str = "0x036CbD53842c5426634e7929541eC2318f3dCF7e";

/// USDC usa 6 decimales.
pub const USDC_DECIMALS: u8 = 6;

#[derive(Debug, Clone)]
pub struct BitcoinConfig {
    pub network: Network,
    pub esplora_url: String,
}

#[derive(Debug, Clone)]
pub struct EvmConfig {
    pub rpc_url: String,
    pub chain_id: u64,
    pub usdc_address: String,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub bitcoin: BitcoinConfig,
    pub evm: EvmConfig,
}

impl Config {
    /// Bitcoin Signet + Base Sepolia.
    pub fn testnet() -> Self {
        Self {
            bitcoin: BitcoinConfig {
                network: Network::Signet,
                esplora_url: "https://mempool.space/signet/api".to_string(),
            },
            evm: EvmConfig {
                rpc_url: "https://sepolia.base.org".to_string(),
                chain_id: 84532,
                usdc_address: USDC_BASE_SEPOLIA.to_string(),
            },
        }
    }
}
