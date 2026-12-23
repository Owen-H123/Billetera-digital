//! USDC en una red EVM (Base). Dirección BIP-44 `m/44'/60'/0'/0/0` con `alloy`.
//!
//! Los montos se manejan siempre en unidades base (USDC = 6 decimales) como `u128`,
//! y solo se convierten a texto para mostrarlos.

use std::str::FromStr;

use alloy::{
    primitives::{Address, U256},
    providers::{Provider, ProviderBuilder},
    signers::local::{MnemonicBuilder, PrivateKeySigner, coins_bip39::English},
    sol,
};

use crate::config::{EvmConfig, USDC_DECIMALS};
use crate::error::{Error, Result};
use crate::seed::Seed;

sol! {
    #[sol(rpc)]
    interface IERC20 {
        function balanceOf(address account) external view returns (uint256);
        function transfer(address to, uint256 amount) external returns (bool);
    }
}

/// Envío preparado: se muestra al usuario (destino, monto, comisión) antes de firmar.
#[derive(Debug, Clone)]
pub struct TransferQuote {
    pub to: Address,
    /// Monto en unidades base de USDC (1 USDC = 1_000_000).
    pub amount: u128,
    pub gas_limit: u64,
    /// Comisión máxima estimada, en wei de ETH (se paga en ETH, no en USDC).
    pub max_fee_wei: u128,
}

pub struct EvmWallet {
    signer: PrivateKeySigner,
    cfg: EvmConfig,
}

impl EvmWallet {
    pub fn from_seed(seed: &Seed, cfg: &EvmConfig) -> Result<Self> {
        let signer = MnemonicBuilder::<English>::default()
            .phrase(seed.phrase().as_str())
            .index(0)
            .map_err(|e| Error::Evm(e.to_string()))?
            .build()
            .map_err(|e| Error::Evm(e.to_string()))?;
        Ok(Self { signer, cfg: cfg.clone() })
    }

    /// Dirección con checksum EIP-55.
    pub fn address(&self) -> String {
        self.signer.address().to_checksum(None)
    }

    pub async fn eth_balance_wei(&self) -> Result<u128> {
        let provider = self.read_provider()?;
        let bal = provider
            .get_balance(self.signer.address())
            .await
            .map_err(|e| Error::Network(e.to_string()))?;
        to_u128(bal)
    }

    pub async fn usdc_balance(&self) -> Result<u128> {
        let provider = self.read_provider()?;
        let usdc = IERC20::new(self.usdc_address()?, &provider);
        let bal = usdc
            .balanceOf(self.signer.address())
            .call()
            .await
            .map_err(|e| Error::Network(e.to_string()))?;
        to_u128(bal)
    }

    /// Valida y estima el envío sin firmar nada.
    pub async fn quote_transfer(&self, to: &str, amount: u128) -> Result<TransferQuote> {
        if amount == 0 {
            return Err(Error::InvalidAmount("el monto debe ser mayor que cero".into()));
        }
        let to = Address::from_str(to).map_err(|e| Error::InvalidAddress(e.to_string()))?;

        if amount > self.usdc_balance().await? {
            return Err(Error::InsufficientFunds);
        }

        let provider = self.read_provider()?;
        let usdc = IERC20::new(self.usdc_address()?, &provider);
        let gas_limit = usdc
            .transfer(to, U256::from(amount))
            .from(self.signer.address())
            .estimate_gas()
            .await
            .map_err(|e| Error::Evm(format!("no se pudo estimar el gas: {e}")))?;
        let fees = provider
            .estimate_eip1559_fees()
            .await
            .map_err(|e| Error::Network(e.to_string()))?;
        let max_fee_wei = u128::from(gas_limit) * fees.max_fee_per_gas;

        if self.eth_balance_wei().await? < max_fee_wei {
            return Err(Error::Evm(
                "no tienes ETH suficiente para pagar la comisión de red".into(),
            ));
        }

        Ok(TransferQuote { to, amount, gas_limit, max_fee_wei })
    }

    /// Firma y transmite. Devuelve el hash de la transacción.
    pub async fn send(&self, quote: &TransferQuote) -> Result<String> {
        let url = self.rpc_url()?;
        let provider = ProviderBuilder::new()
            .wallet(self.signer.clone())
            .connect_http(url);
        let usdc = IERC20::new(self.usdc_address()?, &provider);
        let pending = usdc
            .transfer(quote.to, U256::from(quote.amount))
            .gas(quote.gas_limit)
            .send()
            .await
            .map_err(|e| Error::Evm(e.to_string()))?;
        Ok(pending.tx_hash().to_string())
    }

