//! Downloading a page's pictures, and the app's updates (see `crate::update`), with Windows' own
//! HTTP client (WinHTTP). Nothing is sent but the request: no cookies from a browser, and not the
//! user's Windows sign-in.

use core::ffi::c_void;

/// The largest picture downloaded.
const MAX_BYTES: usize = 20 * 1024 * 1024;
/// How long each part of a download may take, and the whole of it.
const PART_MILLISECONDS: i32 = 15_000;
const WHOLE: std::time::Duration = std::time::Duration::from_secs(60);

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> *mut c_void;
    fn WinHttpSetTimeouts(
        handle: *mut c_void,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> i32;
    fn WinHttpConnect(
        session: *mut c_void,
        server: *const u16,
        port: u16,
        reserved: u32,
    ) -> *mut c_void;
    fn WinHttpOpenRequest(
        connection: *mut c_void,
        verb: *const u16,
        path: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> *mut c_void;
    fn WinHttpSetOption(
        handle: *mut c_void,
        option: u32,
        value: *const c_void,
        length: u32,
    ) -> i32;
    fn WinHttpSendRequest(
        request: *mut c_void,
        headers: *const u16,
        headers_length: u32,
        body: *const c_void,
        body_length: u32,
        total: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(request: *mut c_void, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        request: *mut c_void,
        level: u32,
        name: *const u16,
        buffer: *mut c_void,
        length: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpReadData(request: *mut c_void, buffer: *mut c_void, size: u32, read: *mut u32)
    -> i32;
    fn WinHttpCloseHandle(handle: *mut c_void) -> i32;
}

// From winhttp.h.
const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_OPTION_AUTOLOGON_POLICY: u32 = 77;
const WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH: u32 = 2;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

/// A WinHTTP handle, closed when it is done with.
struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self, String> {
        if handle.is_null() {
            Err(failure())
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from WinHTTP and is closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Why the last call failed, to follow "it is a link instead:".
fn failure() -> String {
    // WinHTTP's own errors, which the system has no text for.
    match std::io::Error::last_os_error().raw_os_error() {
        Some(12002) => "the server took too long".into(),
        Some(12007 | 12029) => "the server could not be reached".into(),
        Some(12175) => "the connection was not secure".into(),
        code => format!("it could not be downloaded (error {})", code.unwrap_or(0)),
    }
}

fn succeeded(result: i32) -> Result<(), String> {
    if result == 0 { Err(failure()) } else { Ok(()) }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The parts of a web address.
#[derive(Debug, PartialEq)]
struct Address<'a> {
    secure: bool,
    server: &'a str,
    port: u16,
    path: String,
}

impl<'a> Address<'a> {
    /// None for what is not a web address, or has a user name in it.
    fn parse(address: &'a str) -> Option<Self> {
        let (scheme, rest) = address.trim().split_once("://")?;
        let secure = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        let rest = rest.split('#').next().unwrap_or_default();
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (host, path) = rest.split_at(end);
        if host.contains('@') || host.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return None;
        }
        let (server, port) = match host.rsplit_once(':') {
            // Not the colons inside an IPv6 address.
            Some((server, port)) if !port.contains(']') => (server, port.parse().ok()?),
            _ => (host, if secure { 443 } else { 80 }),
        };
        if server.is_empty() {
            return None;
        }
        let path = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        Some(Self {
            secure,
            server,
            port,
            path: path.replace(' ', "%20"),
        })
    }
}

/// The bytes at a web address, or why there are none.
pub fn get(address: &str) -> Result<Vec<u8>, String> {
    let request = Request {
        address,
        agent: "Mozilla/5.0",
        headers: &[],
        max_bytes: MAX_BYTES as u64,
        whole: WHOLE,
    };
    let mut bytes = Vec::new();
    match fetch(&request, |part, _| {
        bytes.extend_from_slice(part);
        Ok(())
    }) {
        Ok(()) => Ok(bytes),
        Err(Failure::Status(401 | 403)) => Err("it needs a sign-in".into()),
        Err(Failure::Status(404 | 410)) => Err("it was not found".into()),
        Err(Failure::Status(status)) => Err(format!("the server answered {status}")),
        Err(Failure::Other(reason)) => Err(reason),
    }
}

/// What to ask a web server for.
pub struct Request<'a> {
    pub address: &'a str,
    /// Who is asking (the User-Agent header).
    pub agent: &'a str,
    /// More headers: name and value.
    pub headers: &'a [(&'a str, &'a str)],
    /// The most to read; more is a failure.
    pub max_bytes: u64,
    /// How long the whole of it may take.
    pub whole: std::time::Duration,
}

/// Why a request failed.
#[derive(Debug, PartialEq)]
pub enum Failure {
    /// The server answered with this status, not 200.
    Status(u32),
    /// Why, for the user: it follows "because" or a colon.
    Other(String),
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Self::Other(reason)
    }
}

impl From<&str> for Failure {
    fn from(reason: &str) -> Self {
        Self::Other(reason.into())
    }
}

/// Asks for `request` and hands what comes back to `receive`, part by part, with the length the
/// server gave for the whole, if it did. An error from `receive` stops it.
pub fn fetch(
    request: &Request,
    mut receive: impl FnMut(&[u8], Option<u64>) -> Result<(), String>,
) -> Result<(), Failure> {
    let address = Address::parse(request.address).ok_or("it is not a web address")?;
    let end = std::time::Instant::now() + request.whole;
    let max_bytes = request.max_bytes;
    let (agent, verb) = (wide(request.agent), wide("GET"));
    let headers: String = request
        .headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let headers = wide(&headers);
    let (server, path) = (wide(address.server), wide(&address.path));
    let null = std::ptr::null::<u16>;
    // SAFETY: the strings are null-terminated and outlive the calls; the rest may be null.
    let session = Handle::new(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        )
    })?;
    let part = PART_MILLISECONDS;
    // SAFETY: the handle is open.
    succeeded(unsafe { WinHttpSetTimeouts(session.0, part, part, part, part) })?;
    // SAFETY: as above.
    let connection =
        Handle::new(unsafe { WinHttpConnect(session.0, server.as_ptr(), address.port, 0) })?;
    // SAFETY: as above.
    let request = Handle::new(unsafe {
        WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            std::ptr::null(),
            if address.secure { WINHTTP_FLAG_SECURE } else { 0 },
        )
    })?;
    // Never signs in with the user's Windows account.
    let policy = WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH;
    // SAFETY: the option is a number, of the size given.
    succeeded(unsafe {
        WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_AUTOLOGON_POLICY,
            (&raw const policy).cast(),
            size_of::<u32>() as u32,
        )
    })?;
    // The headers' length leaves out the null at the end.
    let headers_length = (headers.len() - 1) as u32;
    let headers = if headers_length == 0 { null() } else { headers.as_ptr() };
    // SAFETY: the request is open, the headers are as long as the length given, and there is no
    // body.
    succeeded(unsafe {
        WinHttpSendRequest(request.0, headers, headers_length, std::ptr::null(), 0, 0, 0)
    })?;
    // SAFETY: the request was sent.
    succeeded(unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) })?;
    let (mut status, mut length) = (0_u32, size_of::<u32>() as u32);
    // SAFETY: the status is asked for as a number, and `length` is the size of one.
    succeeded(unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut length,
            std::ptr::null_mut(),
        )
    })?;
    if status != 200 {
        return Err(Failure::Status(status));
    }
    let (mut total, mut length) = (0_u32, size_of::<u32>() as u32);
    // SAFETY: as for the status. A response without a length fails, which leaves it unknown.
    let total = (unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut total).cast(),
            &mut length,
            std::ptr::null_mut(),
        )
    } != 0)
        .then_some(u64::from(total));
    let mut received = 0_u64;
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let mut read = 0;
        // SAFETY: the buffer is as large as the size given.
        succeeded(unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            )
        })?;
        if read == 0 {
            return Ok(());
        }
        received += u64::from(read);
        if received > max_bytes {
            return Err("it is too large".into());
        }
        receive(&buffer[..read as usize], total)?;
        if std::time::Instant::now() > end {
            return Err("the server took too long".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_taken_apart() {
        let parse = |address| Address::parse(address).map(|a| (a.secure, a.server.to_string(), a.port, a.path));
        assert_eq!(
            parse("HTTPS://x.com/a b?c=1#d"),
            Some((true, "x.com".into(), 443, "/a%20b?c=1".into()))
        );
        assert_eq!(parse("http://x:8080?a"), Some((false, "x".into(), 8080, "/?a".into())));
        assert_eq!(parse("http://[::1]/"), Some((false, "[::1]".into(), 80, "/".into())));
        for bad in ["file:///c:/x", "x.png", "https://", "https://u:p@x/", "https://x:y/"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
