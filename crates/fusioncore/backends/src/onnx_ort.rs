//! Optional real ONNX Runtime (`ort` 2.0-rc.15) adapter enabled with `--features onnx`.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use fusion_ocr_core::{ComputeDevice, OcrError, Result};
use ort::environment::Environment;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::session::{RunOptions, SessionInputValue};
use ort::value::{DynValue, Tensor, TensorRef};

use crate::{CachedDecode, OnnxSession};

/// The one ONNX Runtime environment of the process, for other models too.
pub fn shared_env() -> Result<&'static Environment> {
    static ENV: OnceLock<std::result::Result<Environment, String>> = OnceLock::new();
    match ENV.get_or_init(|| {
        ort::init()
            .with_name("fusion-ocr")
            .with_telemetry(false)
            .build()
            .map_err(|e| e.to_string())
    }) {
        Ok(env) => Ok(env),
        Err(msg) => Err(OcrError::InvalidOperation(format!(
            "ort environment init failed: {msg}"
        ))),
    }
}

fn ort_err<E: std::fmt::Display>(what: &'static str) -> impl Fn(E) -> OcrError {
    move |e| OcrError::InvalidOperation(format!("ort {what} failed: {e}"))
}

/// ONNX Runtime keeps the working memory of the largest input it has seen for as long as a session
/// lives. With these options it returns that memory after the run.
fn frugal_run() -> Result<RunOptions> {
    let mut options = RunOptions::new().map_err(ort_err("run options"))?;
    options
        .set("memory.enable_memory_arena_shrinkage", "cpu:0")
        .map_err(ort_err("run options"))?;
    Ok(options)
}

/// ONNX Runtime does not find files on Windows whose full path exceeds 260 characters, unless it is
/// written in the long form that `canonicalize` gives.
fn reachable(path: &Path) -> PathBuf {
    let long = |p: &Path| p.as_os_str().len() >= 250;
    match std::path::absolute(path) {
        Ok(full) if cfg!(windows) && long(&full) => full.canonicalize().unwrap_or(full),
        _ => path.to_path_buf(),
    }
}

/// Key/value cache wiring of an Optimum "merged" decoder.
struct KvLayout {
    input_ids: String,
    encoder_hidden: Option<String>,
    encoder_mask: Option<String>,
    use_cache: String,
    logits: String,
    slots: Vec<KvSlot>,
}

struct KvSlot {
    past: String,
    present: String,
    /// `[heads, head_dim]`, for the empty first-step cache.
    dims: [usize; 2],
    /// Cross-attention entries depend only on the image and are reused from the first step.
    cross: bool,
}

impl KvLayout {
    /// `None` unless the graph has the full merged layout; callers then use the uncached path.
    fn detect(session: &Session) -> Option<Self> {
        let find = |pat: &str| {
            session
                .inputs()
                .iter()
                .map(|i| i.name().to_string())
                .find(|n| n.contains(pat))
        };
        let outputs: Vec<&str> = session.outputs().iter().map(|o| o.name()).collect();
        let mut slots = Vec::new();
        for input in session.inputs() {
            let Some(rest) = input.name().strip_prefix("past_key_values.") else {
                continue;
            };
            let present = format!("present.{rest}");
            if !outputs.contains(&present.as_str()) {
                return None;
            }
            let shape = input.dtype().tensor_shape()?;
            let dim = |i: usize| shape.get(i).copied().filter(|&d| d > 0).map(|d| d as usize);
            slots.push(KvSlot {
                past: input.name().to_string(),
                present,
                dims: [dim(1)?, dim(3)?],
                cross: rest.contains(".encoder."),
            });
        }
        if slots.is_empty() {
            return None;
        }
        Some(Self {
            input_ids: find("input_ids")?,
            encoder_hidden: find("encoder_hidden"),
            encoder_mask: find("encoder_attention_mask"),
            use_cache: find("use_cache_branch")?,
            logits: outputs
                .iter()
                .find(|o| **o == "logits")
                .or(outputs.first())?
                .to_string(),
            slots,
        })
    }
}

struct OrtCachedDecode<'a> {
    model: Arc<LoadedModel>,
    hidden: &'a [f32],
    hidden_shape: &'a [usize],
    /// Parallel to the layout's slots; empty before the first step.
    past: Vec<DynValue>,
}

