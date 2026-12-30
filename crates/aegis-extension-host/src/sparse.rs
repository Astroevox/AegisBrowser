//! File sparsi NTFS per i download a più connessioni.
use std::{fs::File, os::windows::io::AsRawHandle};
use windows::Win32::{
    Foundation::HANDLE,
    System::{
        IO::DeviceIoControl,
        Ioctl::{FILE_SET_SPARSE_BUFFER, FSCTL_SET_SPARSE},
    },
};

/// Con `on` le zone mai scritte non occupano disco e scrivere lontano
/// dall'inizio non costringe Windows a riempire di zeri ciò che precede.
/// A file completo si toglie: resta un file normale.
pub fn sparse(file: &File, on: bool) -> windows::core::Result<()> {
    let buffer = FILE_SET_SPARSE_BUFFER { SetSparse: on };
    let mut returned = 0;
    // SAFETY: l'handle resta valido finché vive `file`; il buffer vive per tutta la chiamata.
    unsafe {
        DeviceIoControl(
            HANDLE(file.as_raw_handle()),
            FSCTL_SET_SPARSE,
            Some(&buffer as *const _ as *const _),
            size_of::<FILE_SET_SPARSE_BUFFER>() as u32,
            None,
            0,
            Some(&mut returned),
            None,
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sparse_on_and_off() {
        let path = std::env::temp_dir().join(format!("aegis-sparse-{}", std::process::id()));
        {
            let file = std::fs::File::create(&path).unwrap();
            super::sparse(&file, true).unwrap();
            file.set_len(64 * 1024 * 1024).unwrap();
            super::sparse(&file, false).unwrap();
        }
        std::fs::remove_file(&path).unwrap();
    }
}
