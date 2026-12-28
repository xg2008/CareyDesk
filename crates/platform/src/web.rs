//! Fetching documents, and new versions of the program.
pub use smooth_core::search::encode as percent_encode;
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::{ERROR_TIMEOUT, E_BOUNDS, E_INVALIDARG};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::UI::Shell::UrlCombineW;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    fetch(url, LIMIT, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// The server has answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// Keep the updater's per-operation timeouts and streaming progress on large downloads.
pub fn fetch(url: &str, limit: usize, so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    Request::get(url, None).run(Some(limit), so_far, |_| true).map(|(_, bytes)| bytes)
}

/// Blocking HTTPS. The byte limit is checked before appending each chunk.
pub fn request(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>, timeout_ms: i32, limit: usize) -> Result<Vec<u8>> {
    Request { method, headers, body, ..Request::get(url, Some(timeout_ms)) }.run(Some(limit), |_| {}, |_| true).map(|(_, bytes)| bytes)
}

/// Follow a bounded HTTPS redirect chain without downloading the last response body.
pub fn resolve_redirect_url(url: &str, timeout_ms: i32) -> Result<String> {
    Request::get(url, Some(timeout_ms)).run(None, |_| {}, |_| true).map(|(url, _)| url)
}

/// Validate the original URL and every Location *before* connecting. A share link
/// gets its final URL and document from the same GET, including for one-use links.
pub(crate) fn get_checked(url: &str, headers: &[(&str, &str)], timeout_ms: i32, limit: usize, allowed: impl Fn(&str) -> bool) -> Result<(String, Vec<u8>)> {
    Request { headers, ..Request::get(url, Some(timeout_ms)) }.run(Some(limit), |_| {}, allowed)
}

struct Request<'a> {
    method: &'a str,
    url: &'a str,
    headers: &'a [(&'a str, &'a str)],
    body: Option<&'a [u8]>,
    deadline: Option<Instant>,
}

fn token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
}

fn crack(url: &str) -> Result<(HSTRING, u16, HSTRING)> {
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        let mut u = URL_COMPONENTS {
            dwStructSize: size_of::<URL_COMPONENTS>() as u32,
            dwHostNameLength: u32::MAX,
            dwUrlPathLength: u32::MAX,
            dwUserNameLength: u32::MAX,
            dwPasswordLength: u32::MAX,
            ..Default::default()
        };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS || u.dwHostNameLength == 0 || u.dwUserNameLength != 0 || u.dwPasswordLength != 0 {
            return Err(E_INVALIDARG.into());
        }
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        let path = if u.dwUrlPathLength == 0 { HSTRING::from("/") } else { HSTRING::from_wide(std::slice::from_raw_parts(u.lpszUrlPath.0, u.dwUrlPathLength as usize)) };
        Ok((host, u.nPort, path))
    }
}

fn redirect(r: &Handle, base: &str) -> Result<String> {
    unsafe {
        let mut location = [0u16; 8192];
        let mut bytes = size_of_val(&location) as u32;
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_LOCATION, None, Some(location.as_mut_ptr().cast()), &mut bytes, std::ptr::null_mut())?;
        let mut out = [0u16; 8192];
        let mut len = out.len() as u32;
        UrlCombineW(&HSTRING::from(base), &HSTRING::from_wide(&location[..bytes as usize / 2]), Some(PWSTR(out.as_mut_ptr())), &mut len, 0)?;
        Ok(crate::util::text(&out))
    }
}

impl<'a> Request<'a> {
    fn get(url: &'a str, timeout: Option<i32>) -> Self {
        let deadline = timeout.map(|ms| Instant::now() + Duration::from_millis(if ms > 0 { ms as u64 } else { 4000 }));
        Self { method: "GET", url, headers: &[], body: None, deadline }
    }

    fn remaining(&self) -> Result<i32> {
        match self.deadline {
            None => Ok(5000),
            Some(end) => end.checked_duration_since(Instant::now()).map(|d| d.as_millis().max(1) as i32).ok_or_else(|| ERROR_TIMEOUT.to_hresult().into()),
        }
    }

