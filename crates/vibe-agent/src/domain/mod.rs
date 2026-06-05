pub mod conversation;
pub mod events;

// DDD re-exports: domain concepts defined in services (to be relocated)
#[allow(unused_imports)]
pub use crate::services::modes::{CreativeMode, GenesisEngine, GenesisPhase, DocType};
#[allow(unused_imports)]
pub use crate::services::modes::{Slot, CreationPlan, FlowAnalysis};
#[allow(unused_imports)]
pub use crate::services::memory::{Memory, MemoryCategory, MemoryStore};
#[allow(unused_imports)]
pub use crate::services::constraints::{TurnConstraints, ConstraintConfig, Verdict, StopReason};
