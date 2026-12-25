use std::io::{Cursor, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use fusion_ocr_core::{FeatureReadyState, ImageBuffer, OcrError, PixelFormat, Result};
use image::imageops::{resize, FilterType};
use image::{ImageFormat, RgbImage};
use serde_json::{json, Value};

/// What to read from an image. PaddleOCR-VL is trained on exactly these prompts, for one page
/// element at a time; free-form instructions make it noticeably worse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VlmTask {
    Text,
    /// Answers in LaTeX.
    Formula,
    Table,
}

impl VlmTask {
    pub fn prompt(self) -> &'static str {
        match self {
            VlmTask::Text => "OCR:",
            VlmTask::Formula => "Formula Recognition:",
            VlmTask::Table => "Table Recognition:",
        }
    }
}

/// Height of one text line in the pictures sent to the model. Reading time grows with the area, and
/// larger lines are not read any better.
const LINE_HEIGHT: u32 = 48;

fn to_rgb(image: &ImageBuffer) -> Result<RgbImage> {
    let bpp = image.format.bytes_per_pixel();
    let mut rgb = Vec::with_capacity(image.width as usize * image.height as usize * 3);
    for y in 0..image.height {
        for px in image.row(y).chunks_exact(bpp).take(image.width as usize) {
            rgb.extend(match image.format {
                PixelFormat::Gray8 => [px[0]; 3],
                PixelFormat::Rgb8 | PixelFormat::Rgba8 => [px[0], px[1], px[2]],
                PixelFormat::Bgra8 => [px[2], px[1], px[0]],
            });
        }
    }
    RgbImage::from_raw(image.width, image.height, rgb)
        .ok_or_else(|| OcrError::ImageNotSupported("failed to build RGB image for PNG".into()))
}

fn png(img: &RgbImage) -> Result<Vec<u8>> {
    let mut cursor = Cursor::new(Vec::new());
    img.write_to(&mut cursor, ImageFormat::Png)
        .map_err(|e| OcrError::ImageNotSupported(format!("PNG encode failed: {e}")))?;
    Ok(cursor.into_inner())
}

/// Encode any `ImageBuffer` into standard PNG bytes (`image/png`) for VLM vision requests.
pub fn encode_png(image: &ImageBuffer) -> Result<Vec<u8>> {
    png(&to_rgb(image)?)
}

/// Put text lines below each other in one picture, each on a strip of its own background colour.
fn stack_lines(lines: &[&ImageBuffer]) -> Result<RgbImage> {
    let mut scaled = Vec::with_capacity(lines.len());
    for line in lines {
        let img = to_rgb(line)?;
        let k = (LINE_HEIGHT as f32 / img.height() as f32).min(1.5);
        let size = |n: u32| ((n as f32 * k).round() as u32).max(1);
        scaled.push(resize(
            &img,
            size(img.width()),
            size(img.height()),
            FilterType::Triangle,
        ));
    }
    let gap = LINE_HEIGHT / 4;
    let width = scaled.iter().map(RgbImage::width).max().unwrap_or(1);
    let height = scaled.iter().map(|l| l.height() + gap).sum::<u32>().max(1);
    let mut page = RgbImage::new(width, height);
    let mut top = 0;
    for line in &scaled {
        let paper = background(line);
        for y in top..top + line.height() + gap {
            for x in 0..width {
                let inside = y - top < line.height() && x < line.width();
                page.put_pixel(
                    x,
                    y,
                    if inside {
                        *line.get_pixel(x, y - top)
                    } else {
                        paper
                    },
                );
            }
        }
        top += line.height() + gap;
    }
    Ok(page)
}

/// How long to wait for a connection. Windows takes two seconds to report a closed port on the
/// computer itself, where a server that is running accepts at once.
fn connect_limit(addr: &SocketAddr) -> Duration {
    Duration::from_millis(if addr.ip().is_loopback() { 200 } else { 2000 })
}

/// The colour in the middle of the brightness range of the border, which is rarely ink.
fn background(line: &RgbImage) -> image::Rgb<u8> {
    let (w, h) = line.dimensions();
    let mut edge: Vec<_> = (0..w)
        .flat_map(|x| [*line.get_pixel(x, 0), *line.get_pixel(x, h - 1)])
        .collect();
    edge.sort_by_key(|p| p.0.iter().map(|&v| v as u32).sum::<u32>());
    edge[edge.len() / 2]
}

/// Zero-runtime HTTP/1.1 client for the out-of-process `PaddleOCR-VL-1.8` (0.9B) VLM sidecar.
#[derive(Debug, Clone)]
pub struct PaddleOcrVlClient {
    endpoint: String,
    model_name: String,
    timeout: Duration,
}

