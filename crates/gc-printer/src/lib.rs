//! A Klipper printer reached through Moonraker's HTTP interface: find it
//! on the network, read its state and limits, upload a file, start, pause
//! and stop a print.
//!
//! Moonraker on a home network speaks plain HTTP, so the few requests
//! needed are written straight onto a TCP connection; there is no TLS and
//! no HTTP library in between.

mod http;

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::time::Duration;

use serde_json::Value;

/// Moonraker's usual port, and the further ones a pad that serves several
/// printers uses.
pub const PORTS: [u16; 4] = [7125, 7126, 7127, 7128];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printer {
    pub host: String,
    pub port: u16,
    pub api_key: Option<String>,
}

/// What the printer is doing.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Status {
    /// Klipper's own state: "ready", "startup", "shutdown", "error", or
    /// "disconnected" when Moonraker runs but Klipper does not answer.
    pub klippy: String,
    pub klippy_message: String,
    /// "standby", "printing", "paused", "complete", "cancelled", "error".
    pub state: String,
    pub filename: String,
    pub message: String,
    /// 0..=1 of the file.
    pub progress: f32,
    pub print_seconds: f32,
    pub layer: Option<(u32, u32)>,
    /// Temperature now and the one asked for.
    pub nozzle: (f32, f32),
    pub bed: (f32, f32),
}

impl Status {
    pub fn is_ready(&self) -> bool {
        self.klippy == "ready"
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.state.as_str(), "printing" | "paused")
    }
}

/// What the printer can reach and stand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub nozzle_max: f32,
    pub bed_max: f32,
    pub nozzle_diameter: f32,
    pub min_extrude_temp: f32,
}

/// A Moonraker found on the network.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// `ip:port`.
    pub address: String,
    pub hostname: String,
    /// Klipper's state there; a pad lists ports that have no printer
    /// attached as "disconnected".
    pub klippy: String,
}

