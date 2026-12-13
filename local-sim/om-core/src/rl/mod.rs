//! Reinforcement learning support (docs/RL_DESIGN.md): the program-writing environment, token
//! featurisation, demonstrations and hindsight data, the replay store, Gumbel search and the batched
//! self-play driver. The network lives in Python (`trainer/`); `om-py` exposes this module.

pub mod data;
pub mod patterns;
pub mod macros;
pub mod design;
pub mod env;
pub mod feat;
pub mod search;

pub use data::*;
pub use env::*;
pub use feat::*;
pub use search::*;
