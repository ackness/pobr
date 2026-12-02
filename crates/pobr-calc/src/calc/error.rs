#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CalcError {
    #[error("{0}")]
    InvalidActorState(&'static str),
    #[error("calculation already completed; create a new environment to recalculate")]
    AlreadyPerformed,
}
