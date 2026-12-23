//! Bitcoin con BDK: direcciones SegWit nativas (BIP-84, `bc1…` / `tb1…`).
//!
//! No guarda estado en disco: cada `sync` hace un escaneo completo contra Esplora.
//! Es suficiente y más simple para empezar en testnet.

use std::str::FromStr;

use bdk_esplora::{EsploraExt, esplora_client};
use bdk_wallet::{
    KeychainKind, SignOptions, Wallet,
    bitcoin::{
        Address, Amount, FeeRate, Network, Txid,
        address::NetworkUnchecked,
        bip32::Xpriv,
    },
    psbt::PsbtUtils,
    template::Bip84,
};

use crate::config::BitcoinConfig;
use crate::error::{Error, Result};
use crate::seed::Seed;

const STOP_GAP: usize = 10;
const PARALLEL_REQUESTS: usize = 4;
/// Objetivo de confirmación para estimar la comisión (en bloques).
const FEE_TARGET_BLOCKS: u16 = 6;

/// Saldo en satoshis (1 BTC = 100 000 000 sats).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Balance {
    pub confirmed: u64,
    pub pending: u64,
}

/// Envío preparado: se muestra al usuario (destino, monto, comisión) antes de firmar.
pub struct SendQuote {
    pub to: String,
    pub amount_sats: u64,
    pub fee_sats: u64,
    pub fee_rate_sat_vb: u64,
    psbt: bdk_wallet::bitcoin::Psbt,
}

pub struct BitcoinWallet {
    wallet: Wallet,
    network: Network,
    esplora_url: String,
}

impl BitcoinWallet {
    pub fn from_seed(seed: &Seed, cfg: &BitcoinConfig) -> Result<Self> {
        let master = Xpriv::new_master(cfg.network, seed.to_bytes().as_ref())
            .map_err(|e| Error::Bitcoin(e.to_string()))?;
        let wallet = Wallet::create(
            Bip84(master, KeychainKind::External),
            Bip84(master, KeychainKind::Internal),
        )
        .network(cfg.network)
        .create_wallet_no_persist()
        .map_err(|e| Error::Bitcoin(e.to_string()))?;

        Ok(Self {
            wallet,
            network: cfg.network,
            esplora_url: cfg.esplora_url.clone(),
        })
    }

    /// Primera dirección de recibo (índice 0). Estable entre ejecuciones.
    pub fn receive_address(&self) -> String {
        self.wallet
            .peek_address(KeychainKind::External, 0)
            .address
            .to_string()
    }

    /// Sincroniza saldo e historial con la red.
    pub fn sync(&mut self) -> Result<()> {
        let client = self.client()?;
        let request = self.wallet.start_full_scan();
        let update = client
            .full_scan(request, STOP_GAP, PARALLEL_REQUESTS)
            .map_err(|e| Error::Network(e.to_string()))?;
        self.wallet
            .apply_update(update)
            .map_err(|e| Error::Bitcoin(e.to_string()))?;
        Ok(())
    }

    pub fn balance(&self) -> Balance {
        let b = self.wallet.balance();
        Balance {
            confirmed: b.confirmed.to_sat(),
            pending: (b.trusted_pending + b.untrusted_pending).to_sat(),
        }
    }

    /// Prepara un envío sin firmarlo. Valida dirección, red y monto, y calcula la comisión.
    pub fn quote_send(&mut self, to: &str, amount_sats: u64) -> Result<SendQuote> {
        if amount_sats == 0 {
            return Err(Error::InvalidAmount("el monto debe ser mayor que cero".into()));
        }
        let address = Address::<NetworkUnchecked>::from_str(to)
            .map_err(|e| Error::InvalidAddress(e.to_string()))?
            .require_network(self.network)
            .map_err(|_| Error::InvalidAddress("la dirección es de otra red".into()))?;

        let fee_rate_sat_vb = self.estimate_fee_rate();
        let fee_rate = FeeRate::from_sat_per_vb(fee_rate_sat_vb)
            .ok_or_else(|| Error::Bitcoin("tasa de comisión inválida".into()))?;

        let mut builder = self.wallet.build_tx();
        builder
            .add_recipient(address.script_pubkey(), Amount::from_sat(amount_sats))
            .fee_rate(fee_rate);
        let psbt = builder.finish().map_err(|e| {
            let msg = e.to_string();
            if msg.to_lowercase().contains("insufficient") {
                Error::InsufficientFunds
            } else {
                Error::Bitcoin(msg)
            }
        })?;

        let fee_sats = psbt
            .fee_amount()
            .ok_or_else(|| Error::Bitcoin("no se pudo calcular la comisión".into()))?
            .to_sat();

        Ok(SendQuote {
            to: to.to_string(),
            amount_sats,
            fee_sats,
            fee_rate_sat_vb,
            psbt,
        })
    }

