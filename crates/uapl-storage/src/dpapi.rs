//! Windows user-bound key wrapping. No machine-wide fallback.
use super::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
use zeroize::Zeroize;

fn transform(input: &[u8], protect: bool) -> Result<Zeroizing<Vec<u8>>> {
    ensure!(!input.is_empty() && input.len() <= 4096, "invalid key size");
    let source = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the source slice lives through the call. DPAPI reads it and
    // allocates the result. No optional pointers or interactive prompts.
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &source,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &source,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    ensure!(!output.pbData.is_null(), "empty DPAPI result");
    // SAFETY: DPAPI returned cbData initialized bytes. Copy, wipe, then
    // release the allocation with LocalFree exactly once.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Ok(copy)
    }
}

impl Vault {
    pub fn init_user(root: &Path) -> Result<Self> {
        let mut key = Zeroizing::new([0; 32]);
        OsRng.try_fill_bytes(key.as_mut())?;
        let wrapped = transform(key.as_ref(), true)?;
        ensure!(
            transform(&wrapped, false)?.as_slice() == key.as_ref(),
            "key recovery test failed"
        );
        let vault = Self::create(root, &key)?;
        let mut tmp = NamedTempFile::new_in(root)?;
        tmp.write_all(&wrapped)?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(root.join("user.dpapi"))?;
        Ok(vault)
    }
    pub fn open_user(root: &Path) -> Result<Self> {
        let mut blob = vec![];
        fs::File::open(root.join("user.dpapi"))?
            .take(4097)
            .read_to_end(&mut blob)?;
        let raw = transform(&blob, false)?;
        Self::open(root, raw.as_slice().try_into()?)
    }
}
#[test]
fn protected_reopen() -> Result<()> {
    let d = tempfile::tempdir()?;
    let root = d.path().join("v");
    let mut v = Vault::init_user(&root)?;
    v.put("synthetic", "local", "1", b"hello")?;
    drop(v);
    assert_eq!(Vault::open_user(&root)?.verify()?, 1);
    fs::write(root.join("user.dpapi"), b"corrupt")?;
    assert!(Vault::open_user(&root).is_err());
    Ok(())
}