fn number(v: &Value) -> f32 {
    v.as_f64().unwrap_or(0.0) as f32
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Printer {
    /// From what a person types: `192.168.1.107`, `192.168.1.107:7127`,
    /// `http://pad.local:7125/`.
    pub fn parse(address: &str) -> Result<Printer, String> {
        let mut rest = address.trim();
        if let Some(r) = rest.strip_prefix("https://") {
            let _ = r;
            return Err("Only plain http:// addresses work (Moonraker on the home network)".into());
        }
        rest = rest.strip_prefix("http://").unwrap_or(rest);
        rest = rest.split('/').next().unwrap_or("");
        if rest.is_empty() {
            return Err("Fill in the printer's address, like 192.168.1.50".into());
        }
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (
                host,
                port.parse::<u16>()
                    .map_err(|_| format!("\"{port}\" is not a port number"))?,
            ),
            None => (rest, PORTS[0]),
        };
        if host.is_empty() || host.contains(char::is_whitespace) {
            return Err(format!("\"{address}\" is not an address"));
        }
        Ok(Printer {
            host: host.to_string(),
            port,
            api_key: None,
        })
    }

    pub fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        http::request(self, "GET", path, None, &[], Duration::from_secs(6))
    }

    fn post(&self, path: &str) -> Result<Value, String> {
        http::request(self, "POST", path, None, &[], Duration::from_secs(15))
    }

    pub fn status(&self) -> Result<Status, String> {
        let info = self.get("/printer/info").or_else(|e| {
            // A Moonraker without Klipper answers 404 here but is alive.
            let server = self.get("/server/info").map_err(|_| e)?;
            Ok::<Value, String>(serde_json::json!({
                "state": server["klippy_state"],
                "state_message": "Klipper is not running on this port",
            }))
        })?;
        let mut status = Status {
            klippy: text(&info["state"]),
            klippy_message: text(&info["state_message"]),
            ..Default::default()
        };
        if !status.is_ready() {
            return Ok(status);
        }
        let all = self.get(
            "/printer/objects/query?print_stats&virtual_sdcard&display_status&extruder&heater_bed",
        )?;
        let s = &all["status"];
        let stats = &s["print_stats"];
        status.state = text(&stats["state"]);
        status.filename = text(&stats["filename"]);
        status.message = text(&stats["message"]);
        status.print_seconds = number(&stats["print_duration"]);
        let (now, total) = (
            &stats["info"]["current_layer"],
            &stats["info"]["total_layer"],
        );
        if let (Some(now), Some(total)) = (now.as_u64(), total.as_u64()) {
            status.layer = Some((now as u32, total as u32));
        }
        status.progress = number(&s["virtual_sdcard"]["progress"])
            .max(number(&s["display_status"]["progress"]))
            .clamp(0.0, 1.0);
        status.nozzle = (
            number(&s["extruder"]["temperature"]),
            number(&s["extruder"]["target"]),
        );
        status.bed = (
            number(&s["heater_bed"]["temperature"]),
            number(&s["heater_bed"]["target"]),
        );
        Ok(status)
    }

    pub fn limits(&self) -> Result<Limits, String> {
        let all = self.get("/printer/objects/query?toolhead&configfile=settings")?;
        let s = &all["status"];
        let axis = |name: &str| -> Result<[f32; 3], String> {
            let list = s["toolhead"][name]
                .as_array()
                .filter(|a| a.len() >= 3)
                .ok_or("The printer did not say how far its axes reach")?;
            Ok([number(&list[0]), number(&list[1]), number(&list[2])])
        };
        let settings = &s["configfile"]["settings"];
        let or = |v: &Value, fallback: f32| v.as_f64().map_or(fallback, |f| f as f32);
        Ok(Limits {
            min: axis("axis_minimum")?,
            max: axis("axis_maximum")?,
            nozzle_max: or(&settings["extruder"]["max_temp"], 300.0),
            bed_max: or(&settings["heater_bed"]["max_temp"], 120.0),
            nozzle_diameter: or(&settings["extruder"]["nozzle_diameter"], 0.4),
            min_extrude_temp: or(&settings["extruder"]["min_extrude_temp"], 170.0),
        })
    }

    /// Put a G-code file on the printer and, with `start`, print it.
    /// Returns the name it has there.
    pub fn upload(&self, name: &str, data: &[u8], start: bool) -> Result<String, String> {
        let boundary = "----gcode-cad-7f3a9c1e5b2d4f60";
        let clean: String = name
            .chars()
            .map(|c| if c == '"' || c == '\\' || c.is_control() { '_' } else { c })
            .collect();
        let mut body = Vec::with_capacity(data.len() + 512);
        let field = |name: &str, value: &str| {
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
        };
        body.extend_from_slice(field("root", "gcodes").as_bytes());
        if start {
            body.extend_from_slice(field("print", "true").as_bytes());
        }
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{clean}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(data);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let result = http::request(
            self,
            "POST",
            "/server/files/upload",
            Some(&format!("multipart/form-data; boundary={boundary}")),
            &body,
            Duration::from_secs(120),
        )?;
        let stored = text(&result["item"]["path"]);
        Ok(if stored.is_empty() { clean } else { stored })
    }

    pub fn start(&self, filename: &str) -> Result<(), String> {
        self.post(&format!("/printer/print/start?filename={}", encode(filename)))
            .map(drop)
    }

    pub fn pause(&self) -> Result<(), String> {
        self.post("/printer/print/pause").map(drop)
    }

    pub fn resume(&self) -> Result<(), String> {
        self.post("/printer/print/resume").map(drop)
    }

    pub fn cancel(&self) -> Result<(), String> {
        self.post("/printer/print/cancel").map(drop)
    }

    /// Stops everything at once: heaters and motors off. Klipper needs a
    /// restart afterwards.
    pub fn emergency_stop(&self) -> Result<(), String> {
        self.post("/printer/emergency_stop").map(drop)
    }
}