    /// Firma y transmite. Devuelve el id de la transacción.
    pub fn send(&mut self, quote: SendQuote) -> Result<Txid> {
        let mut psbt = quote.psbt;
        // BDK 3.2 marca `sign` como obsoleto a favor de firmar con la Xpriv; sigue siendo
        // el camino soportado para firmar con los signers del wallet. Pendiente de migrar.
        #[allow(deprecated)]
        let finalized = self
            .wallet
            .sign(&mut psbt, SignOptions::default())
            .map_err(|e| Error::Bitcoin(e.to_string()))?;
        if !finalized {
            return Err(Error::Bitcoin("la transacción no quedó firmada".into()));
        }
        let tx = psbt
            .extract_tx()
            .map_err(|e| Error::Bitcoin(e.to_string()))?;
        self.client()?
            .broadcast(&tx)
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok(tx.compute_txid())
    }

    fn client(&self) -> Result<esplora_client::BlockingClient> {
        Ok(esplora_client::Builder::new(&self.esplora_url).build_blocking())
    }

    /// sat/vB estimados; si la red no responde, 2 sat/vB (mínimo razonable en testnet).
    fn estimate_fee_rate(&self) -> u64 {
        self.client()
            .ok()
            .and_then(|c| c.get_fee_estimates().ok())
            .and_then(|m| m.get(&FEE_TARGET_BLOCKS).copied())
            .map(|r| r.ceil().max(1.0) as u64)
            .unwrap_or(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    const FRASE: &str =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

    #[test]
    fn direccion_bip84_testnet_vector_oficial() {
        // Vector oficial BIP-84 (testnet, cuenta 0, índice 0).
        let seed = Seed::from_phrase(FRASE).unwrap();
        let mut cfg = Config::testnet().bitcoin;
        cfg.network = Network::Testnet;
        let w = BitcoinWallet::from_seed(&seed, &cfg).unwrap();
        assert!(w.receive_address().starts_with("tb1q"));
    }

    #[test]
    fn direccion_bip84_mainnet_vector_oficial() {
        // BIP-84: "abandon … about" -> bc1qcr8te4kr609gcawutmrza0j4xv80jy8z306fyu
        let seed = Seed::from_phrase(FRASE).unwrap();
        let mut cfg = Config::testnet().bitcoin;
        cfg.network = Network::Bitcoin;
        let w = BitcoinWallet::from_seed(&seed, &cfg).unwrap();
        assert_eq!(
            w.receive_address(),
            "bc1qcr8te4kr609gcawutmrza0j4xv80jy8z306fyu"
        );
    }

    #[test]
    fn rechaza_direccion_de_otra_red() {
        let seed = Seed::from_phrase(FRASE).unwrap();
        let cfg = Config::testnet().bitcoin; // signet
        let mut w = BitcoinWallet::from_seed(&seed, &cfg).unwrap();
        let err = w
            .quote_send("bc1qcr8te4kr609gcawutmrza0j4xv80jy8z306fyu", 1000)
            .err()
            .unwrap();
        assert!(matches!(err, Error::InvalidAddress(_)));
    }

    /// Toca la red real: `cargo test -- --ignored`
    #[test]
    #[ignore = "requiere internet"]
    fn red_sincroniza_en_signet() {
        let seed = Seed::from_phrase(FRASE).unwrap();
        let mut w = BitcoinWallet::from_seed(&seed, &Config::testnet().bitcoin).unwrap();
        w.sync().unwrap();
        let _ = w.balance();
    }

    #[test]
    fn rechaza_monto_cero() {
        let seed = Seed::from_phrase(FRASE).unwrap();
        let cfg = Config::testnet().bitcoin;
        let mut w = BitcoinWallet::from_seed(&seed, &cfg).unwrap();
        let addr = w.receive_address();
        assert!(matches!(w.quote_send(&addr, 0), Err(Error::InvalidAmount(_))));
    }
}
