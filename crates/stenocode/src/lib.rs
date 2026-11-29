//! Prefix stenographic codec: lexicon, exact UTF-8 escape, incremental decoder,
//! transactional controls, and the reference shortest-path encoder.

pub mod codec;
pub mod decoder;
pub mod lexicon;

pub use codec::*;
pub use decoder::*;
pub use lexicon::*;
