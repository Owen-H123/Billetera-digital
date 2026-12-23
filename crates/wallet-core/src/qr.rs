//! QR para recibir: se dibuja con caracteres Unicode, sirve en terminal y se reutiliza en la UI.

use qrcode::{QrCode, render::unicode};

use crate::error::{Error, Result};

pub fn qr_text(data: &str) -> Result<String> {
    let code = QrCode::new(data.as_bytes()).map_err(|e| Error::Crypto(e.to_string()))?;
    Ok(code
        .render::<unicode::Dense1x2>()
        .quiet_zone(true)
        .build())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genera_qr_no_vacio() {
        let qr = qr_text("bitcoin:tb1qexample").unwrap();
        assert!(qr.lines().count() > 10);
    }
}