impl PaddleOcrVlClient {
    /// `endpoint` is the address of the server; the full address of its API is accepted as well.
    pub fn new(endpoint: impl Into<String>) -> Self {
        let endpoint: String = endpoint.into();
        let mut base = endpoint.trim_end_matches('/');
        for part in ["/chat/completions", "/v1"] {
            base = base
                .strip_suffix(part)
                .unwrap_or(base)
                .trim_end_matches('/');
        }
        Self {
            endpoint: base.to_string(),
            model_name: "paddleocr-vl-1.8".into(),
            timeout: Duration::from_secs(120),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Check sidecar `/health` endpoint and map to `FeatureReadyState`.
    pub fn ready_state(&self) -> FeatureReadyState {
        let quick = self
            .clone()
            .with_timeout(self.timeout.min(Duration::from_secs(2)));
        match quick.http_request("GET", "/health", None) {
            Ok((status, _)) if (200..300).contains(&status) => FeatureReadyState::Ready,
            _ => FeatureReadyState::NotReady,
        }
    }

    /// Read one page element: a line, paragraph, formula or table.
    pub fn read(&self, image: &ImageBuffer, task: VlmTask) -> Result<String> {
        self.ask(&encode_png(image)?, task, 1024)
    }

    /// Read several text lines from one picture, which takes little longer than reading a single
    /// one. The answer has one text per line.
    pub fn read_lines(&self, lines: &[&ImageBuffer]) -> Result<Vec<String>> {
        let tokens = |n: usize| 100 * n;
        let answer = self.ask(
            &png(&stack_lines(lines)?)?,
            VlmTask::Text,
            tokens(lines.len()),
        )?;
        let texts: Vec<String> = answer
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        if texts.len() == lines.len() {
            return Ok(texts);
        }
        // It joined or broke lines, so which text belongs to which line is unclear.
        lines
            .iter()
            .map(|l| {
                let one = self.ask(&png(&stack_lines(&[l])?)?, VlmTask::Text, tokens(1))?;
                Ok(one.split_whitespace().collect::<Vec<_>>().join(" "))
            })
            .collect()
    }

    fn ask(&self, png: &[u8], task: VlmTask, max_tokens: usize) -> Result<String> {
        let data_url = format!("data:image/png;base64,{}", base64_encode(png));
        let body = json!({
            "model": self.model_name,
            "temperature": 0.0,
            "max_tokens": max_tokens,
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "image_url", "image_url": { "url": data_url } },
                    { "type": "text", "text": task.prompt() }
                ]
            }]
        });
        let (status, answer) =
            self.http_request("POST", "/v1/chat/completions", Some(&body.to_string()))?;
        if !(200..300).contains(&status) {
            return Err(OcrError::SidecarUnavailable(format!(
                "sidecar returned HTTP {status}"
            )));
        }
        let text = completion_text(&answer)?;
        Ok(match task {
            VlmTask::Formula => strip_math_delimiters(&text).to_string(),
            _ => symbols_as_text(&text),
        })
    }

    fn parse_host_port(&self) -> Result<(String, String)> {
        let stripped = self.endpoint.strip_prefix("http://").ok_or_else(|| {
            OcrError::SidecarUnavailable("only http:// sidecar endpoints supported".into())
        })?;
        let (host_port, _path) = stripped.split_once('/').unwrap_or((stripped, ""));
        let base_path = stripped
            .find('/')
            .map(|idx| stripped[idx..].to_string())
            .unwrap_or_default();
        Ok((host_port.to_string(), base_path))
    }

    fn http_request(&self, method: &str, path: &str, body: Option<&str>) -> Result<(u16, String)> {
        let (host_port, base_path) = self.parse_host_port()?;
        let addr = host_port
            .to_socket_addrs()
            .map_err(|e| OcrError::SidecarUnavailable(format!("resolve {host_port}: {e}")))?
            .next()
            .ok_or_else(|| OcrError::SidecarUnavailable(format!("no address for {host_port}")))?;

        let mut stream = TcpStream::connect_timeout(&addr, connect_limit(&addr))
            .map_err(|e| OcrError::SidecarUnavailable(format!("connect {host_port}: {e}")))?;
        stream.set_read_timeout(Some(self.timeout))?;
        stream.set_write_timeout(Some(self.timeout))?;

        let full_path = format!("{base_path}{path}");
        let mut req =
            format!("{method} {full_path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n");
        if let Some(b) = body {
            req.push_str("Content-Type: application/json\r\n");
            req.push_str(&format!("Content-Length: {}\r\n\r\n{b}", b.len()));
        } else {
            req.push_str("\r\n");
        }
        stream.write_all(req.as_bytes())?;

        let mut raw = String::new();
        stream.read_to_string(&mut raw)?;
        parse_http_response(&raw)
    }
}

