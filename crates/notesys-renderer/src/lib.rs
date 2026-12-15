//! NoteTypeSys GUI-Independent Document Renderer Core.
//!
//! Owns the rendering architecture shared between the existing raster/GL path and the
//! WGPU/Iced custom widget backend (Section 4 of NoteTypeSys Master Specification):
//! - Resolution-independent viewport transforms & visibility culling
//! - Incremental dirty-region tracking (never redraw an entire notebook for one stroke)
//! - Bounded LRU tile cache with strict memory cap and dirty-rect invalidation
//! - Hardware-agnostic vector/image/PDF/text display list
//! - Event-driven frame scheduler (60/120 Hz budget, near-zero idle redraws) & device-loss recovery

pub mod commands;
pub mod dirty;
pub mod gpu_ink;
pub mod tiles;
pub mod viewport;
