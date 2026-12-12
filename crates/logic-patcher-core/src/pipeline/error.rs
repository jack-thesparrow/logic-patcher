//! Errors from the processing pipeline itself (as opposed to per-file
//! outcomes, which are reported as `FileOutcome::Failed`).

use std::path::PathBuf;

/// Errors from the processing pipeline itself (as opposed to per-file
/// outcomes, which are reported as `FileOutcome::Failed`).
#[derive(Debug)]
#[non_exhaustive]
pub enum PipelineError {
    /// The worker thread pool could not be built.
    #[cfg(feature = "rayon")]
    ThreadPool(rayon::ThreadPoolBuildError),

    /// A source file is not located under the configured source root.
    SourceNotUnderRoot(PathBuf),

    /// In-place modification was not confirmed by the caller.
    ///
    /// The pipeline never prompts on stdin itself; frontends that want an
    /// interactive confirmation install one with
    /// `Pipeline::with_in_place_confirmation`. Without a handler (or when
    /// it declines), the run fails with this error before touching files.
    CancelledByUser,
}

impl std::fmt::Display for PipelineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(feature = "rayon")]
            PipelineError::ThreadPool(e) => write!(f, "thread pool build failed: {e}"),
            PipelineError::SourceNotUnderRoot(path) => {
                write!(f, "source path not under root: {}", path.display())
            }
            PipelineError::CancelledByUser => {
                write!(f, "in-place modification cancelled by user")
            }
        }
    }
}

impl std::error::Error for PipelineError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        #[cfg(feature = "rayon")]
        if let PipelineError::ThreadPool(e) = self {
            return Some(e);
        }
        None
    }
}

#[cfg(feature = "rayon")]
impl From<rayon::ThreadPoolBuildError> for PipelineError {
    fn from(e: rayon::ThreadPoolBuildError) -> Self {
        PipelineError::ThreadPool(e)
    }
}
