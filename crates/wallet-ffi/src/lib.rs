//! Puente hacia Swift. Expone un único objeto, `WalletEngine`, con operaciones bloqueantes:
//! la app las llama desde un hilo en segundo plano (nunca desde el hilo principal).

use std::path::PathBuf;
use std::sync::Mutex;

use wallet_core::bitcoin::BitcoinWallet;
use wallet_core::evm::{EvmWallet, format_usdc, parse_usdc};
use wallet_core::{Config, Seed, Vault};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum WalletError {
    #[error("{message}")]
    Failed { message: String },
    #[error("La billetera está bloqueada.")]
    Locked,
    #[error("Contraseña incorrecta.")]
    WrongPassword,
}

impl From<wallet_core::Error> for WalletError {
    fn from(e: wallet_core::Error) -> Self {
        match e {
            wallet_core::Error::BadPasswordOrCorrupt => WalletError::WrongPassword,
            other => WalletError::Failed { message: other.to_string() },
        }
    }
}

type Result<T> = std::result::Result<T, WalletError>;

fn fail<T>(msg: &str) -> Result<T> {
    Err(WalletError::Failed { message: msg.to_string() })
}

#[derive(uniffi::Enum)]
pub enum Asset {
    Btc,
    Usdc,
}

#[derive(uniffi::Record)]
pub struct Balances {
    /// Texto listo para mostrar, ej. "0.00120000".
    pub btc: String,
    pub btc_pending: String,
    pub usdc: String,
}

struct Session {
    btc: BitcoinWallet,
    evm: EvmWallet,
}

#[derive(uniffi::Object)]
pub struct WalletEngine {
    vault_path: PathBuf,
    cfg: Config,
    rt: tokio::runtime::Runtime,
    session: Mutex<Option<Session>>,
}

#[uniffi::export]
impl WalletEngine {
    /// `data_dir`: carpeta privada de la app donde se guarda la bóveda cifrada.
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| WalletError::Failed { message: e.to_string() })?;
        Ok(Self {
            vault_path: PathBuf::from(data_dir).join("vault.json"),
            cfg: Config::testnet(),
            rt,
            session: Mutex::new(None),
        })
    }

    pub fn has_wallet(&self) -> bool {
        self.vault_path.exists()
    }

    /// Crea una billetera nueva, guarda la bóveda y devuelve las 12 palabras.
    pub fn create(&self, password: String) -> Result<Vec<String>> {
        if self.has_wallet() {
            return fail("Ya existe una billetera en este dispositivo.");
        }
        let seed = Seed::generate()?;
        let words = seed.phrase().split_whitespace().map(String::from).collect();
        self.store(&seed, &password)?;
        Ok(words)
    }

    pub fn restore(&self, phrase: String, password: String) -> Result<()> {
        if self.has_wallet() {
            return fail("Ya existe una billetera en este dispositivo.");
        }
        let seed = Seed::from_phrase(&phrase)?;
        self.store(&seed, &password)
    }

    pub fn unlock(&self, password: String) -> Result<()> {
        let json = std::fs::read_to_string(&self.vault_path)
            .map_err(|e| WalletError::Failed { message: e.to_string() })?;
        let seed = Vault::from_json(&json)?.open(&password)?;
        self.start_session(&seed)
    }

    pub fn lock(&self) {
        *self.session.lock().unwrap() = None;
    }

    pub fn balances(&self) -> Result<Balances> {
        let mut guard = self.session.lock().unwrap();
        let s = guard.as_mut().ok_or(WalletError::Locked)?;
        s.btc.sync()?;
        let b = s.btc.balance();
        let usdc = self.rt.block_on(s.evm.usdc_balance())?;
        Ok(Balances {
            btc: fmt_btc(b.confirmed),
            btc_pending: fmt_btc(b.pending),
            usdc: format_usdc(usdc),
        })
    }

    pub fn receive_address(&self, asset: Asset) -> Result<String> {
        let guard = self.session.lock().unwrap();
        let s = guard.as_ref().ok_or(WalletError::Locked)?;
        Ok(match asset {
            Asset::Btc => s.btc.receive_address(),
            Asset::Usdc => s.evm.address(),
        })
    }

    /// Valida, firma y transmite. `amount` en unidades normales ("0.001" BTC, "12.5" USDC).
    pub fn send(&self, asset: Asset, to: String, amount: String) -> Result<String> {
        let mut guard = self.session.lock().unwrap();
        let s = guard.as_mut().ok_or(WalletError::Locked)?;
        match asset {
            Asset::Btc => {
                s.btc.sync()?;
                let quote = s.btc.quote_send(&to, parse_btc(&amount)?)?;
                Ok(s.btc.send(quote)?.to_string())
            }
            Asset::Usdc => {
                let quote = self.rt.block_on(s.evm.quote_transfer(&to, parse_usdc(&amount)?))?;
                Ok(self.rt.block_on(s.evm.send(&quote))?)
            }
        }
    }
}

impl WalletEngine {
    fn store(&self, seed: &Seed, password: &str) -> Result<()> {
        let json = Vault::seal(seed, password)?.to_json()?;
        if let Some(dir) = self.vault_path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| WalletError::Failed { message: e.to_string() })?;
        }
        std::fs::write(&self.vault_path, json)
            .map_err(|e| WalletError::Failed { message: e.to_string() })?;
        self.start_session(seed)
    }

    fn start_session(&self, seed: &Seed) -> Result<()> {
        let btc = BitcoinWallet::from_seed(seed, &self.cfg.bitcoin)?;
        let evm = EvmWallet::from_seed(seed, &self.cfg.evm)?;
        *self.session.lock().unwrap() = Some(Session { btc, evm });
        Ok(())
    }
}

fn fmt_btc(sats: u64) -> String {
    format!("{}.{:08}", sats / 100_000_000, sats % 100_000_000)
}

/// "0.001" -> 100_000 sats. Rechaza negativos, basura y más de 8 decimales.
fn parse_btc(s: &str) -> Result<u64> {
    let s = s.trim();
    let bad = || WalletError::Failed { message: format!("'{s}' no es un monto válido") };
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if (whole.is_empty() && frac.is_empty())
        || !whole.chars().all(|c| c.is_ascii_digit())
        || !frac.chars().all(|c| c.is_ascii_digit())
        || frac.len() > 8
    {
        return Err(bad());
    }
    let whole: u64 = if whole.is_empty() { 0 } else { whole.parse().map_err(|_| bad())? };
    let frac: u64 = format!("{frac:0<8}").parse().map_err(|_| bad())?;
    whole.checked_mul(100_000_000).and_then(|w| w.checked_add(frac)).ok_or_else(bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn btc_montos() {
        assert_eq!(parse_btc("0.001").unwrap(), 100_000);
        assert_eq!(parse_btc("1").unwrap(), 100_000_000);
        assert!(parse_btc("-1").is_err());
        assert!(parse_btc("0.123456789").is_err());
        assert_eq!(fmt_btc(120_000), "0.00120000");
    }
}