fn parse_http_response(raw: &str) -> Result<(u16, String)> {
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .or_else(|| raw.split_once("\n\n"))
        .ok_or_else(|| OcrError::SidecarUnavailable("malformed HTTP response".into()))?;
    let status_line = head.lines().next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Ok((status, body.to_string()))
}

fn completion_text(raw_json: &str) -> Result<String> {
    let v: Value = serde_json::from_str(raw_json)
        .map_err(|e| OcrError::SidecarUnavailable(format!("invalid JSON from sidecar: {e}")))?;
    v.pointer("/choices/0/message/content")
        .and_then(|c| c.as_str())
        .map(|c| c.trim().to_string())
        .ok_or_else(|| OcrError::SidecarUnavailable("missing choices[0].message.content".into()))
}

/// Signs the model writes in LaTeX even in running text.
const SIGNS: [(&str, &str); 16] = [
    (r"\Rightarrow", "⇒"),
    (r"\rightarrow", "→"),
    (r"\to", "→"),
    (r"\Leftrightarrow", "⇔"),
    (r"\leftrightarrow", "↔"),
    (r"\Leftarrow", "⇐"),
    (r"\leftarrow", "←"),
    (r"\uparrow", "↑"),
    (r"\downarrow", "↓"),
    (r"^{\circ}", "°"),
    (r"\times", "×"),
    (r"\pm", "±"),
    (r"\geq", "≥"),
    (r"\leq", "≤"),
    (r"\approx", "≈"),
    (r"\%", "%"),
];

/// Replace inline LaTeX that only stands for signs by the signs. Real formulas stay as they are.
fn symbols_as_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, tail)) = rest.split_once(r"\(") {
        let Some((inner, after)) = tail.split_once(r"\)") else {
            break;
        };
        let plain = SIGNS
            .iter()
            .fold(inner.trim().to_string(), |t, (tex, sign)| {
                t.replace(tex, sign)
            });
        out.push_str(before);
        if plain.contains(['\\', '^', '_', '{']) {
            out.push_str(&format!(r"\({inner}\)"));
        } else {
            out.push_str(&plain);
        }
        rest = after;
    }
    out + rest
}

fn strip_math_delimiters(s: &str) -> &str {
    let s = s.trim();
    for (open, close) in [(r"\[", r"\]"), (r"\(", r"\)"), ("$$", "$$"), ("$", "$")] {
        if let Some(inner) = s.strip_prefix(open).and_then(|r| r.strip_suffix(close)) {
            return inner.trim();
        }
    }
    s
}

/// Standard RFC 4648 base64 encoder (zero dependencies).
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn signs_in_running_text_are_not_latex() {
        assert_eq!(symbols_as_text(r"\(\rightarrow\) Prozesse"), "→ Prozesse");
        assert_eq!(
            symbols_as_text(r"bei \( 20^{\circ} \) C \(\geq\) 3"),
            "bei 20° C ≥ 3"
        );
        assert_eq!(
            symbols_as_text(r"mit \(x^2\) und \(a"),
            r"mit \(x^2\) und \(a"
        );
        assert_eq!(symbols_as_text("ohne alles"), "ohne alles");
    }

    #[test]
    fn accepts_the_address_of_the_server_or_of_its_api() {
        for tail in ["", "/", "/v1", "/v1/chat/completions"] {
            let c = PaddleOcrVlClient::new(format!("http://127.0.0.1:8088{tail}"));
            assert_eq!(c.endpoint(), "http://127.0.0.1:8088");
        }
    }

    #[test]
    fn an_absent_local_server_is_noticed_quickly() {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let start = std::time::Instant::now();
        let client = PaddleOcrVlClient::new(format!("http://127.0.0.1:{port}"));
        assert_eq!(client.ready_state(), FeatureReadyState::NotReady);
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn encode_png_emits_valid_signature() {
        let img = ImageBuffer::new(8, 8, PixelFormat::Gray8, vec![200u8; 64]).unwrap();
        let png = encode_png(&img).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn mock_sidecar_health_and_png_completion() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 512];
                let _ = s.read(&mut buf);
                let resp = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
                let _ = s.write_all(resp.as_bytes());
            }
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 8192];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                assert!(req.contains("data:image/png;base64,"));
                assert!(req.contains("Formula Recognition:") && !req.contains("system"));
                let body = r#"{"choices":[{"message":{"content":"\\[E=mc^2\\]"}}]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });

        let client = PaddleOcrVlClient::new(format!("http://{addr}"));
        assert_eq!(client.ready_state(), FeatureReadyState::Ready);

        let img = ImageBuffer::new(10, 10, PixelFormat::Gray8, vec![255; 100]).unwrap();
        assert_eq!(client.read(&img, VlmTask::Formula).unwrap(), "E=mc^2");

        handle.join().unwrap();
    }
}
