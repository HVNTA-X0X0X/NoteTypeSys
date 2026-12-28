use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

use fusion_ocr_backends::manifest::{register_default_models, MODEL_PPOCR_V6_SMALL};
use fusion_ocr_backends::{
    LineRecognizer, PpFormulaNetPlusMBackend, PpOcrV6SmallBackend, RecognitionOutput, Script,
    ScriptEngine, TexTellerBackend, TrOcrHandwritingBackend, UvDocBackend,
};
use fusion_ocr_core::{
    Affine, CancellationToken, FeatureReadyResult, FeatureReadyState, ImageBuffer, ModelDescriptor,
    ModelRegistry, OcrConfig, OcrEvent, Quad, RecognizedText, Rect, Result, SingleFlightGuard,
    SourceEngine, Telemetry, TextRecognizer,
};
use fusion_ocr_document::{
    classify_stroke_geometry, DiagramStructure, DocumentElement, ElementContent, ElementId,
    ElementKind, Page, PageId, SourceReference, StrokeUpdate,
};
use fusion_ocr_vlm::PaddleOcrVlClient;

use crate::cache::LineCache;
use crate::classifier::LineStyleClassifier;
use crate::pipeline::LineReading;
use crate::postprocess::ConfidenceSpellCorrector;

/// Disk inspection status for one model in the model list.
#[derive(Debug, Clone)]
pub struct ModelFileStatus {
    pub id: String,
    pub filename: String,
    pub exists: bool,
    pub verified: bool,
    pub detail: String,
}

/// FusionCore orchestrator implementing the unified `Windows.Media.Ocr` +
/// `Microsoft.Windows.AI.Imaging.TextRecognizer` lifecycle, single-flight guard,
/// incremental `LineCache`, parallel line prep, and multi-engine arbitration.
pub struct FusionOcrEngine {
    pub(crate) config: OcrConfig,
    ready_state: FeatureReadyState,
    pub(crate) busy: Arc<AtomicBool>,
    pub(crate) registry: ModelRegistry,
    pub(crate) cache: LineCache<LineReading>,
    pub(crate) classifier: LineStyleClassifier,
    pub(crate) ppocr: PpOcrV6SmallBackend,
    pub(crate) trocr: TrOcrHandwritingBackend,
    pub(crate) texteller: TexTellerBackend,
    pub(crate) formulanet: PpFormulaNetPlusMBackend,
    pub(crate) uvdoc: UvDocBackend,
    pub(crate) vlm: Option<PaddleOcrVlClient>,
    /// When the sidecar was last found missing.
    pub(crate) vlm_missing: Option<Instant>,
    /// Engines for scripts outside PP-OCRv6's character set, in order of preference.
    pub(crate) script_engines: Vec<Arc<dyn ScriptEngine>>,
    pub(crate) system_engines_checked: bool,
    /// Script the previous page fell back to; notebooks rarely change script between pages.
    pub(crate) page_script: Option<Script>,
    pub(crate) corrector: ConfidenceSpellCorrector,
}

impl FusionOcrEngine {
    pub fn new(config: OcrConfig) -> Self {
        let mut registry = ModelRegistry::new(config.memory_budget_mb);
        register_default_models(&mut registry);

        let ppocr = PpOcrV6SmallBackend::new(config.language_hints.clone());
        let vlm = config.vlm_endpoint.as_ref().map(PaddleOcrVlClient::new);

        Self {
            config,
            ready_state: FeatureReadyState::NotReady,
            busy: Arc::new(AtomicBool::new(false)),
            registry,
            cache: LineCache::new(1024),
            classifier: LineStyleClassifier::new(),
            ppocr,
            trocr: TrOcrHandwritingBackend::new(),
            texteller: TexTellerBackend::new(),
            formulanet: PpFormulaNetPlusMBackend::new(),
            uvdoc: UvDocBackend::default(),
            vlm,
            vlm_missing: None,
            script_engines: Vec::new(),
            system_engines_checked: false,
            page_script: None,
            corrector: ConfidenceSpellCorrector::default(),
        }
    }

    /// Replace the PP-OCRv6 backend, for example with sessions from another runtime.
    pub fn with_ppocr(mut self, backend: PpOcrV6SmallBackend) -> Self {
        self.ppocr = backend;
        self
    }

    /// Replace the handwriting backend.
    pub fn with_trocr(mut self, backend: TrOcrHandwritingBackend) -> Self {
        self.trocr = backend;
        self
    }

    /// Add an engine for scripts PP-OCRv6 cannot read; earlier engines are preferred.
    pub fn add_script_engine(&mut self, engine: Arc<dyn ScriptEngine>) {
        self.script_engines.push(engine);
    }

