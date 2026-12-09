mod divergences;
mod report;
mod runner;

pub use divergences::{ComparisonResult, DivergenceRules};
pub use report::ComparisonReport;
pub use runner::run_harness;