    fn run(self, limit: Option<usize>, mut so_far: impl FnMut(usize), allowed: impl Fn(&str) -> bool) -> Result<(String, Vec<u8>)> {
        if !token(self.method) || self.headers.iter().any(|(k, v)| !token(k) || v.contains(['\r', '\n', '\0'])) {
            return Err(E_INVALIDARG.into());
        }
        let mut url = self.url.to_owned();
        let (mut method, mut body) = (self.method, self.body);
        let mut origin = None;
        unsafe {
            let agent = HSTRING::from(concat!("Smooth/", env!("CARGO_PKG_VERSION")));
            let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            for hop in 0..=8 {
                url.truncate(url.find('#').unwrap_or(url.len()));
                if !allowed(&url) || url.contains(['\0', '\r', '\n', '\\']) {
                    return Err(E_INVALIDARG.into());
                }
                let (host, port, path) = crack(&url)?;
                let here = (host.clone(), port);
                let external = origin.get_or_insert_with(|| here.clone()) != &here;
                if external && body.is_some() {
                    return Err(E_INVALIDARG.into());
                }
                let ms = self.remaining()?;
                WinHttpSetTimeouts(s.0, ms, ms, ms, if self.deadline.is_none() { 10000 } else { ms })?;
                let c = Handle::new(WinHttpConnect(s.0, &host, port, 0))?;
                let r = Handle::new(WinHttpOpenRequest(c.0, &HSTRING::from(method), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
                if self.deadline.is_some() {
                    WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&WINHTTP_DISABLE_REDIRECTS.to_ne_bytes()))?;
                }
                for &(k, v) in self.headers {
                    if external && !matches!(k.to_ascii_lowercase().as_str(), "user-agent" | "accept" | "accept-language") {
                        continue;
                    }
                    let header: Vec<_> = format!("{k}: {v}").encode_utf16().collect();
                    WinHttpAddRequestHeaders(r.0, &header, WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE)?;
                }
                let len = u32::try_from(body.map_or(0, <[u8]>::len)).map_err(|_| Error::from(E_BOUNDS))?;
                WinHttpSendRequest(r.0, None, body.map(|b| b.as_ptr().cast()), len, len, 0)?;
                WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
                let (mut code, mut n) = (0u32, 4u32);
                WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
                if self.deadline.is_some() && matches!(code, 301 | 302 | 303 | 307 | 308) && hop < 8 {
                    url = redirect(&r, &url)?;
                    if code == 303 || (matches!(code, 301 | 302) && method.eq_ignore_ascii_case("POST")) {
                        method = "GET";
                        body = None;
                    }
                    continue;
                }
                if !(200..300).contains(&code) || (self.deadline.is_none() && code != 200) {
                    return Err(Error::new(status(code), format!("HTTP {code}")));
                }
                let mut out = vec![];
                if let Some(limit) = limit {
                    let mut b = [0u8; 16384];
                    loop {
                        self.remaining()?;
                        let mut n = 0;
                        WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
                        if n == 0 || out.len() > limit {
                            break;
                        }
                        // The legacy streaming API reports the first chunk that
                        // exceeds its soft limit. New requests have a hard cap.
                        if self.deadline.is_some() && n as usize > limit - out.len() {
                            return Err(E_BOUNDS.into());
                        }
                        out.extend_from_slice(&b[..n as usize]);
                        so_far(out.len());
                    }
                }
                return Ok((url, out));
            }
        }
        Err(E_INVALIDARG.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_survives_winhttp_url_parsing() {
        let (host, port, path) = crack("https://example.invalid:8443/find?q=%E7%94%B2%20B&n=3").unwrap();
        assert_eq!(host.to_string(), "example.invalid");
        assert_eq!(port, 8443);
        assert_eq!(path.to_string(), "/find?q=%E7%94%B2%20B&n=3");
        assert!(crack("https://name:pass@example.invalid/").is_err());
    }
    #[test]
    fn local_validation() {
        assert_eq!(percent_encode("甲 +%"), "%E7%94%B2%20%2B%25");
        assert!(request("GET", "http://example.invalid/", &[], None, 0, 1).is_err());
        assert!(request("GET", "https://example.invalid/", &[("X", "\r\nInjected: 1")], None, 0, 1).is_err());
        assert!(missing(&Error::from(status(404))));
    }
}
