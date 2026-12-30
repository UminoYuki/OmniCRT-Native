//! Windows-only plumbing for the AI assistant: WinHTTP POST and DPAPI key
//! protection. Uses only system DLLs so the binary stays small.

use omnicrt_native::ai::Endpoint;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{LocalFree, HLOCAL};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

const ENTROPY: &[u8] = b"OmniCRT-Native/ai-key/v1";
const MAX_RESPONSE: usize = 2 * 1024 * 1024;

fn wz(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn last_err(step_zh: &str, step_en: &str) -> String {
    let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
    if omnicrt_native::i18n::is_zh() {
        let hint = match code {
            12002 => "请求超时",
            12007 => "域名解析失败",
            12029 | 12030 => "无法连接到服务器（检查网络/代理或本机模型是否已启动）",
            12175 | 12045 | 12038 | 12037 => "TLS 证书校验失败",
            _ => "",
        };
        let hint = if hint.is_empty() { String::new() } else { format!("：{hint}") };
        format!("{step_zh} 失败（错误码 {code}）{hint}")
    } else {
        let hint = match code {
            12002 => "request timed out",
            12007 => "DNS lookup failed",
            12029 | 12030 => "cannot connect to server (check network/proxy or local model)",
            12175 | 12045 | 12038 | 12037 => "TLS certificate verification failed",
            _ => "",
        };
        let hint = if hint.is_empty() { String::new() } else { format!(": {hint}") };
        format!("{step_en} failed (error {code}){hint}")
    }
}

/// POST JSON and return (status, body). `bearer` may be empty for local models.
pub fn post_json(ep: &Endpoint, bearer: &str, body: &str) -> Result<(u32, String), String> {
    unsafe {
        let agent = wz(concat!("OmniCRT-Native/", env!("CARGO_PKG_VERSION")));
        let session = Handle(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY as _,
            null(),
            null(),
            0,
        ));
        if session.0.is_null() {
            return Err(last_err("初始化网络", "Initialize network"));
        }
        WinHttpSetTimeouts(session.0, 10_000, 15_000, 30_000, 120_000);
        let host = wz(&ep.host);
        let connect = Handle(WinHttpConnect(session.0, host.as_ptr(), ep.port as _, 0));
        if connect.0.is_null() {
            return Err(last_err("连接", "Connect"));
        }
        let verb = wz("POST");
        let path = wz(&ep.path);
        let flags = if ep.https { WINHTTP_FLAG_SECURE } else { 0 };
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            flags as _,
        ));
        if request.0.is_null() {
            return Err(last_err("创建请求", "Create request"));
        }
        let mut headers = String::from("Content-Type: application/json; charset=utf-8\r\nAccept: application/json\r\n");
        if !bearer.is_empty() {
            headers.push_str("Authorization: Bearer ");
            headers.push_str(bearer);
            headers.push_str("\r\n");
        }
        let headers_w = wz(&headers);
        let bytes = body.as_bytes();
        let ok = WinHttpSendRequest(
            request.0,
            headers_w.as_ptr(),
            u32::MAX,
            bytes.as_ptr() as *const c_void,
            bytes.len() as u32,
            bytes.len() as u32,
            0,
        );
        // Wipe the header copy that held the key.
        drop(headers);
        if ok == 0 {
            return Err(last_err("发送请求", "Send request"));
        }
        if WinHttpReceiveResponse(request.0, null_mut()) == 0 {
            return Err(last_err("接收响应", "Receive response"));
        }
        let mut status: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut status as *mut u32 as *mut c_void,
            &mut size,
            null_mut(),
        );
        let mut out: Vec<u8> = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(request.0, &mut avail) == 0 {
                return Err(last_err("读取响应", "Read response"));
            }
            if avail == 0 {
                break;
            }
            let start = out.len();
            out.resize(start + avail as usize, 0);
            let mut read: u32 = 0;
            if WinHttpReadData(
                request.0,
                out[start..].as_mut_ptr() as *mut c_void,
                avail,
                &mut read,
            ) == 0
            {
                return Err(last_err("读取响应", "Read response"));
            }
            out.truncate(start + read as usize);
            if out.len() > MAX_RESPONSE {
                return Err(omnicrt_native::i18n::pick("响应过大，已中止", "Response too large; aborted").into());
            }
            if read == 0 {
                break;
            }
        }
        Ok((status, String::from_utf8_lossy(&out).into_owned()))
    }
}

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    }
}

const ONU_VAULT_ENTROPY: &[u8] = b"OmniCRT-Native/onu-mac-vault/v1";

fn protect_with(plain: &[u8], entropy_bytes: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let input = blob(plain);
        let entropy = blob(entropy_bytes);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        if CryptProtectData(&input, null(), &entropy, null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) == 0 {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as HLOCAL);
        Some(v)
    }
}

fn unprotect_with(cipher: &[u8], entropy_bytes: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let input = blob(cipher);
        let entropy = blob(entropy_bytes);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        if CryptUnprotectData(&input, null_mut(), &entropy, null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) == 0 {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
        LocalFree(out.pbData as HLOCAL);
        Some(v)
    }
}

/// Encrypt with DPAPI bound to the current Windows user.
pub fn protect(plain: &[u8]) -> Option<Vec<u8>> {
    protect_with(plain, ENTROPY)
}

pub fn unprotect(cipher: &[u8]) -> Option<Vec<u8>> {
    unprotect_with(cipher, ENTROPY)
}

/// DPAPI encryption isolated for the ONU MAC password vault.
pub fn protect_onu_vault(plain: &[u8]) -> Option<Vec<u8>> {
    protect_with(plain, ONU_VAULT_ENTROPY)
}

pub fn unprotect_onu_vault(cipher: &[u8]) -> Option<Vec<u8>> {
    unprotect_with(cipher, ONU_VAULT_ENTROPY)
}
