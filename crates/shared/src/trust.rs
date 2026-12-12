//! 信任校验：验证 node.exe 的发布者签名，并用缓存加速后续检查。
//!
//! 缓存文件经 Windows 数据保护接口加密，只能由当前用户在本机解密。

use std::collections::BTreeMap;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{LocalFree, HWND};
use windows_sys::Win32::Security::Cryptography::{
    CertCloseStore, CertFindCertificateInStore, CertFreeCertificateContext,
    CertGetCertificateContextProperty, CertGetNameStringW, CryptMsgClose, CryptMsgGetParam,
    CryptProtectData, CryptQueryObject, CryptUnprotectData, CERT_CONTEXT, CERT_FIND_SUBJECT_CERT,
    CERT_INFO, CERT_NAME_RDN_TYPE, CERT_NAME_SIMPLE_DISPLAY_TYPE,
    CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED, CERT_QUERY_FORMAT_FLAG_BINARY,
    CERT_QUERY_OBJECT_FILE, CERT_SHA1_HASH_PROP_ID, CMSG_SIGNER_INFO, CMSG_SIGNER_INFO_PARAM,
    CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB, HCERTSTORE, PKCS_7_ASN_ENCODING,
    X509_ASN_ENCODING, szOID_ORGANIZATION_NAME,
};
use windows_sys::Win32::Security::WinTrust::{
    WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
    WINTRUST_FILE_INFO, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_REVOCATION_CHECK_NONE,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

use crate::config::Config;
use crate::paths::Paths;

#[derive(Clone, Debug)]
pub struct SignatureInfo {
    pub valid: bool,
    /// 证书主题，例如 `O=OpenJS Foundation, CN=OpenJS Foundation`
    pub subject: String,
    /// 签名证书的 SHA-1 指纹（十六进制）
    pub thumbprint: String,
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

/// 读取证书名称：kind 为名称类型，oid 为 RDN 的对象标识（仅 CERT_NAME_RDN_TYPE 使用）
fn name_string(ctx: *const CERT_CONTEXT, kind: u32, oid: *const u8) -> String {
    let mut buf = vec![0u16; 1024];
    let n = unsafe {
        CertGetNameStringW(ctx, kind, 0, oid as *const _, buf.as_mut_ptr(), buf.len() as u32)
    };
    let len = n.saturating_sub(1) as usize;
    String::from_utf16_lossy(&buf[..len.min(buf.len())])
}

/// 提取签名证书的主题和指纹
unsafe fn signer_of(path: &[u16]) -> Option<(String, String)> {
    let mut store: HCERTSTORE = std::ptr::null_mut();
    let mut msg: *mut core::ffi::c_void = std::ptr::null_mut();
    let found = CryptQueryObject(
        CERT_QUERY_OBJECT_FILE,
        path.as_ptr() as *const _,
        CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
        CERT_QUERY_FORMAT_FLAG_BINARY,
        0,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        &mut store,
        &mut msg,
        std::ptr::null_mut(),
    );
    if found == 0 {
        return None;
    }

    let mut size = 0u32;
    let mut buf: Vec<u8> = Vec::new();
    if CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, std::ptr::null_mut(), &mut size) != 0 {
        buf = vec![0u8; size as usize];
        if CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, buf.as_mut_ptr() as *mut _, &mut size)
            == 0
        {
            buf.clear();
        }
    }

    let mut result: Option<(String, String)> = None;
    if !buf.is_empty() {
        let signer = buf.as_ptr() as *const CMSG_SIGNER_INFO;
        let mut cert_info: CERT_INFO = std::mem::zeroed();
        cert_info.Issuer = (*signer).Issuer;
        cert_info.SerialNumber = (*signer).SerialNumber;
        let ctx = CertFindCertificateInStore(
            store,
            X509_ASN_ENCODING | PKCS_7_ASN_ENCODING,
            0,
            CERT_FIND_SUBJECT_CERT,
            &cert_info as *const _ as *const _,
            std::ptr::null(),
        );
        if !ctx.is_null() {
            let cn = name_string(ctx, CERT_NAME_SIMPLE_DISPLAY_TYPE, std::ptr::null());
            let org = name_string(ctx, CERT_NAME_RDN_TYPE, szOID_ORGANIZATION_NAME);
            let mut hash_len = 0u32;
            CertGetCertificateContextProperty(
                ctx,
                CERT_SHA1_HASH_PROP_ID,
                std::ptr::null_mut(),
                &mut hash_len,
            );
            let mut hash = vec![0u8; hash_len as usize];
            let mut blob = CRYPT_INTEGER_BLOB {
                cbData: hash_len,
                pbData: hash.as_mut_ptr(),
            };
            CertGetCertificateContextProperty(
                ctx,
                CERT_SHA1_HASH_PROP_ID,
                &mut blob as *mut _ as *mut _,
                &mut hash_len,
            );
            let thumbprint: String = hash.iter().map(|b| format!("{b:02x}")).collect();
            let mut parts = Vec::new();
            if !org.is_empty() {
                parts.push(format!("O={org}"));
            }
            if !cn.is_empty() {
                parts.push(format!("CN={cn}"));
            }
            result = Some((parts.join(", "), thumbprint));
            CertFreeCertificateContext(ctx);
        }
    }

    CryptMsgClose(msg);
    CertCloseStore(store, 0);
    result
}