/// This computer's address on the home network, if it has one.
fn local_address() -> Option<Ipv4Addr> {
    // Nothing is sent: connecting a UDP socket only picks the route.
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

/// Look for Moonraker on every address of this computer's network.
/// Printers that are ready come first.
pub fn find() -> Vec<Found> {
    let Some(me) = local_address() else {
        return Vec::new();
    };
    let [a, b, c, _] = me.octets();
    let mut threads = Vec::new();
    for last in 1..=254u8 {
        threads.push(std::thread::spawn(move || {
            let ip = Ipv4Addr::new(a, b, c, last);
            let mut found = Vec::new();
            for port in PORTS {
                let address = SocketAddr::new(IpAddr::V4(ip), port);
                if TcpStream::connect_timeout(&address, Duration::from_millis(700)).is_err() {
                    // Nothing on the first port: not a Moonraker host.
                    if port == PORTS[0] {
                        break;
                    }
                    continue;
                }
                let printer = Printer {
                    host: ip.to_string(),
                    port,
                    api_key: None,
                };
                let Ok(server) = printer.get("/server/info") else {
                    continue;
                };
                if server["klippy_state"].is_null() {
                    continue;
                }
                let hostname = printer
                    .get("/printer/info")
                    .map(|i| text(&i["hostname"]))
                    .unwrap_or_default();
                found.push(Found {
                    address: printer.address(),
                    hostname,
                    klippy: text(&server["klippy_state"]),
                });
            }
            found
        }));
    }
    let mut all: Vec<Found> = threads
        .into_iter()
        .flat_map(|t| t.join().unwrap_or_default())
        .collect();
    all.sort_by_key(|f| (f.klippy != "ready", f.address.clone()));
    all
}

/// What the G-code asks of the printer, for the check before sending.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Demands {
    /// Box of everything extruded.
    pub bounds: Option<([f32; 3], [f32; 3])>,
    pub nozzle_temp: f32,
    pub bed_temp: f32,
}

/// The highest nozzle and bed temperatures a G-code file sets.
pub fn temperatures(gcode: &[u8]) -> (f32, f32) {
    let (mut nozzle, mut bed) = (0.0f32, 0.0f32);
    for line in gcode.split(|b| *b == b'\n') {
        let line = match line.iter().position(|b| *b == b';') {
            Some(i) => &line[..i],
            None => line,
        };
        let Ok(line) = std::str::from_utf8(line) else {
            continue;
        };
        let mut words = line.split_whitespace();
        let Some(command) = words.next() else {
            continue;
        };
        let target = match command.to_ascii_uppercase().as_str() {
            "M104" | "M109" => &mut nozzle,
            "M140" | "M190" => &mut bed,
            _ => continue,
        };
        for word in words {
            let value = word
                .strip_prefix(['S', 's', 'R', 'r'])
                .and_then(|v| v.parse::<f32>().ok());
            if let Some(v) = value {
                *target = target.max(v);
            }
        }
    }
    (nozzle, bed)
}