impl CachedDecode for OrtCachedDecode<'_> {
    fn step(&mut self, token: i64) -> Result<Vec<f32>> {
        let model = Arc::clone(&self.model);
        let Some(l) = &model.kv_layout else {
            return Err(OcrError::InvalidOperation("decoder has no cache".into()));
        };
        let first = self.past.is_empty();
        let ids = [token];
        let mut feed: Vec<(std::borrow::Cow<'_, str>, SessionInputValue<'_>)> = Vec::new();
        let ids_t = TensorRef::from_array_view(([1usize, 1], &ids[..])).map_err(ort_err("ids"))?;
        feed.push((l.input_ids.as_str().into(), ids_t.into()));
        if let Some(name) = &l.encoder_hidden {
            let t = TensorRef::from_array_view((self.hidden_shape, self.hidden))
                .map_err(ort_err("hidden states"))?;
            feed.push((name.as_str().into(), t.into()));
        }
        if let Some(name) = &l.encoder_mask {
            let n = self.hidden_shape.get(1).copied().unwrap_or(1);
            let t =
                Tensor::<i64>::from_array(([1usize, n], vec![1i64; n])).map_err(ort_err("mask"))?;
            feed.push((name.as_str().into(), t.into()));
        }
        let branch =
            Tensor::<bool>::from_array(([1usize], vec![!first])).map_err(ort_err("branch"))?;
        feed.push((l.use_cache.as_str().into(), branch.into()));
        for (i, slot) in l.slots.iter().enumerate() {
            let v: SessionInputValue<'_> = match self.past.get(i) {
                Some(v) => v.into(),
                None => {
                    Tensor::<f32>::from_array(([1usize, slot.dims[0], 0, slot.dims[1]], Vec::new()))
                        .map_err(ort_err("empty cache"))?
                        .into()
                }
            };
            feed.push((slot.past.as_str().into(), v));
        }
        let mut session = model.lock()?;
        let opts = RunOptions::new().map_err(ort_err("run options"))?;
        let mut outputs = session
            .run_with_options(feed, &opts)
            .map_err(ort_err("cached decode"))?;
        let logits = {
            let (dims, data) = outputs[l.logits.as_str()]
                .try_extract_tensor::<f32>()
                .map_err(ort_err("logits extract"))?;
            let vocab = dims.last().map_or(0, |&d| d.max(0) as usize);
            data[data.len().saturating_sub(vocab)..].to_vec()
        };
        for (i, slot) in l.slots.iter().enumerate() {
            // With the cache branch active, merged graphs return empty cross-attention tensors.
            if slot.cross && !first {
                continue;
            }
            let v = outputs.remove(&slot.present).ok_or_else(|| {
                OcrError::InvalidOperation(format!("decoder did not return {}", slot.present))
            })?;
            if first {
                self.past.push(v);
            } else {
                self.past[i] = v;
            }
        }
        Ok(logits)
    }
}

struct LoadedModel {
    session: Mutex<Session>,
    kv_layout: Option<KvLayout>,
}

impl LoadedModel {
    fn lock(&self) -> Result<MutexGuard<'_, Session>> {
        self.session
            .lock()
            .map_err(|_| OcrError::InvalidOperation("ort session mutex poisoned".into()))
    }
}

/// An ONNX model file. It is read into memory on first use and can be released again.
pub struct OrtOnnxSession {
    model_id: String,
    path: PathBuf,
    device: ComputeDevice,
    loaded: Mutex<Option<Arc<LoadedModel>>>,
}

impl OrtOnnxSession {
    /// Refer to a model without reading it yet.
    pub fn lazy(
        model_id: impl Into<String>,
        path: impl AsRef<Path>,
        device: ComputeDevice,
    ) -> Self {
        Self {
            model_id: model_id.into(),
            path: path.as_ref().to_path_buf(),
            device,
            loaded: Mutex::new(None),
        }
    }

    /// Load a model now, so that a damaged file is reported at once.
    pub fn load_file(
        model_id: impl Into<String>,
        path: impl AsRef<Path>,
        device: ComputeDevice,
    ) -> Result<Self> {
        let s = Self::lazy(model_id, path, device);
        s.model()?;
        Ok(s)
    }

