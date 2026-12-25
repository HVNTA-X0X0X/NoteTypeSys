use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Error enum mirroring RTTI exceptions & return codes observed in `Windows.Media.Ocr.dll`
/// (`0x18000b894`, `0x1800104a8`, `0x18009a32a`) and `Microsoft.Windows.AI.Imaging.dll`.
#[derive(Debug, Error)]
pub enum OcrError {
    #[error("OCR recognition canceled")]
    Canceled,
    #[error("another recognize operation is already running on this engine instance")]
    AlreadyRunning,
    #[error("image format not supported: {0}")]
    ImageNotSupported(String),
    #[error("image size not supported: {0}")]
    ImageSizeNotSupported(String),
    #[error("model resource corrupted: {0}")]
    ResourceCorrupted(String),
    #[error("model resource not found: {0}")]
    ResourceNotFound(String),
    #[error("feature not ready: {0}")]
    NotReady(String),
    #[error("VLM sidecar unavailable: {0}")]
    SidecarUnavailable(String),
    #[error("invalid operation: {0}")]
    InvalidOperation(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, OcrError>;

/// Readiness state mirroring `Microsoft.Windows.AI.AIFeatureReadyState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeatureReadyState {
    Ready,
    NotReady,
    NotSupportedOnCurrentSystem,
    DisabledByUser,
}

/// Readiness outcome mirroring `Microsoft.Windows.AI.AIFeatureReadyResult`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureReadyResult {
    pub state: FeatureReadyState,
    pub message: Option<String>,
}

/// Lock-free cooperative cancellation token (models `OcrRecognitionCanceled`).
#[derive(Debug, Clone, Default)]
pub struct CancellationToken {
    canceled: Arc<AtomicBool>,
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::Release);
    }

    pub fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::Acquire)
    }

    pub fn check(&self) -> Result<()> {
        if self.is_canceled() {
            Err(OcrError::Canceled)
        } else {
            Ok(())
        }
    }
}

/// RAII single-flight guard mirroring `Windows.Media.Ocr.dll` (`0x18000b894` `lock bts` +
/// `0x18009a32a` `E_ABORT`). Automatically clears the flag on drop.
#[derive(Debug)]
pub struct SingleFlightGuard<'a> {
    flag: &'a AtomicBool,
}

impl<'a> SingleFlightGuard<'a> {
    pub fn acquire(flag: &'a AtomicBool) -> Result<Self> {
        if flag
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            Ok(Self { flag })
        } else {
            Err(OcrError::AlreadyRunning)
        }
    }
}

impl Drop for SingleFlightGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::Release);
    }
}

/// Describes a model artifact managed by `ModelRegistry`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelDescriptor {
    pub id: String,
    pub display_name: String,
    pub filename: String,
    pub size_mb: f32,
    pub ram_budget_mb: f32,
    pub quantization: String,
    pub expected_sha256: Option<String>,
    pub languages: usize,
    pub role: String,
}

/// Explicit lifecycle state machine for every model managed by `ModelRegistry`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelLifecycleState {
    Unloaded,
    Loading,
    Ready,
    Inference { active_jobs: usize },
    Idle,
    Evicted,
}

#[derive(Debug)]
struct LoadedEntry {
    descriptor: ModelDescriptor,
    last_used: Instant,
    bytes: usize,
    active_jobs: usize,
    state: ModelLifecycleState,
}

/// Lazy-loading model registry with LRU eviction constrained by `memory_budget_mb`.
#[derive(Debug)]
pub struct ModelRegistry {
    memory_budget_bytes: usize,
    used_bytes: usize,
    catalog: HashMap<String, ModelDescriptor>,
    loaded: HashMap<String, LoadedEntry>,
}

impl ModelRegistry {
    pub fn new(memory_budget_mb: usize) -> Self {
        Self {
            memory_budget_bytes: memory_budget_mb * 1024 * 1024,
            used_bytes: 0,
            catalog: HashMap::new(),
            loaded: HashMap::new(),
        }
    }

    pub fn register(&mut self, descriptor: ModelDescriptor) {
        self.catalog.insert(descriptor.id.clone(), descriptor);
    }

    pub fn descriptors(&self) -> Vec<&ModelDescriptor> {
        let mut items: Vec<_> = self.catalog.values().collect();
        items.sort_by(|a, b| a.id.cmp(&b.id));
        items
    }

    pub fn is_loaded(&self, id: &str) -> bool {
        self.loaded.contains_key(id)
    }

    pub fn used_mb(&self) -> f32 {
        self.used_bytes as f32 / (1024.0 * 1024.0)
    }