    /// Whether real recognition weights are attached. Without them the engine only produces
    /// placeholder text for testing integrations.
    pub fn has_models(&self) -> bool {
        self.ppocr.has_weights()
    }

    /// Teach the spell corrector names, tags and terms from the user's existing notes.
    pub fn learn_vocabulary(&mut self, note_text: &str) {
        self.corrector.learn_from_notes(note_text);
        self.cache.clear();
    }

    /// Read one line image with every loaded recognizer separately, to compare them and to tune the
    /// escalation thresholds. Page recognition does not use this.
    pub fn read_line_with_each(
        &self,
        line: &ImageBuffer,
    ) -> Result<Vec<(SourceEngine, RecognitionOutput)>> {
        let hint = self
            .config
            .language_hints
            .first()
            .map_or("en", String::as_str);
        let engines: [(bool, SourceEngine, &dyn LineRecognizer); 4] = [
            (
                self.ppocr.has_weights(),
                SourceEngine::PpOcrV6Small,
                &self.ppocr,
            ),
            (self.trocr.has_weights(), SourceEngine::TrOcr, &self.trocr),
            (
                self.texteller.has_weights(),
                SourceEngine::TexTeller,
                &self.texteller,
            ),
            (
                self.formulanet.has_weights(),
                SourceEngine::PpFormulaNetPlusM,
                &self.formulanet,
            ),
        ];
        let loaded = engines.into_iter().filter(|e| e.0);
        loaded
            .map(|(_, source, e)| Ok((source, e.recognize_crop(line, hint)?)))
            .collect()
    }

    pub fn config(&self) -> &OcrConfig {
        &self.config
    }

    pub fn model_catalog(&self) -> Vec<&ModelDescriptor> {
        self.registry.descriptors()
    }

    pub fn registry(&self) -> &ModelRegistry {
        &self.registry
    }

    pub fn registry_mut(&mut self) -> &mut ModelRegistry {
        &mut self.registry
    }

    pub fn busy_flag(&self) -> &AtomicBool {
        &self.busy
    }

    /// Recognize a full page directly into the Unified Document IR (including Math AST/MathML,
    /// bordered Table detection, hollow Diagram detection, ReadingOrder links, and source refs).
    pub fn recognize_to_document_page(
        &mut self,
        image: &ImageBuffer,
        page_id: PageId,
        generation_id: u64,
        cancel: &CancellationToken,
    ) -> Result<Page> {
        let (page, _) =
            self.recognize_to_document_page_with_stats(image, page_id, generation_id, cancel)?;
        Ok(page)
    }

    /// Like [`Self::recognize_to_document_page`], also reporting timings and which engines ran.
    pub fn recognize_to_document_page_with_stats(
        &mut self,
        image: &ImageBuffer,
        page_id: PageId,
        generation_id: u64,
        cancel: &CancellationToken,
    ) -> Result<(Page, Telemetry)> {
        let analysis = {
            let busy = Arc::clone(&self.busy);
            let _guard = SingleFlightGuard::acquire(&busy)?;
            self.analyse(image, cancel)?
        };
        let telemetry = analysis.telemetry.clone();
        let page = crate::document::build_page(image, analysis, page_id, generation_id);
        Ok((page, telemetry))
    }

    /// Incremental dirty-region OCR: crops only `dirty_rect`, runs recognition on that crop,
    /// translates coordinates back to page space, and merges safely into `page` without
    /// touching unaffected or `user_edited` elements.
    pub fn process_region(
        &mut self,
        image: &ImageBuffer,
        page: &mut Page,
        dirty_rect: Rect,
        generation_id: u64,
        cancel: &CancellationToken,
    ) -> Result<bool> {
        let x0 = (dirty_rect.x.floor() as u32).min(image.width.saturating_sub(1));
        let y0 = (dirty_rect.y.floor() as u32).min(image.height.saturating_sub(1));
        let cw = (dirty_rect.width.ceil() as u32)
            .min(image.width.saturating_sub(x0))
            .max(1);
        let ch = (dirty_rect.height.ceil() as u32)
            .min(image.height.saturating_sub(y0))
            .max(1);
        let crop = image.crop(x0, y0, cw, ch)?;
        let res = self.recognize_with_cancel(&crop, cancel)?;
        let shift = Affine {
            c: x0 as f32,
            f: y0 as f32,
            ..Affine::IDENTITY
        };
        let new_elements = res
            .lines
            .into_iter()
            .enumerate()
            .map(|(idx, mut line)| {
                crate::pipeline::map_line(&mut line, &shift.into());
                // Ids are assigned by `apply_incremental_update`.
                crate::document::line_element(
                    image,
                    line,
                    false,
                    ElementId(0),
                    page.id,
                    idx,
                    generation_id,
                )
            })
            .collect();
        Ok(page.apply_incremental_update(dirty_rect, new_elements, generation_id))
    }

