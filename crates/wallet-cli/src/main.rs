//! CLI de pruebas. Solo testnet: Bitcoin Signet y USDC en Base Sepolia.

use std::{fs, io::Write, path::PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use wallet_core::{
    Config, Seed, Vault,
    bitcoin::BitcoinWallet,
    evm::{EvmWallet, format_usdc, parse_usdc},
    qr::qr_text,
};
use zeroize::Zeroizing;

#[derive(Parser)]
#[command(name = "wallet", about = "Billetera de prueba (testnet): Bitcoin y USDC")]
struct Cli {
    /// Archivo de la bóveda cifrada.
    #[arg(short, long, default_value = "billetera.wallet", global = true)]
    archivo: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
enum Moneda {
    Btc,
    Usdc,
}

#[derive(Subcommand)]
enum Cmd {
    /// Crea una billetera nueva y muestra la frase de recuperación (una sola vez).
    Crear,
    /// Recupera una billetera desde su frase de 12 palabras.
    Recuperar,
    /// Muestra las direcciones.
    Direcciones,
    /// Muestra los saldos.
    Saldo,
    /// Muestra una dirección con su QR.
    Recibir {
        #[arg(value_enum)]
        moneda: Moneda,
    },
    /// Envía fondos. BTC en satoshis; USDC en dólares (ej. 12.5).
    Enviar {
        #[arg(value_enum)]
        moneda: Moneda,
        destino: String,
        monto: String,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg = Config::testnet();

    match cli.cmd {
        Cmd::Crear => {
            ensure_new(&cli.archivo)?;
            let seed = Seed::generate()?;
            let password = new_password()?;
            save(&cli.archivo, &seed, &password)?;
            println!("\nBilletera creada en {}.", cli.archivo.display());
            println!("\nANOTA ESTAS 12 PALABRAS en papel. Es la única forma de recuperar tus fondos.");
            println!("No las guardes en el celular, capturas ni en la nube.\n");
            println!("    {}\n", seed.phrase().as_str());
            show_addresses(&seed, &cfg)?;
        }
        Cmd::Recuperar => {
            ensure_new(&cli.archivo)?;
            let phrase = prompt_secret("Frase de 12 palabras: ")?;
            let seed = Seed::from_phrase(&phrase)?;
            let password = new_password()?;
            save(&cli.archivo, &seed, &password)?;
            println!("\nBilletera recuperada.");
            show_addresses(&seed, &cfg)?;
        }
        Cmd::Direcciones => {
            let seed = unlock(&cli.archivo)?;
            show_addresses(&seed, &cfg)?;
        }
        Cmd::Saldo => {
            let seed = unlock(&cli.archivo)?;
            let mut btc = BitcoinWallet::from_seed(&seed, &cfg.bitcoin)?;
            print!("Sincronizando Bitcoin… ");
            std::io::stdout().flush()?;
            btc.sync()?;
            let b = btc.balance();
            println!("listo");
            println!("BTC (signet): {} sats ({} pendientes)", b.confirmed, b.pending);

            let evm = EvmWallet::from_seed(&seed, &cfg.evm)?;
            let usdc = evm.usdc_balance().await?;
            let eth = evm.eth_balance_wei().await?;
            println!("USDC (Base Sepolia): {}", format_usdc(usdc));
            println!("ETH para comisiones: {} wei", eth);
        }
        Cmd::Recibir { moneda } => {
            let seed = unlock(&cli.archivo)?;
            let (address, uri) = match moneda {
                Moneda::Btc => {
                    let a = BitcoinWallet::from_seed(&seed, &cfg.bitcoin)?.receive_address();
                    (a.clone(), a)
                }
                Moneda::Usdc => {
                    let a = EvmWallet::from_seed(&seed, &cfg.evm)?.address();
                    (a.clone(), a)
                }
            };
            println!("{}", qr_text(&uri)?);
            println!("{address}");
        }
        Cmd::Enviar { moneda, destino, monto } => {
            let seed = unlock(&cli.archivo)?;
            match moneda {
                Moneda::Btc => {
                    let sats: u64 = monto.trim().parse().context("el monto de BTC va en satoshis")?;
                    let mut w = BitcoinWallet::from_seed(&seed, &cfg.bitcoin)?;
                    w.sync()?;
                    let quote = w.quote_send(&destino, sats)?;
                    println!("\nVas a enviar:");
                    println!("  Destino:   {}", quote.to);
                    println!("  Monto:     {} sats", quote.amount_sats);
                    println!("  Comisión:  {} sats ({} sat/vB)", quote.fee_sats, quote.fee_rate_sat_vb);
                    confirm()?;
                    let txid = w.send(quote)?;
                    println!("Enviado. Txid: {txid}");
                }
                Moneda::Usdc => {
                    let amount = parse_usdc(&monto)?;
                    let w = EvmWallet::from_seed(&seed, &cfg.evm)?;
                    let quote = w.quote_transfer(&destino, amount).await?;
                    println!("\nVas a enviar:");
                    println!("  Destino:   {}", quote.to);
                    println!("  Monto:     {} USDC", format_usdc(quote.amount));
                    println!("  Comisión máx.: {} wei de ETH", quote.max_fee_wei);
                    confirm()?;
                    let hash = w.send(&quote).await?;
                    println!("Enviado. Hash: {hash}");
                }
            }
        }
    }
    Ok(())
}

fn show_addresses(seed: &Seed, cfg: &Config) -> Result<()> {
    let btc = BitcoinWallet::from_seed(seed, &cfg.bitcoin)?;
    let evm = EvmWallet::from_seed(seed, &cfg.evm)?;
    println!("Bitcoin (signet): {}", btc.receive_address());
    println!("USDC (Base Sepolia): {}", evm.address());
    Ok(())
}

fn ensure_new(path: &PathBuf) -> Result<()> {
    if path.exists() {
        bail!("{} ya existe; no se sobrescribe. Usa otro archivo con --archivo.", path.display());
    }
    Ok(())
}

fn save(path: &PathBuf, seed: &Seed, password: &str) -> Result<()> {
    let json = Vault::seal(seed, password)?.to_json()?;
    fs::write(path, json).with_context(|| format!("no se pudo escribir {}", path.display()))
}

fn unlock(path: &PathBuf) -> Result<Seed> {
    let json = fs::read_to_string(path)
        .with_context(|| format!("no se encontró {}; crea una con `wallet crear`", path.display()))?;
    let vault = Vault::from_json(&json)?;
    let password = prompt_secret("Contraseña: ")?;
    Ok(vault.open(&password)?)
}

fn new_password() -> Result<Zeroizing<String>> {
    let a = prompt_secret("Elige una contraseña: ")?;
    if a.chars().count() < 8 {
        bail!("la contraseña debe tener al menos 8 caracteres");
    }
    let b = prompt_secret("Repite la contraseña: ")?;
    if *a != *b {
        bail!("las contraseñas no coinciden");
    }
    Ok(a)
}

fn prompt_secret(label: &str) -> Result<Zeroizing<String>> {
    Ok(Zeroizing::new(rpassword::prompt_password(label)?))
}

fn confirm() -> Result<()> {
    print!("\n¿Confirmas el envío? (escribe 'si'): ");
    std::io::stdout().flush()?;
    let mut s = String::new();
    std::io::stdin().read_line(&mut s)?;
    if s.trim().to_lowercase() != "si" {
        bail!("envío cancelado");
    }
    Ok(())
}