    /// Marks a model as loaded/used, evicting least-recently-used models if needed.
    /// Returns IDs of evicted models so backends can drop ONNX sessions.
    pub fn touch(&mut self, id: &str) -> Result<Vec<String>> {
        if let Some(entry) = self.loaded.get_mut(id) {
            entry.last_used = Instant::now();
            return Ok(Vec::new());
        }
        let desc = self
            .catalog
            .get(id)
            .cloned()
            .ok_or_else(|| OcrError::ResourceNotFound(format!("unknown model '{id}'")))?;
        let needed = (desc.ram_budget_mb * 1024.0 * 1024.0) as usize;
        let evicted = self.evict_until_free(needed);

        self.used_bytes += needed;
        self.loaded.insert(
            id.to_string(),
            LoadedEntry {
                descriptor: desc,
                last_used: Instant::now(),
                bytes: needed,
                active_jobs: 0,
                state: ModelLifecycleState::Ready,
            },
        );
        Ok(evicted)
    }

    /// Evict least-recently-used models until `needed` more bytes fit into the budget, as far as
    /// possible. A single model may exceed the budget; calling this with 0 after use removes it.
    pub fn evict_until_free(&mut self, needed: usize) -> Vec<String> {
        let mut evicted = Vec::new();
        while self.used_bytes + needed > self.memory_budget_bytes && !self.loaded.is_empty() {
            // Never evict a model currently executing an active inference job.
            let lru_id = self
                .loaded
                .iter()
                .filter(|(_, e)| e.active_jobs == 0)
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());
            if let Some(k) = lru_id {
                if let Some(removed) = self.loaded.remove(&k) {
                    self.used_bytes = self.used_bytes.saturating_sub(removed.bytes);
                    evicted.push(k);
                }
            } else {
                break;
            }
        }
        evicted
    }

    /// Pin a model for active inference so concurrent LRU eviction cannot unload it.
    pub fn acquire_inference(&mut self, id: &str) -> Result<Vec<String>> {
        let evicted = self.touch(id)?;
        if let Some(entry) = self.loaded.get_mut(id) {
            entry.active_jobs += 1;
            entry.state = ModelLifecycleState::Inference {
                active_jobs: entry.active_jobs,
            };
        }
        Ok(evicted)
    }

    /// Release an active inference pin, returning the model to `Idle` when refcount hits zero.
    pub fn release_inference(&mut self, id: &str) {
        if let Some(entry) = self.loaded.get_mut(id) {
            entry.active_jobs = entry.active_jobs.saturating_sub(1);
            entry.last_used = Instant::now();
            entry.state = if entry.active_jobs == 0 {
                ModelLifecycleState::Idle
            } else {
                ModelLifecycleState::Inference {
                    active_jobs: entry.active_jobs,
                }
            };
        }
    }

    /// Inspect current lifecycle state of a registered model.
    pub fn model_state(&self, id: &str) -> ModelLifecycleState {
        self.loaded
            .get(id)
            .map(|e| e.state)
            .unwrap_or(ModelLifecycleState::Unloaded)
    }

    /// Verify a model file on disk against its registered `expected_sha256` (if set).
    pub fn verify_file(&self, id: &str, path: &Path) -> Result<String> {
        let desc = self
            .catalog
            .get(id)
            .ok_or_else(|| OcrError::ResourceNotFound(format!("unknown model '{id}'")))?;
        if !path.exists() {
            return Err(OcrError::ResourceNotFound(format!(
                "missing model file {}",
                path.display()
            )));
        }
        let digest = sha256_file(path)?;
        if let Some(expected) = &desc.expected_sha256 {
            if !digest.eq_ignore_ascii_case(expected) {
                return Err(OcrError::ResourceCorrupted(format!(
                    "model '{id}' SHA-256 mismatch: got {digest}, expected {expected}"
                )));
            }
        }
        Ok(digest)
    }

    /// Releases all loaded models (mirrors `TextRecognizer.Close`).
    pub fn unload_all(&mut self) -> Vec<String> {
        let keys: Vec<String> = self.loaded.keys().cloned().collect();
        self.loaded.clear();
        self.used_bytes = 0;
        keys
    }

    pub fn descriptor(&self, id: &str) -> Option<&ModelDescriptor> {
        self.catalog.get(id)
    }

    pub fn loaded_names(&self) -> Vec<String> {
        self.loaded
            .values()
            .map(|e| e.descriptor.id.clone())
            .collect()
    }
}

// ---------- Pure-Rust SHA-256 (RFC 6234, zero external dependencies) ----------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len += data.len() as u64;
        while !data.is_empty() {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(b);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
        self.h[5] = self.h[5].wrapping_add(f);
        self.h[6] = self.h[6].wrapping_add(g);
        self.h[7] = self.h[7].wrapping_add(h);
    }

    fn finalize_hex(mut self) -> String {
        let bit_len = self.total_len * 8;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut out = String::with_capacity(64);
        for word in self.h {
            use std::fmt::Write;
            let _ = write!(&mut out, "{word:08x}");
        }
        out
    }
}

/// Compute lowercase hex SHA-256 of an in-memory byte slice.
pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize_hex()
}