/// 验证文件的 Authenticode 签名
pub fn verify_signature(path: &Path) -> SignatureInfo {
    let mut info = SignatureInfo {
        valid: false,
        subject: String::new(),
        thumbprint: String::new(),
    };
    let w = wide(path);
    unsafe {
        let mut file_info = WINTRUST_FILE_INFO {
            cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: w.as_ptr(),
            hFile: std::ptr::null_mut(),
            pgKnownSubject: std::ptr::null_mut(),
        };
        let mut data = WINTRUST_DATA {
            cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
            pPolicyCallbackData: std::ptr::null_mut(),
            pSIPClientData: std::ptr::null_mut(),
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 {
                pFile: &mut file_info,
            },
            dwStateAction: WTD_STATEACTION_VERIFY,
            hWVTStateData: std::ptr::null_mut(),
            pwszURLReference: std::ptr::null_mut(),
            dwProvFlags: WTD_REVOCATION_CHECK_NONE,
            dwUIContext: 0,
            pSignatureSettings: std::ptr::null_mut(),
        };
        let action = &WINTRUST_ACTION_GENERIC_VERIFY_V2 as *const _ as *mut _;
        let hwnd: HWND = std::ptr::null_mut();
        let hr = WinVerifyTrust(
            hwnd,
            action,
            &mut data as *mut WINTRUST_DATA as *mut core::ffi::c_void,
        );
        info.valid = hr == 0;
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = WinVerifyTrust(
            hwnd,
            action,
            &mut data as *mut WINTRUST_DATA as *mut core::ffi::c_void,
        );
    }
    if info.valid {
        if let Some((subject, thumbprint)) = unsafe { signer_of(&w) } {
            info.subject = subject;
            info.thumbprint = thumbprint;
        } else {
            // 签名有效但读不出证书时不放行
            info.valid = false;
        }
    }
    info
}

/// 证书主题中是否包含允许的签名者（匹配 O= 或 CN=）
pub fn subject_matches(subject: &str, allowed: &[String]) -> bool {
    allowed.iter().any(|signer| {
        let signer = signer.trim();
        subject.split(',').any(|part| {
            let part = part.trim();
            match part.split_once('=') {
                Some((key, value)) => {
                    matches!(key.trim().to_uppercase().as_str(), "O" | "CN")
                        && value.trim().eq_ignore_ascii_case(signer)
                }
                None => part.eq_ignore_ascii_case(signer),
            }
        })
    })
}

/// 读取文件的版本资源
pub fn file_version(path: &Path) -> Option<String> {
    let w = wide(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(w.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(w.as_ptr(), 0, size, data.as_mut_ptr() as *mut _) == 0 {
            return None;
        }
        let mut out: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let query: Vec<u16> = "\\VarFileInfo\\Translation"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut pair = [0u16, 0x16];
        if VerQueryValueW(data.as_ptr() as *const _, query.as_ptr(), &mut out, &mut len) != 0
            && len >= 4
            && !out.is_null()
        {
            let words = out as *const u16;
            pair = [*words, *words.add(1)];
        }
        for version_key in ["ProductVersion", "FileVersion"] {
            let text = format!("\\StringFileInfo\\{:04x}{:04x}\\{version_key}", pair[0], pair[1]);
            let query: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let mut out: *mut core::ffi::c_void = std::ptr::null_mut();
            let mut len = 0u32;
            if VerQueryValueW(data.as_ptr() as *const _, query.as_ptr(), &mut out, &mut len) != 0
                && !out.is_null()
            {
                let mut text: Vec<u16> = Vec::new();
                let mut cursor = out as *const u16;
                for _ in 0..256 {
                    let c = *cursor;
                    if c == 0 {
                        break;
                    }
                    text.push(c);
                    cursor = cursor.add(1);
                }
                let s = String::from_utf16_lossy(&text);
                return Some(s.trim().to_string());
            }
        }
    }
    None
}

/// 版本资源中的版本号是否与版本目录一致
pub fn version_matches(file_version: &str, expected: &str) -> bool {
    let numbers: Vec<&str> = file_version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .collect();
    let parts: Vec<&str> = expected
        .split('-')
        .next()
        .unwrap_or("")
        .split('.')
        .collect();
    numbers.len() >= parts.len() && numbers.iter().zip(parts.iter()).all(|(a, b)| *a == *b)
}

// ---------- 信任缓存 ----------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NodeTrust {
    pub size: u64,
    pub mtime: i64,
    pub signer: String,
}

/// 信任缓存：node.exe 的校验结果，以及包管理器入口脚本的哈希
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct TrustStore {
    #[serde(default)]
    pub nodes: BTreeMap<String, NodeTrust>,
    #[serde(default)]
    pub scripts: BTreeMap<String, String>,
}

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    }
}

