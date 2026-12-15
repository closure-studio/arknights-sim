//! Offline fixed-step battle kernel. All mutable state belongs to one Battle.
pub mod combat;
pub mod content;
mod data;
mod simulation;
mod stage;
pub use content::operators::Operator;
pub use data::schema::Tile;
pub use simulation::{Battle, Deploy, Enemy, Order, Outcome, Replay, State, batch, clock::FPS};
pub use stage::{Gate, Scenario};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
