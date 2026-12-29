//! Appunti per i segreti: fuori dalla cronologia di Windows (Win+V) e dalla
//! copia nel cloud, e svuotati solo se contengono ancora lo stesso testo.
use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::core::{Error, HSTRING, Result, w};

const UNICODE_TEXT: u32 = 13;

/// Chiude gli appunti anche quando si esce per un errore.
struct Opened;
impl Opened {
    fn new() -> Result<Self> {
        let mut last = Error::empty();
        // Un altro programma può tenerli aperti per un istante.
        for _ in 0..10 {
            // SAFETY: nessun puntatore; la chiusura è affidata a Drop.
            match unsafe { OpenClipboard(None) } {
                Ok(()) => return Ok(Self),
                Err(error) => last = error,
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        Err(last)
    }
}
impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: gli appunti sono stati aperti da questo thread.
        let _ = unsafe { CloseClipboard() };
    }
}

fn put(format: u32, bytes: &[u8]) -> Result<()> {
    // SAFETY: il blocco è grande quanto i dati copiati. Dopo SetClipboardData
    // appartiene a Windows; se la chiamata fallisce si libera qui.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let target = GlobalLock(block);
        if target.is_null() {
            let _ = GlobalFree(Some(block));
            return Err(Error::from_win32());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target.cast(), bytes.len());
        let _ = GlobalUnlock(block);
        if let Err(error) = SetClipboardData(format, Some(HANDLE(block.0))) {
            let _ = GlobalFree(Some(block));
            return Err(error);
        }
    }
    Ok(())
}

/// Copia un segreto e restituisce il numero che identifica questa copia.
pub fn copy_secret(text: &str) -> Result<u32> {
    let opened = Opened::new()?;
    // SAFETY: gli appunti sono aperti da questo thread, i nomi sono costanti.
    unsafe {
        EmptyClipboard()?;
        for name in [
            w!("ExcludeClipboardContentFromMonitorProcessing"),
            w!("CanIncludeInClipboardHistory"),
            w!("CanUploadToCloudClipboard"),
        ] {
            put(RegisterClipboardFormatW(name), &0u32.to_le_bytes())?;
        }
    }
    let wide: Vec<u8> = HSTRING::from(text)
        .iter()
        .chain(&[0])
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    put(UNICODE_TEXT, &wide)?;
    drop(opened);
    // SAFETY: sola lettura di un contatore.
    Ok(unsafe { GetClipboardSequenceNumber() })
}

/// Svuota gli appunti se nessuno li ha cambiati dopo `copy_secret`.
pub fn clear_secret(ticket: u32, _text: &str) {
    // SAFETY: sola lettura di un contatore, poi svuotamento ad appunti aperti.
    unsafe {
        if GetClipboardSequenceNumber() == ticket
            && let Ok(_opened) = Opened::new()
            && GetClipboardSequenceNumber() == ticket
        {
            let _ = EmptyClipboard();
        }
    }
}