/// 使用当前用户的账户加密数据
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    let input = blob(data);
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let result = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if result == 0 {
        return Err("无法加密信任缓存".to_string());
    }
    let out = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe {
        LocalFree(output.pbData as *mut _);
    }
    Ok(out)
}

/// 解密由 `protect` 加密的数据
pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    let input = blob(data);
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let result = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if result == 0 {
        return Err("无法解密信任缓存".to_string());
    }
    let out = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe {
        LocalFree(output.pbData as *mut _);
    }
    Ok(out)
}

fn store_path(paths: &Paths) -> PathBuf {
    paths.verify().join("trust.bin")
}

/// 读取信任缓存；文件缺失或无法解密时返回空缓存
pub fn load_store(paths: &Paths) -> TrustStore {
    std::fs::read(store_path(paths))
        .map_err(|e| e.to_string())
        .and_then(|sealed| unprotect(&sealed))
        .and_then(|plain| {
            serde_json::from_slice::<TrustStore>(&plain).map_err(|e| e.to_string())
        })
        .unwrap_or_default()
}

pub fn save_store(paths: &Paths, store: &TrustStore) -> Result<(), String> {
    std::fs::create_dir_all(paths.verify()).map_err(|e| e.to_string())?;
    let plain = serde_json::to_vec(store).map_err(|e| e.to_string())?;
    let sealed = protect(&plain)?;
    let file = store_path(paths);
    let tmp = file.with_extension("bin.tmp");
    let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    f.write_all(&sealed).map_err(|e| e.to_string())?;
    drop(f);
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())
}

fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 校验 node.exe 的发布者，并记录结果。结果与文件的大小和修改时间绑定
pub fn check_node(
    cfg: &Config,
    node_exe: &Path,
    version: &str,
    store: &mut TrustStore,
) -> Result<(), String> {
    let meta = std::fs::metadata(node_exe)
        .map_err(|_| format!("找不到 {}", node_exe.display()))?;
    let key = node_exe.to_string_lossy().to_lowercase();
    let mtime = mtime_of(&meta);
    if let Some(t) = store.nodes.get(&key) {
        if t.size == meta.len() && t.mtime == mtime {
            return Ok(());
        }
    }

    let sig = verify_signature(node_exe);
    if !sig.valid {
        return Err(format!(
            "NVMRS4301：{} 的数字签名无效，已拒绝运行",
            node_exe.display()
        ));
    }
    if !subject_matches(&sig.subject, &cfg.signers()) {
        return Err(format!(
            "NVMRS4301：{} 的签名者不在允许列表中（{}）",
            node_exe.display(),
            sig.subject
        ));
    }
    let pins: Vec<String> = cfg
        .allowed_thumbprints
        .iter()
        .flat_map(|s| s.split(','))
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if !pins.is_empty() && !pins.iter().any(|p| *p == sig.thumbprint.to_lowercase()) {
        return Err(format!(
            "NVMRS4301：{} 的签名证书指纹不在允许列表中",
            node_exe.display()
        ));
    }
    if let Some(v) = file_version(node_exe) {
        if !version_matches(&v, version) {
            return Err(format!(
                "NVMRS4314：{} 的文件版本（{v}）与版本目录（{version}）不一致",
                node_exe.display()
            ));
        }
    }

    store.nodes.insert(
        key,
        NodeTrust {
            size: meta.len(),
            mtime,
            signer: sig.subject,
        },
    );
    Ok(())
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let data = std::fs::read(path).map_err(|e| format!("无法读取 {}：{e}", path.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(&data);
    Ok(hex(&hasher.finalize()))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 记录入口脚本的哈希
pub fn remember_script(store: &mut TrustStore, path: &Path) {
    if let Ok(hash) = sha256_file(path) {
        store
            .scripts
            .insert(path.to_string_lossy().to_lowercase(), hash);
    }
}

/// 检查入口脚本自记录以来是否被修改
pub fn script_unchanged(store: &TrustStore, path: &Path) -> bool {
    match store.scripts.get(&path.to_string_lossy().to_lowercase()) {
        Some(expected) => sha256_file(path)
            .map(|h| h == *expected)
            .unwrap_or(false),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_signers_in_subject() {
        let allowed = vec!["OpenJS Foundation".to_string()];
        assert!(subject_matches(
            "O=OpenJS Foundation, CN=OpenJS Foundation",
            &allowed
        ));
        assert!(!subject_matches("CN=Someone Else", &allowed));
        assert!(subject_matches("OpenJS Foundation", &allowed));
    }

    #[test]
    fn compares_file_versions() {
        assert!(version_matches("24.20.0", "24.20.0"));
        assert!(version_matches("24.20.0.0", "24.20.0"));
        assert!(!version_matches("24.19.0", "24.20.0"));
        assert!(version_matches("27.0.0.0", "27.0.0-alpha.0.0.0"));
    }

    #[test]
    fn round_trips_protected_data() {
        let sealed = protect(b"hello").unwrap();
        assert_ne!(sealed, b"hello");
        assert_eq!(unprotect(&sealed).unwrap(), b"hello");
    }
}
