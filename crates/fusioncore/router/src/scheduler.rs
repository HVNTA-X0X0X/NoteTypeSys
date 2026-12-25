use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use fusion_ocr_core::{CancellationToken, ImageBuffer, JobId, OcrEvent, RecognitionLevel, Result};
use fusion_ocr_document::{Page, PageId};

use crate::engine::FusionOcrEngine;

/// Three-level progressive OCR scheduler emitting non-blocking `OcrEvent` updates
/// with monotonic job IDs and generation-ID stale-result protection.
pub struct OcrScheduler {
    next_job: AtomicU64,
}

impl Default for OcrScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl OcrScheduler {
    pub fn new() -> Self {
        Self {
            next_job: AtomicU64::new(1),
        }
    }

    pub fn next_job_id(&self) -> JobId {
        JobId(self.next_job.fetch_add(1, Ordering::Relaxed))
    }

    /// Run a progressive 3-level pass (`Immediate` → `Standard` → `Refined`) over `image`,
    /// building a `Page` in the Unified Document IR while emitting live `OcrEvent`s.
    pub fn process_document_progressive(
        &self,
        engine: &mut FusionOcrEngine,
        image: &ImageBuffer,
        page_id: PageId,
        generation_id: u64,
        cancel: &CancellationToken,
        on_event: &mut dyn FnMut(OcrEvent),
    ) -> Result<Page> {
        let job_id = self.next_job_id();
        let t0 = Instant::now();

        on_event(OcrEvent::DocumentStarted {
            job_id,
            page_id: page_id.0,
            generation_id,
        });

        // Level 1: Immediate feedback.
        on_event(OcrEvent::RecognitionStarted {
            job_id,
            level: RecognitionLevel::Immediate,
        });
        cancel.check()?;

        // Level 2: Standard recognition & Document IR reconstruction.
        on_event(OcrEvent::RecognitionStarted {
            job_id,
            level: RecognitionLevel::Standard,
        });
        let (page, telemetry) =
            engine.recognize_to_document_page_with_stats(image, page_id, generation_id, cancel)?;

        on_event(OcrEvent::RegionDetected {
            job_id,
            count: page.elements.len(),
            level: RecognitionLevel::Standard,
        });
        on_event(OcrEvent::RecognitionUpdated {
            job_id,
            level: RecognitionLevel::Standard,
            elements_updated: page.elements.len(),
        });

        // Level 3: Refined marker (display math / structural links finalized).
        on_event(OcrEvent::RecognitionStarted {
            job_id,
            level: RecognitionLevel::Refined,
        });
        on_event(OcrEvent::DocumentUpdated {
            page_id: page_id.0,
            revision: page.revision,
        });
        on_event(OcrEvent::RecognitionCompleted {
            job_id,
            total_ms: t0.elapsed().as_secs_f32() * 1000.0,
            cache_hits: telemetry.cache_hits,
        });

        Ok(page)
    }
}