/// Reasons not to send this print to this printer. Empty when it is fine.
pub fn problems(demands: &Demands, limits: &Limits) -> Vec<String> {
    let mut out = Vec::new();
    match demands.bounds {
        None => out.push("The file prints nothing.".to_string()),
        Some((lo, hi)) => {
            let names = ["left-right (X)", "front-back (Y)"];
            for k in 0..2 {
                if lo[k] < limits.min[k] - 0.01 || hi[k] > limits.max[k] + 0.01 {
                    out.push(format!(
                        "The print reaches {:.1} to {:.1} mm {}, but the printer only goes from {:.0} to {:.0}.",
                        lo[k], hi[k], names[k], limits.min[k], limits.max[k]
                    ));
                }
            }
            if hi[2] > limits.max[2] + 0.01 {
                out.push(format!(
                    "The print is {:.1} mm high, but the printer only goes up to {:.0}.",
                    hi[2], limits.max[2]
                ));
            }
        }
    }
    if demands.nozzle_temp > limits.nozzle_max {
        out.push(format!(
            "The file heats the nozzle to {:.0} °C; the printer's limit is {:.0}.",
            demands.nozzle_temp, limits.nozzle_max
        ));
    }
    if demands.nozzle_temp > 0.0 && demands.nozzle_temp < limits.min_extrude_temp {
        out.push(format!(
            "The file heats the nozzle to only {:.0} °C; the printer refuses to extrude below {:.0}.",
            demands.nozzle_temp, limits.min_extrude_temp
        ));
    }
    if demands.nozzle_temp == 0.0 {
        out.push("The file never heats the nozzle.".to_string());
    }
    if demands.bed_temp > limits.bed_max {
        out.push(format!(
            "The file heats the bed to {:.0} °C; the printer's limit is {:.0}.",
            demands.bed_temp, limits.bed_max
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A stand-in Moonraker: answers each request with what `answer`
    /// returns for its first line and body, and hands the requests back.
    fn mock(
        requests: usize,
        answer: fn(&str) -> (u16, &'static str),
    ) -> (Printer, std::thread::JoinHandle<Vec<(String, Vec<u8>)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..requests {
                let (mut stream, _) = listener.accept().unwrap();
                let mut data = Vec::new();
                let mut buffer = [0u8; 4096];
                let (head_end, length) = loop {
                    let n = stream.read(&mut buffer).unwrap();
                    data.extend_from_slice(&buffer[..n]);
                    if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&data[..i]).to_lowercase();
                        let length = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .map_or(0, |v| v.trim().parse::<usize>().unwrap());
                        break (i + 4, length);
                    }
                };
                while data.len() < head_end + length {
                    let n = stream.read(&mut buffer).unwrap();
                    data.extend_from_slice(&buffer[..n]);
                }
                let head = String::from_utf8_lossy(&data[..head_end]).into_owned();
                let first = head.lines().next().unwrap().to_string();
                let (code, body) = answer(&first);
                write!(
                    stream,
                    "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                seen.push((head, data[head_end..].to_vec()));
            }
            seen
        });
        (
            Printer {
                host: "127.0.0.1".into(),
                port,
                api_key: Some("secret".into()),
            },
            handle,
        )
    }

    #[test]
    fn addresses_as_people_type_them() {
        let p = Printer::parse(" 192.168.1.107 ").unwrap();
        assert_eq!((p.host.as_str(), p.port), ("192.168.1.107", 7125));
        let p = Printer::parse("http://pad.local:7127/").unwrap();
        assert_eq!((p.host.as_str(), p.port), ("pad.local", 7127));
        assert!(Printer::parse("").is_err());
        assert!(Printer::parse("1.2.3.4:abc").is_err());
        assert!(Printer::parse("https://1.2.3.4").is_err());
    }

    #[test]
    fn status_of_a_printing_printer() {
        let (printer, server) = mock(2, |first| {
            if first.contains("/printer/info") {
                (200, r#"{"result":{"state":"ready","state_message":"Printer is ready","hostname":"pad"}}"#)
            } else {
                (200, r#"{"result":{"status":{
                    "print_stats":{"state":"printing","filename":"a b.gcode","print_duration":90.5,"message":"","info":{"current_layer":3,"total_layer":50}},
                    "virtual_sdcard":{"progress":0.25},
                    "display_status":{"progress":0.2},
                    "extruder":{"temperature":209.6,"target":210.0},
                    "heater_bed":{"temperature":59.9,"target":60.0}}}}"#)
            }
        });
        let status = printer.status().unwrap();
        assert!(status.is_ready() && status.is_busy());
        assert_eq!(status.filename, "a b.gcode");
        assert_eq!(status.progress, 0.25);
        assert_eq!(status.layer, Some((3, 50)));
        assert_eq!(status.nozzle, (209.6, 210.0));
        assert_eq!(status.bed.1, 60.0);
        let seen = server.join().unwrap();
        assert!(seen[0].0.to_lowercase().contains("x-api-key: secret"));
    }

    #[test]
    fn a_port_without_klipper_is_reported_not_failed() {
        let (printer, server) = mock(2, |first| {
            if first.contains("/printer/info") {
                (404, r#"{"error":{"code":404,"message":"Not Found"}}"#)
            } else {
                (200, r#"{"result":{"klippy_connected":false,"klippy_state":"disconnected"}}"#)
            }
        });
        let status = printer.status().unwrap();
        assert_eq!(status.klippy, "disconnected");
        assert!(!status.is_ready());
        server.join().unwrap();
    }

    #[test]
    fn upload_sends_the_file_whole_and_asks_to_print() {
        let (printer, server) = mock(1, |_| {
            (201, r#"{"result":{"item":{"path":"part.gcode","root":"gcodes"},"print_started":true}}"#)
        });
        let gcode = b"G28\nG1 X10 Y10 E1\n; \xff binary too\r\n".to_vec();
        assert_eq!(printer.upload("part.gcode", &gcode, true).unwrap(), "part.gcode");
        let seen = server.join().unwrap();
        let (head, body) = &seen[0];
        assert!(head.starts_with("POST /server/files/upload HTTP/1.1"));
        assert!(head.contains("multipart/form-data; boundary="));
        let find = |needle: &[u8]| body.windows(needle.len()).any(|w| w == needle);
        assert!(find(&gcode));
        assert!(find(b"name=\"print\"\r\n\r\ntrue"));
        assert!(find(b"filename=\"part.gcode\""));
        assert!(find(b"name=\"root\"\r\n\r\ngcodes"));
    }

    #[test]
    fn the_printers_own_error_message_comes_through() {
        let (printer, server) = mock(1, |_| {
            (400, r#"{"error":{"code":400,"message":"Printer is busy, cannot start"}}"#)
        });
        let error = printer.start("a b.gcode").unwrap_err();
        assert!(error.contains("Printer is busy"), "{error}");
        let seen = server.join().unwrap();
        assert!(seen[0].0.contains("filename=a%20b.gcode"));
    }

    #[test]
    fn nobody_listening_is_an_error_with_the_address() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let printer = Printer {
            host: "127.0.0.1".into(),
            port,
            api_key: None,
        };
        let error = printer.status().unwrap_err();
        assert!(error.contains("127.0.0.1"), "{error}");
    }

    #[test]
    fn temperatures_are_read_from_the_gcode() {
        let gcode = b"M140 S60 ; bed\nM104 S150\nM190 S65\nm109 s215 ; wait\nG1 X5 S999\n; M104 S300\nM104 S0\n";
        assert_eq!(temperatures(gcode), (215.0, 65.0));
        assert_eq!(temperatures(b"G28\n"), (0.0, 0.0));
    }

    #[test]
    fn the_check_before_sending() {
        let limits = Limits {
            min: [-5.0, -2.0, -10.0],
            max: [220.0, 220.0, 280.0],
            nozzle_max: 315.0,
            bed_max: 130.0,
            nozzle_diameter: 0.4,
            min_extrude_temp: 170.0,
        };
        let fine = Demands {
            bounds: Some(([80.0, 90.0, 0.2], [140.0, 130.0, 36.0])),
            nozzle_temp: 210.0,
            bed_temp: 60.0,
        };
        assert!(problems(&fine, &limits).is_empty());
        let wide = Demands {
            bounds: Some(([80.0, 90.0, 0.2], [240.0, 130.0, 300.0])),
            nozzle_temp: 330.0,
            bed_temp: 140.0,
        };
        assert_eq!(problems(&wide, &limits).len(), 4);
        let cold = Demands {
            nozzle_temp: 0.0,
            ..fine
        };
        assert_eq!(problems(&cold, &limits).len(), 1);
        let nothing = Demands {
            bounds: None,
            ..fine
        };
        assert_eq!(problems(&nothing, &limits).len(), 1);
    }
}