/// Compute lowercase hex SHA-256 of a file using streaming 64 KiB reads.
pub fn sha256_file(path: &Path) -> Result<String> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut chunk = [0u8; 65536];
    loop {
        let n = reader.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
    }
    Ok(hasher.finalize_hex())
}

/// Reusable scratch-buffer pool to eliminate repeated image/tensor allocations.
#[derive(Debug)]
pub struct BufferPool {
    max_entries: usize,
    u8_pool: Vec<Vec<u8>>,
    f32_pool: Vec<Vec<f32>>,
}

impl Default for BufferPool {
    fn default() -> Self {
        Self::new(8)
    }
}

impl BufferPool {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            u8_pool: Vec::new(),
            f32_pool: Vec::new(),
        }
    }

    pub fn acquire_u8(&mut self, len: usize) -> Vec<u8> {
        if let Some(pos) = self.u8_pool.iter().position(|b| b.capacity() >= len) {
            let mut buf = self.u8_pool.swap_remove(pos);
            buf.resize(len, 0);
            buf
        } else {
            vec![0u8; len]
        }
    }

    pub fn release_u8(&mut self, mut buf: Vec<u8>) {
        if self.u8_pool.len() < self.max_entries {
            buf.clear();
            self.u8_pool.push(buf);
        }
    }

    pub fn acquire_f32(&mut self, len: usize) -> Vec<f32> {
        if let Some(pos) = self.f32_pool.iter().position(|b| b.capacity() >= len) {
            let mut buf = self.f32_pool.swap_remove(pos);
            buf.resize(len, 0.0);
            buf
        } else {
            vec![0.0f32; len]
        }
    }

    pub fn release_f32(&mut self, mut buf: Vec<f32>) {
        if self.f32_pool.len() < self.max_entries {
            buf.clear();
            self.f32_pool.push(buf);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: &str, ram_mb: f32) -> ModelDescriptor {
        ModelDescriptor {
            id: id.into(),
            display_name: id.into(),
            filename: format!("{id}.onnx"),
            size_mb: ram_mb,
            ram_budget_mb: ram_mb,
            quantization: "INT8".into(),
            expected_sha256: None,
            languages: 50,
            role: "test".into(),
        }
    }

    #[test]
    fn lru_evicts_oldest_under_budget() {
        let mut reg = ModelRegistry::new(100);
        reg.register(mk("a", 60.0));
        reg.register(mk("b", 60.0));
        assert!(reg.touch("a").unwrap().is_empty());
        assert!(reg.is_loaded("a"));
        let evicted = reg.touch("b").unwrap();
        assert_eq!(evicted, vec!["a".to_string()]);
        assert!(!reg.is_loaded("a"));
        assert!(reg.is_loaded("b"));
    }

    #[test]
    fn cancellation_token_trips() {
        let tok = CancellationToken::new();
        assert!(tok.check().is_ok());
        tok.cancel();
        assert!(matches!(tok.check(), Err(OcrError::Canceled)));
    }

    #[test]
    fn single_flight_guard_blocks_reentry() {
        let busy = AtomicBool::new(false);
        let g = SingleFlightGuard::acquire(&busy).unwrap();
        assert!(matches!(
            SingleFlightGuard::acquire(&busy),
            Err(OcrError::AlreadyRunning)
        ));
        drop(g);
        assert!(SingleFlightGuard::acquire(&busy).is_ok());
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn verify_file_detects_hash_mismatch() {
        let dir = std::env::temp_dir();
        let path = dir.join("fusion_ocr_sha_test.bin");
        std::fs::write(&path, b"abc").unwrap();

        let mut reg = ModelRegistry::new(64);
        let mut d = mk("m", 10.0);
        d.expected_sha256 =
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into());
        reg.register(d);
        assert!(reg.verify_file("m", &path).is_ok());

        let mut d_bad = mk("m_bad", 10.0);
        d_bad.expected_sha256 = Some("00".repeat(32));
        reg.register(d_bad);
        assert!(matches!(
            reg.verify_file("m_bad", &path),
            Err(OcrError::ResourceCorrupted(_))
        ));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn pinned_inference_model_is_not_evicted() {
        let mut reg = ModelRegistry::new(100);
        reg.register(mk("a", 60.0));
        reg.register(mk("b", 60.0));
        reg.acquire_inference("a").unwrap();
        assert_eq!(
            reg.model_state("a"),
            ModelLifecycleState::Inference { active_jobs: 1 }
        );
        let evicted = reg.touch("b").unwrap();
        assert!(evicted.is_empty());
        assert!(reg.is_loaded("a"));
        reg.release_inference("a");
        assert_eq!(reg.model_state("a"), ModelLifecycleState::Idle);
    }

    #[test]
    fn buffer_pool_reuses_capacity() {
        let mut pool = BufferPool::new(4);
        let b = pool.acquire_u8(1024);
        let ptr = b.as_ptr();
        pool.release_u8(b);
        let b2 = pool.acquire_u8(512);
        assert_eq!(b2.as_ptr(), ptr);
    }
}