    fn read_provider(&self) -> Result<impl Provider + Clone> {
        Ok(ProviderBuilder::new().connect_http(self.rpc_url()?))
    }

    fn rpc_url(&self) -> Result<url::Url> {
        self.cfg
            .rpc_url
            .parse()
            .map_err(|e: url::ParseError| Error::Network(e.to_string()))
    }

    fn usdc_address(&self) -> Result<Address> {
        Address::from_str(&self.cfg.usdc_address).map_err(|e| Error::InvalidAddress(e.to_string()))
    }
}

fn to_u128(v: U256) -> Result<u128> {
    u128::try_from(v).map_err(|_| Error::Evm("monto fuera de rango".into()))
}

/// "12.5" -> 12_500_000. Rechaza más de 6 decimales, negativos y basura.
pub fn parse_usdc(s: &str) -> Result<u128> {
    let s = s.trim();
    let bad = || Error::InvalidAmount(format!("'{s}' no es un monto válido"));
    if s.is_empty() || s.starts_with('-') {
        return Err(bad());
    }
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty() && frac.is_empty() {
        return Err(bad());
    }
    if !whole.chars().all(|c| c.is_ascii_digit()) || !frac.chars().all(|c| c.is_ascii_digit()) {
        return Err(bad());
    }
    if frac.len() > USDC_DECIMALS as usize {
        return Err(Error::InvalidAmount(format!(
            "USDC admite hasta {USDC_DECIMALS} decimales"
        )));
    }
    let whole: u128 = if whole.is_empty() { 0 } else { whole.parse().map_err(|_| bad())? };
    let frac_padded = format!("{frac:0<width$}", width = USDC_DECIMALS as usize);
    let frac: u128 = frac_padded.parse().map_err(|_| bad())?;
    whole
        .checked_mul(10u128.pow(USDC_DECIMALS as u32))
        .and_then(|w| w.checked_add(frac))
        .ok_or_else(bad)
}

/// 12_500_000 -> "12.500000"
pub fn format_usdc(amount: u128) -> String {
    let unit = 10u128.pow(USDC_DECIMALS as u32);
    format!("{}.{:0width$}", amount / unit, amount % unit, width = USDC_DECIMALS as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    const FRASE: &str =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

    #[test]
    fn direccion_bip44_vector_conocido() {
        // Dirección ETH ampliamente publicada para "abandon … about", m/44'/60'/0'/0/0.
        let seed = Seed::from_phrase(FRASE).unwrap();
        let w = EvmWallet::from_seed(&seed, &Config::testnet().evm).unwrap();
        assert_eq!(w.address(), "0x9858EfFD232B4033E47d90003D41EC34EcaEda94");
    }

    #[test]
    fn parsea_montos() {
        assert_eq!(parse_usdc("1").unwrap(), 1_000_000);
        assert_eq!(parse_usdc("12.5").unwrap(), 12_500_000);
        assert_eq!(parse_usdc("0.000001").unwrap(), 1);
        assert_eq!(parse_usdc(".5").unwrap(), 500_000);
    }

    #[test]
    fn rechaza_montos_malos() {
        for s in ["", "-1", "1.1234567", "abc", "1.2.3", "1e6", "."] {
            assert!(parse_usdc(s).is_err(), "debió fallar: {s}");
        }
    }

    #[test]
    fn formatea_montos() {
        assert_eq!(format_usdc(12_500_000), "12.500000");
        assert_eq!(format_usdc(1), "0.000001");
    }

    /// Toca la red real: `cargo test -- --ignored`
    #[tokio::test]
    #[ignore = "requiere internet"]
    async fn red_lee_saldos_en_base_sepolia() {
        let seed = Seed::from_phrase(FRASE).unwrap();
        let w = EvmWallet::from_seed(&seed, &Config::testnet().evm).unwrap();
        w.eth_balance_wei().await.unwrap();
        w.usdc_balance().await.unwrap();
    }

    #[tokio::test]
    async fn rechaza_direccion_invalida_y_monto_cero() {
        let seed = Seed::from_phrase(FRASE).unwrap();
        let w = EvmWallet::from_seed(&seed, &Config::testnet().evm).unwrap();
        assert!(matches!(
            w.quote_transfer("0x123", 1).await,
            Err(Error::InvalidAddress(_))
        ));
        assert!(matches!(
            w.quote_transfer(&w.address(), 0).await,
            Err(Error::InvalidAmount(_))
        ));
    }
}
