//! # tm-diagram — headless diagram engine
//!
//! Document format, visual language, glyphs, link routing, layout algorithms
//! and exporters. Has no GUI dependency, so it is unit-testable and usable
//! from command-line tools (`topology-mapper --export ...`).

pub mod build;
pub mod doc;
pub mod export;
pub mod glyph;
pub mod layout;
pub mod library;
pub mod scene;
pub mod style;

pub use doc::*;