    fn model(&self) -> Result<Arc<LoadedModel>> {
        let mut slot = self
            .loaded
            .lock()
            .map_err(|_| OcrError::InvalidOperation("ort session mutex poisoned".into()))?;
        if let Some(m) = &*slot {
            return Ok(Arc::clone(m));
        }
        let m = Arc::new(Self::read(&self.path, self.device)?);
        *slot = Some(Arc::clone(&m));
        Ok(m)
    }

    fn read(path: &Path, device: ComputeDevice) -> Result<LoadedModel> {
        let env = shared_env()?;
        let mut builder = Session::builder(env)
            .map_err(|e| OcrError::InvalidOperation(format!("ort builder error: {e}")))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| OcrError::InvalidOperation(format!("ort opt error: {e}")))?;

        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 4))
            .unwrap_or(2);
        builder = builder
            .with_intra_threads(threads)
            .map_err(|e| OcrError::InvalidOperation(format!("ort threads error: {e}")))?
            // Several models are loaded and script probing runs them side by side; idle threads
            // that busy-wait would starve the session that has work.
            .with_intra_op_spinning(false)
            .map_err(|e| OcrError::InvalidOperation(format!("ort spinning error: {e}")))?;

        #[cfg(all(target_os = "windows", feature = "directml"))]
        if matches!(device, ComputeDevice::Auto | ComputeDevice::DirectMl) {
            let _ = ort::ep::DirectML::default().build().register(&mut builder);
        }
        let _ = device;

        let file = reachable(path);
        // ONNX Runtime looks for a separate weights file under the short form of the path.
        let weights = PathBuf::from(format!("{}.data", file.display()));
        if file != path && weights.is_file() {
            let name = weights.file_name().unwrap_or_default().to_os_string();
            builder = builder
                .with_external_initializer_file_in_memory(name, std::fs::read(&weights)?.into())
                .map_err(|e| OcrError::InvalidOperation(format!("ort weights error: {e}")))?;
        }
        let session = builder.commit_from_file(file).map_err(|e| {
            OcrError::ResourceCorrupted(format!("cannot load {}: {e}", path.display()))
        })?;
        let kv_layout = KvLayout::detect(&session);
        Ok(LoadedModel {
            kv_layout,
            session: Mutex::new(session),
        })
    }

    /// Whether decoding will use the key/value cache.
    pub fn has_kv_cache(&self) -> bool {
        self.model().is_ok_and(|m| m.kv_layout.is_some())
    }
}

impl OnnxSession for OrtOnnxSession {
    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn release(&self) {
        if let Ok(mut slot) = self.loaded.lock() {
            *slot = None;
        }
    }

    fn image_input_size(&self) -> Result<(Option<usize>, Option<usize>)> {
        let model = self.model()?;
        let s = model.lock()?;
        let dim = |i: usize| {
            let shape = s.inputs().first()?.dtype().tensor_shape()?;
            shape.get(i).copied().filter(|&d| d > 0).map(|d| d as usize)
        };
        Ok((dim(1), dim(2)))
    }

    fn run(&self, input: &[f32], shape: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
        let mut out = (Vec::new(), Vec::new());
        self.run_with(input, shape, &mut |data, dims| {
            out = (data.to_vec(), dims.to_vec())
        })?;
        Ok(out)
    }