    #[allow(clippy::explicit_counter_loop)]
    /// Level 1 immediate stylus-stroke pathway: classifies new strokes into geometric
    /// primitives and appends them while preserving raw stroke IDs as `SourceReference`.
    pub fn update_strokes(&mut self, page: &mut Page, update: &StrokeUpdate) -> Vec<OcrEvent> {
        // Remove elements tied strictly to deleted strokes.
        if !update.removed_ids.is_empty() {
            page.elements.retain(|el| match &el.source {
                SourceReference::StylusStrokes { stroke_ids, .. } => {
                    !stroke_ids.iter().all(|id| update.removed_ids.contains(id))
                }
                _ => true,
            });
        }
        let mut next_id = page.next_element_id().0;
        for stroke in &update.added {
            let prim = classify_stroke_geometry(stroke);
            let bounds = fusion_ocr_document::strokes_bounding_rect(std::slice::from_ref(stroke))
                .unwrap_or_else(|| Rect::new(0.0, 0.0, 1.0, 1.0));
            page.elements.push(DocumentElement {
                id: ElementId(next_id),
                kind: ElementKind::Shape,
                quad: Quad::from_rect(bounds),
                bounds,
                content: ElementContent::Diagram(DiagramStructure {
                    primitives: vec![prim],
                }),
                confidence: Some(0.92),
                source: SourceReference::StylusStrokes {
                    page_id: page.id,
                    stroke_ids: vec![stroke.id],
                },
                reading_order: page.elements.len(),
                version: 1,
                generation_id: page.revision + 1,
                user_edited: false,
                doubtful: false,
            });
            next_id += 1;
        }
        page.revision += 1;
        page.rebuild_reading_order_links();
        vec![OcrEvent::DocumentUpdated {
            page_id: page.id.0,
            revision: page.revision,
        }]
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Inspect a local model directory and verify SHA-256 digests when configured.
    pub fn inspect_model_dir(&self, dir: &Path) -> Vec<ModelFileStatus> {
        self.registry
            .descriptors()
            .into_iter()
            .map(|desc| {
                if desc.filename.starts_with("http://") || desc.filename.starts_with("https://") {
                    let state = self
                        .vlm
                        .as_ref()
                        .map(|c| c.ready_state())
                        .unwrap_or(FeatureReadyState::NotReady);
                    return ModelFileStatus {
                        id: desc.id.clone(),
                        filename: desc.filename.clone(),
                        exists: state == FeatureReadyState::Ready,
                        verified: state == FeatureReadyState::Ready,
                        detail: format!("HTTP sidecar state: {state:?}"),
                    };
                }
                let path = dir.join(&desc.filename);
                if !path.exists() {
                    return ModelFileStatus {
                        id: desc.id.clone(),
                        filename: desc.filename.clone(),
                        exists: false,
                        verified: false,
                        detail: "not found on disk (offline stub active)".into(),
                    };
                }
                match self.registry.verify_file(&desc.id, &path) {
                    Ok(digest) => ModelFileStatus {
                        id: desc.id.clone(),
                        filename: desc.filename.clone(),
                        exists: true,
                        verified: true,
                        detail: format!("sha256:{}", &digest[..12]),
                    },
                    Err(e) => ModelFileStatus {
                        id: desc.id.clone(),
                        filename: desc.filename.clone(),
                        exists: true,
                        verified: false,
                        detail: e.to_string(),
                    },
                }
            })
            .collect()
    }
}

impl TextRecognizer for FusionOcrEngine {
    fn get_ready_state(&self) -> FeatureReadyState {
        self.ready_state
    }

    fn ensure_ready(&mut self, on_progress: &mut dyn FnMut(f64)) -> Result<FeatureReadyResult> {
        on_progress(0.25);
        // Every page needs it, so it stays loaded whatever else has to go.
        self.registry.acquire_inference(MODEL_PPOCR_V6_SMALL)?;
        on_progress(0.75);
        self.ready_state = FeatureReadyState::Ready;
        on_progress(1.0);
        Ok(FeatureReadyResult {
            state: FeatureReadyState::Ready,
            message: Some(
                if self.has_models() {
                    "PP-OCRv6 Small loaded; other engines run only when a line needs them."
                } else {
                    "No recognition models loaded."
                }
                .into(),
            ),
        })
    }

