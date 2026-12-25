pub mod api;
pub mod geometry;
pub mod image;
pub mod lifecycle;
pub mod metrics;
pub mod types;

pub use api::{
    ComputeDevice, JobId, OcrConfig, OcrEvent, OcrProfile, RecognitionLevel, TextRecognizer,
};
pub use geometry::{Affine, Point2D, Quad, Rect};
pub use image::{ImageBuffer, PixelFormat, ScaledImage};
pub use lifecycle::{
    sha256_bytes, sha256_file, BufferPool, CancellationToken, FeatureReadyResult,
    FeatureReadyState, ModelDescriptor, ModelLifecycleState, ModelRegistry, OcrError, Result,
    SingleFlightGuard,
};
pub use metrics::{
    character_error_rate, levenshtein_distance, math_normalized_match, table_cell_f1,
    word_error_rate,
};
pub use types::{
    LineStyle, RecognizedLine, RecognizedText, RecognizedWord, SourceEngine, Telemetry,
};