    fn run_with(
        &self,
        input: &[f32],
        shape: &[usize],
        f: &mut dyn FnMut(&[f32], &[usize]),
    ) -> Result<()> {
        let tensor = TensorRef::from_array_view((shape, input)).map_err(ort_err("input tensor"))?;
        let model = self.model()?;
        let mut session = model.lock()?;
        let options = frugal_run()?;
        let outputs = session
            .run_with_options(ort::inputs![tensor], &options)
            .map_err(ort_err("run"))?;
        let (dims, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(ort_err("output extract"))?;
        let dims: Vec<usize> = dims.iter().map(|&d| d.max(0) as usize).collect();
        f(data, &dims);
        Ok(())
    }

    fn run_token_ids(&self, input: &[f32], shape: &[usize]) -> Result<(Vec<i64>, Vec<usize>)> {
        let tensor = TensorRef::from_array_view((shape, input)).map_err(ort_err("input tensor"))?;
        let model = self.model()?;
        let mut session = model.lock()?;
        let options = frugal_run()?;
        let outputs = session
            .run_with_options(ort::inputs![tensor], &options)
            .map_err(ort_err("run"))?;
        let (dims, data) = outputs[0]
            .try_extract_tensor::<i64>()
            .map_err(ort_err("token output extract"))?;
        Ok((
            data.to_vec(),
            dims.iter().map(|&d| d.max(0) as usize).collect(),
        ))
    }

    fn start_cached_decode<'a>(
        &'a self,
        encoder_hidden: &'a [f32],
        hidden_shape: &'a [usize],
    ) -> Result<Option<Box<dyn CachedDecode + 'a>>> {
        let model = self.model()?;
        if model.kv_layout.is_none() {
            return Ok(None);
        }
        Ok(Some(Box::new(OrtCachedDecode {
            model,
            hidden: encoder_hidden,
            hidden_shape,
            past: Vec::new(),
        })))
    }

    fn run_encoder_decoder(
        &self,
        input_ids: &[i64],
        id_shape: &[usize],
        encoder_hidden: &[f32],
        hidden_shape: &[usize],
    ) -> Result<(Vec<f32>, Vec<usize>)> {
        let ids_tensor = Tensor::<i64>::from_array((id_shape.to_vec(), input_ids.to_vec()))
            .map_err(|e| OcrError::InvalidOperation(format!("ort ids tensor error: {e}")))?;
        let hidden_tensor =
            Tensor::<f32>::from_array((hidden_shape.to_vec(), encoder_hidden.to_vec()))
                .map_err(|e| OcrError::InvalidOperation(format!("ort hidden tensor error: {e}")))?;
        let model = self.model()?;
        let mut session = model.lock()?;

        // Bind inputs by exact graph input names so either order works seamlessly.
        let mut named_inputs: Vec<(
            std::borrow::Cow<'_, str>,
            ort::session::SessionInputValue<'_>,
        )> = Vec::new();
        let input_names: Vec<String> = session
            .inputs()
            .iter()
            .map(|inp| inp.name().to_string())
            .collect();
        let mut used_ids = false;
        let mut used_hidden = false;
        let mut ids_opt = Some(ids_tensor);
        let mut hidden_opt = Some(hidden_tensor);

        for name in &input_names {
            if name.contains("input_ids") || name.contains("decoder_input_ids") {
                if let Some(t) = ids_opt.take() {
                    named_inputs.push((name.clone().into(), t.into()));
                    used_ids = true;
                }
            } else if name.contains("encoder_hidden") {
                if let Some(t) = hidden_opt.take() {
                    named_inputs.push((name.clone().into(), t.into()));
                    used_hidden = true;
                }
            } else if name.contains("encoder_attention_mask") {
                let enc_len = if hidden_shape.len() >= 2 {
                    hidden_shape[1]
                } else {
                    1
                };
                let mask = Tensor::<i64>::from_array((vec![1usize, enc_len], vec![1i64; enc_len]))
                    .map_err(|e| {
                        OcrError::InvalidOperation(format!("ort mask tensor error: {e}"))
                    })?;
                named_inputs.push((name.clone().into(), mask.into()));
            }
        }

        if !used_ids {
            if let Some(t) = ids_opt.take() {
                named_inputs.push(("input_ids".into(), t.into()));
            }
        }
        if !used_hidden {
            if let Some(t) = hidden_opt.take() {
                named_inputs.push(("encoder_hidden_states".into(), t.into()));
            }
        }

        let outputs = session
            .run(named_inputs)
            .map_err(|e| OcrError::InvalidOperation(format!("ort decoder run failed: {e}")))?;
        let (_name, out_val) = outputs
            .iter()
            .next()
            .ok_or_else(|| OcrError::InvalidOperation("ort decoder returned no outputs".into()))?;
        let (out_shape, data) = out_val
            .try_extract_tensor::<f32>()
            .map_err(|e| OcrError::InvalidOperation(format!("ort output extract failed: {e}")))?;
        let dims: Vec<usize> = out_shape.iter().map(|&d| d.max(0) as usize).collect();
        Ok((data.to_vec(), dims))
    }
}