    fn recognize_with_cancel(
        &mut self,
        image: &ImageBuffer,
        cancel: &CancellationToken,
    ) -> Result<RecognizedText> {
        if !self.ppocr.has_weights() {
            return Err(fusion_ocr_core::OcrError::NotReady(
                "OCR models are not loaded (build with --features onnx and load models via load_from_dir)"
                    .into(),
            ));
        }
        // Mirrors Windows.Media.Ocr.dll (0x18000b894 / 0x18009a32a) single-flight guard.
        let busy = Arc::clone(&self.busy);
        let _guard = SingleFlightGuard::acquire(&busy)?;
        Ok(self.analyse(image, cancel)?.into_text())
    }

    fn close(&mut self) {
        let ids = self.registry.unload_all();
        self.release_models(&ids);
        self.script_engines.iter().for_each(|e| e.release());
        self.cache.clear();
        self.ready_state = FeatureReadyState::NotReady;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_backends::{CtcCharset, OnnxSession};
    use fusion_ocr_core::{OcrError, PixelFormat};
    use std::sync::atomic::Ordering;

    /// Minimal detector marking dark pixels as text, for model-less unit tests.
    struct MockDet;
    impl OnnxSession for MockDet {
        fn model_id(&self) -> &str {
            "mock-det"
        }
        fn run(&self, x: &[f32], s: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
            let (h, w) = (s[2], s[3]);
            let map = x[..h * w]
                .iter()
                .map(|&v| if v < 0.0 { 0.95 } else { 0.0 })
                .collect();
            Ok((map, vec![1, 1, h, w]))
        }
    }

    /// Minimal recognizer returning 8x `"ok"` (16 timesteps, high confidence) for every crop.
    struct MockRec;
    impl OnnxSession for MockRec {
        fn model_id(&self) -> &str {
            "mock-rec"
        }
        fn run(&self, _: &[f32], s: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
            let t = 16usize;
            let row: Vec<f32> = (0..t)
                .flat_map(|i| {
                    let c = 1 + i % 2;
                    (0..3).map(move |k| if k == c { 0.98f32 } else { 0.01f32 })
                })
                .collect();
            Ok((row.repeat(s[0]), vec![s[0], t, 3]))
        }
    }

    fn test_engine() -> FusionOcrEngine {
        let cfg = OcrConfig {
            enable_tesseract: false,
            vlm_endpoint: None,
            ..OcrConfig::default()
        };
        FusionOcrEngine::new(cfg).with_ppocr(PpOcrV6SmallBackend::new(vec![]).with_sessions(
            Arc::new(MockDet),
            Arc::new(MockRec),
            CtcCharset::from_tokens(vec!["o".into(), "k".into()]),
        ))
    }

    #[test]
    fn missing_models_returns_not_ready_error() {
        let mut engine = FusionOcrEngine::new(OcrConfig::default());
        let img = make_synthetic_note();
        let err = engine.recognize_sync(&img).unwrap_err();
        assert!(
            matches!(err, OcrError::NotReady(_)),
            "expected NotReady, got {err:?}"
        );
    }

    fn make_synthetic_note() -> ImageBuffer {
        let w = 240u32;
        let h = 150u32;
        let mut data = vec![255u8; (w * h) as usize];
        for y in 24..38 {
            for x in 20..210 {
                data[(y * w + x) as usize] = 15;
            }
        }
        for x in 40..180 {
            for y in 66..71 {
                data[(y * w + x) as usize] = 15;
            }
        }
        for x in 25..195 {
            for y in 84..88 {
                data[(y * w + x) as usize] = 15;
            }
        }
        for x in 50..170 {
            for y in 102..107 {
                data[(y * w + x) as usize] = 15;
            }
        }
        ImageBuffer::new(w, h, PixelFormat::Gray8, data).unwrap()
    }

    #[test]
    fn balanced_profile_caches_warm_pass() {
        let mut engine = test_engine();
        let mut progress = Vec::new();
        let ready = engine.ensure_ready(&mut |p| progress.push(p)).unwrap();
        assert_eq!(ready.state, FeatureReadyState::Ready);
        assert_eq!(*progress.last().unwrap(), 1.0);

        let img = make_synthetic_note();
        let cold = engine.recognize_sync(&img).unwrap();
        assert!(!cold.lines.is_empty());
        assert_eq!(cold.telemetry.cache_hits, 0);

        let warm = engine.recognize_sync(&img).unwrap();
        assert_eq!(warm.telemetry.cache_hits, cold.lines.len());

        engine.close();
        assert_eq!(engine.get_ready_state(), FeatureReadyState::NotReady);
    }

    #[test]
    fn single_flight_rejects_concurrent_call() {
        let mut engine = test_engine();
        engine.busy_flag().store(true, Ordering::Release);
        let img = make_synthetic_note();
        let err = engine.recognize_sync(&img).unwrap_err();
        assert!(matches!(err, OcrError::AlreadyRunning));
        engine.busy_flag().store(false, Ordering::Release);
    }

    #[test]
    fn cooperative_cancellation_stops_recognition() {
        let mut engine = test_engine();
        let img = make_synthetic_note();
        let token = CancellationToken::new();
        token.cancel();
        let err = engine.recognize_with_cancel(&img, &token).unwrap_err();
        assert!(matches!(err, OcrError::Canceled));
    }

    #[test]
    fn incremental_region_and_stale_guard() {
        let mut engine = test_engine();
        let img = make_synthetic_note();
        let tok = CancellationToken::new();
        let mut page = engine
            .recognize_to_document_page(&img, PageId(1), 2, &tok)
            .unwrap();
        let orig_count = page.elements.len();
        assert!(orig_count >= 2);
        // Mark first element as user-edited.
        page.elements[0].user_edited = true;
        let user_content = page.elements[0].content.clone();

        // Stale update must be rejected.
        let rejected = engine
            .process_region(&img, &mut page, Rect::new(0.0, 0.0, 240.0, 40.0), 1, &tok)
            .unwrap();
        assert!(!rejected);

        // Fresh update must preserve user-edited element.
        let accepted = engine
            .process_region(&img, &mut page, Rect::new(0.0, 0.0, 240.0, 40.0), 3, &tok)
            .unwrap();
        assert!(accepted);
        assert!(page
            .elements
            .iter()
            .any(|e| e.user_edited && e.content == user_content));
    }

    #[test]
    fn stroke_update_and_progressive_scheduler() {
        let mut engine = test_engine();
        let img = make_synthetic_note();
        let tok = CancellationToken::new();
        let sched = crate::OcrScheduler::new();
        let mut events = Vec::new();
        let mut page = sched
            .process_document_progressive(&mut engine, &img, PageId(1), 1, &tok, &mut |e| {
                events.push(e)
            })
            .unwrap();
        assert!(matches!(
            events.first(),
            Some(OcrEvent::DocumentStarted { .. })
        ));
        assert!(matches!(
            events.last(),
            Some(OcrEvent::RecognitionCompleted { .. })
        ));

        // Draw a circle stroke -> immediate Level 1 classification + DocumentUpdated event.
        let mut pts = Vec::new();
        for i in 0..=24 {
            let a = (i as f32 / 24.0) * std::f32::consts::TAU;
            pts.push(fusion_ocr_document::StrokePoint {
                x: 80.0 + 18.0 * a.cos(),
                y: 80.0 + 18.0 * a.sin(),
                timestamp_ms: i * 8,
                pressure: 0.6,
            });
        }
        let evs = engine.update_strokes(
            &mut page,
            &StrokeUpdate {
                page_id: 1,
                added: vec![fusion_ocr_document::Stroke {
                    id: 42,
                    points: pts,
                }],
                removed_ids: vec![],
            },
        );
        assert!(matches!(evs.as_slice(), [OcrEvent::DocumentUpdated { .. }]));
        assert!(page.elements.iter().any(|e| e.kind == ElementKind::Shape));
    }

    #[test]
    fn table_cells_absorb_interior_text_elements() {
        let w = 140u32;
        let h = 100u32;
        let mut data = vec![255u8; (w * h) as usize];
        // Draw 2x2 bordered table grid
        for &ry in &[10u32, 48, 86] {
            for x in 10..130 {
                data[(ry * w + x) as usize] = 0;
            }
        }
        for &cx in &[10u32, 70, 129] {
            for y in 10..=86 {
                data[(y * w + cx) as usize] = 0;
            }
        }
        // Put dark ink inside cell (0, 0) so classical det produces a text region inside it.
        for y in 24..34 {
            for x in 20..56 {
                data[(y * w + x) as usize] = 0;
            }
        }
        let img = ImageBuffer::new(w, h, PixelFormat::Gray8, data).unwrap();
        let mut engine = test_engine();
        let page = engine
            .recognize_to_document_page(&img, PageId(1), 1, &CancellationToken::new())
            .unwrap();
        let tbl = page
            .elements
            .iter()
            .find_map(|e| match &e.content {
                ElementContent::Table(t) => Some(t),
                _ => None,
            })
            .expect("expected detected table");
        assert_eq!(tbl.rows, 2);
        assert_eq!(tbl.cols, 2);
    }
}
