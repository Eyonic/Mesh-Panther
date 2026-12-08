//! One HTTP/1.1 request over a fresh TCP connection, answer read to the
//! end and parsed as Moonraker's JSON.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use serde_json::Value;

use crate::Printer;

/// Send a request and return the `result` of Moonraker's answer.
pub fn request(
    printer: &Printer,
    method: &str,
    path: &str,
    content_type: Option<&str>,
    body: &[u8],
    timeout: Duration,
) -> Result<Value, String> {
    let address = printer.address();
    let unreachable = |e: &dyn std::fmt::Display| format!("No answer from the printer at {address}: {e}");
    let target = (printer.host.as_str(), printer.port)
        .to_socket_addrs()
        .map_err(|e| unreachable(&e))?
        .next()
        .ok_or_else(|| unreachable(&"the name is not known"))?;
    let mut stream = TcpStream::connect_timeout(&target, Duration::from_secs(4).min(timeout))
        .map_err(|e| unreachable(&e))?;
    stream.set_read_timeout(Some(timeout)).ok();
    stream.set_write_timeout(Some(timeout)).ok();

    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nAccept: application/json\r\nUser-Agent: gcode-cad\r\nContent-Length: {}\r\n",
        body.len()
    );
    if let Some(kind) = content_type {
        head.push_str(&format!("Content-Type: {kind}\r\n"));
    }
    if let Some(key) = &printer.api_key {
        head.push_str(&format!("X-Api-Key: {key}\r\n"));
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body))
        .and_then(|()| stream.flush())
        .map_err(|e| unreachable(&e))?;

    let mut answer = Vec::new();
    // A printer that closes the line early has still said what it had to.
    if let Err(e) = stream.read_to_end(&mut answer) {
        if answer.is_empty() {
            return Err(unreachable(&e));
        }
    }
    let split = answer
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| format!("The printer at {address} gave an answer that is not HTTP"))?;
    let head = String::from_utf8_lossy(&answer[..split]).into_owned();
    let mut payload = answer[split + 4..].to_vec();
    let code: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| format!("The printer at {address} gave an answer that is not HTTP"))?;
    let lower = head.to_lowercase();
    if lower.contains("transfer-encoding: chunked") {
        payload = unchunk(&payload);
    }
    let json: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
    if !(200..300).contains(&code) {
        let message = json["error"]["message"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("error {code}"));
        return Err(match code {
            401 | 403 => format!("The printer at {address} wants an API key: {message}"),
            _ => format!("The printer said: {message}"),
        });
    }
    Ok(json["result"].clone())
}

/// Join the pieces of a chunked body.
fn unchunk(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = data;
    loop {
        let Some(line_end) = rest.windows(2).position(|w| w == b"\r\n") else {
            return out;
        };
        let size_text = String::from_utf8_lossy(&rest[..line_end]);
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_text, 16) else {
            return out;
        };
        let start = line_end + 2;
        if size == 0 || rest.len() < start + size {
            out.extend_from_slice(&rest[start.min(rest.len())..rest.len().min(start + size)]);
            return out;
        }
        out.extend_from_slice(&rest[start..start + size]);
        rest = &rest[(start + size + 2).min(rest.len())..];
    }
}

#[cfg(test)]
mod tests {
    use super::unchunk;

    #[test]
    fn chunks_are_joined() {
        assert_eq!(unchunk(b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n"), b"Wikipedia");
        assert_eq!(unchunk(b"3;x=y\r\nabc\r\n0\r\n\r\n"), b"abc");
        assert_eq!(unchunk(b"garbage"), b"");
    }
}
