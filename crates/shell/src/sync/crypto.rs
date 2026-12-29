//! CDSYNC v1 = magic | 16-byte KDF salt | 12-byte nonce | 16-byte tag | ciphertext.
//! The version fixes PBKDF2 parameters. The profile name is authenticated as AAD.
use super::{Failure, INVALID};
use serde::{Deserialize, Serialize};
use windows::{
    core::PSTR,
    Win32::{
        Foundation::{LocalFree, HLOCAL},
        Security::Cryptography::*,
    },
};

const MAGIC: &[u8; 8] = b"CDSYNC\0\x01";
const CRYPTO: &str = "Windows 加密服务不可用";
const LOCAL: &str = "本机凭据无法读取，请重新设置";
#[derive(Serialize, Deserialize)]
pub struct Key {
    pub salt: [u8; 16],
    bytes: [u8; 32],
}

fn random<const N: usize>() -> Result<[u8; N], Failure> {
    let mut buf = [0; N];
    unsafe { BCryptGenRandom(None, &mut buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|_| CRYPTO)?;
    Ok(buf)
}

impl Key {
    pub fn derive(pass: &str, salt: Option<[u8; 16]>) -> Result<Self, Failure> {
        if pass.is_empty() {
            return Err("请输入口令");
        }
        let salt = match salt {
            Some(s) => s,
            None => random()?,
        };
        let mut bytes = [0; 32];
        unsafe { BCryptDeriveKeyPBKDF2(BCRYPT_HMAC_SHA256_ALG_HANDLE, Some(pass.as_bytes()), Some(&salt), 600_000, &mut bytes, 0) }.ok().map_err(|_| CRYPTO)?;
        Ok(Self { salt, bytes })
    }
    pub fn salt(data: &[u8]) -> Result<[u8; 16], Failure> {
        if data.len() <= 52 || !data.starts_with(MAGIC) {
            return Err(INVALID);
        }
        Ok(data[8..24].try_into().unwrap())
    }
    fn crypt(&self, name: &str, input: &[u8], mut nonce: [u8; 12], tag: &mut [u8; 16], seal: bool) -> Result<Vec<u8>, Failure> {
        let mut output = vec![0; input.len()];
        let mut handle = BCRYPT_KEY_HANDLE::default();
        let mut written = 0;
        let mut info = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
            cbSize: size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
            dwInfoVersion: 1,
            pbNonce: nonce.as_mut_ptr(),
            cbNonce: 12,
            pbAuthData: name.as_ptr().cast_mut(),
            cbAuthData: name.len() as u32,
            pbTag: tag.as_mut_ptr(),
            cbTag: 16,
            ..Default::default()
        };
        let params = Some(std::ptr::addr_of_mut!(info).cast_const().cast());
        unsafe {
            BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut handle, None, &self.bytes, 0).ok().map_err(|_| CRYPTO)?;
            let status = if seal {
                BCryptEncrypt(handle, Some(input), params, None, Some(&mut output), &mut written, BCRYPT_FLAGS(0))
            } else {
                BCryptDecrypt(handle, Some(input), params, None, Some(&mut output), &mut written, BCRYPT_FLAGS(0))
            };
            let _ = BCryptDestroyKey(handle);
            if status.is_err() || written as usize != input.len() {
                return Err(if seal { CRYPTO } else { INVALID });
            }
        }
        Ok(output)
    }
    pub fn seal(&self, name: &str, plain: &[u8]) -> Result<Vec<u8>, Failure> {
        let nonce = random()?;
        let mut tag = [0; 16];
        let bytes = self.crypt(name, plain, nonce, &mut tag, true)?;
        Ok([MAGIC.as_slice(), &self.salt, &nonce, &tag, &bytes].concat())
    }
    pub fn open(&self, name: &str, data: &[u8]) -> Result<Vec<u8>, Failure> {
        if Self::salt(data)? != self.salt {
            return Err(INVALID);
        }
        self.crypt(name, &data[52..], data[24..36].try_into().unwrap(), &mut data[36..52].try_into().unwrap(), false)
    }
}

pub fn dpapi(input: &[u8], protect: bool) -> Result<Vec<u8>, Failure> {
    let src = CRYPT_INTEGER_BLOB { cbData: input.len().try_into().map_err(|_| LOCAL)?, pbData: input.as_ptr().cast_mut() };
    let mut dst = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if protect {
            CryptProtectData(&src, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut dst)
        } else {
            CryptUnprotectData(&src, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut dst)
        }
        .map_err(|_| LOCAL)?;
        if dst.pbData.is_null() {
            return Err(LOCAL);
        }
        let data = std::slice::from_raw_parts_mut(dst.pbData, dst.cbData as usize);
        let copy = data.to_vec();
        data.fill(0);
        let _ = LocalFree(Some(HLOCAL(dst.pbData.cast())));
        Ok(copy)
    }
}

pub fn base64(input: &[u8]) -> Result<String, Failure> {
    let mut size = 0;
    let flags = CRYPT_STRING(CRYPT_STRING_BASE64.0 | CRYPT_STRING_NOCRLF);
    unsafe {
        CryptBinaryToStringA(input, flags, None, &mut size).ok().map_err(|_| CRYPTO)?;
        let mut out = vec![0; size as usize];
        CryptBinaryToStringA(input, flags, Some(PSTR(out.as_mut_ptr())), &mut size).ok().map_err(|_| CRYPTO)?;
        out.truncate(size as usize);
        String::from_utf8(out).map_err(|_| CRYPTO)
    }
}
pub fn unbase64(input: &str) -> Result<Vec<u8>, Failure> {
    if input.is_empty() || input.contains('\0') {
        return Err(INVALID);
    }
    let mut size = input.len() as u32;
    let mut out = vec![0; input.len()];
    unsafe { CryptStringToBinaryA(input.as_bytes(), CRYPT_STRING_BASE64, Some(out.as_mut_ptr()), &mut size, None, None) }.map_err(|_| INVALID)?;
    out.truncate(size as usize);
    Ok(out)
}
