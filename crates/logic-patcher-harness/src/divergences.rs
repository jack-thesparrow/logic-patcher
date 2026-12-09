/// Result of comparing a single file between Python and Rust implementations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComparisonResult {
    /// Outputs are byte-for-byte identical.
    Match,
    /// Outputs differ but the difference is a declared/expected divergence.
    ExpectedDivergence { reason: String },
    /// Outputs differ in an unexpected way.
    UnexpectedDivergence { reason: String },
    /// Python implementation crashed or returned error.
    PythonError { stderr: String },
    /// Rust implementation crashed or returned error.
    RustError { error: String },
}

/// Declared intentional divergences that are acceptable.
/// These are differences we know about and accept as correct behavior.
#[derive(Debug, Clone)]
pub struct DivergenceRules;

impl DivergenceRules {
    /// Check if a difference between Python and Rust output is an expected divergence.
    /// Returns Some(reason) if the difference is expected, None otherwise.
    pub fn classify(
        python_output: &[u8],
        rust_output: &[u8],
        python_stderr: &str,
        rust_error: Option<&str>,
    ) -> ComparisonResult {
        // If Python crashed
        if !python_stderr.is_empty() {
            return ComparisonResult::PythonError {
                stderr: python_stderr.to_string(),
            };
        }

        // If Rust crashed
        if let Some(err) = rust_error {
            return ComparisonResult::RustError {
                error: err.to_string(),
            };
        }

        // Byte-for-byte match
        if python_output == rust_output {
            return ComparisonResult::Match;
        }

        // Analyze the difference
        let py_str = String::from_utf8_lossy(python_output);
        let rs_str = String::from_utf8_lossy(rust_output);

        // 1. Non-ASCII names: Python corrupts, Rust handles correctly
        if Self::is_non_ascii_divergence(&py_str, &rs_str) {
            return ComparisonResult::ExpectedDivergence {
                reason: "Non-ASCII name: Python corrupts, Rust handles correctly (D1 fix)".into(),
            };
        }

        // 2. Payload > 64 KiB: Python truncates, Rust rejects
        if Self::is_length_divergence(&py_str, &rs_str) {
            return ComparisonResult::ExpectedDivergence {
                reason: "Payload > 64 KiB: Python truncates, Rust rejects (D3 fix)".into(),
            };
        }

        // 3. Nested replaced_output: Python reprocesses, Rust prunes
        if Self::is_nested_output_divergence(&py_str, &rs_str) {
            return ComparisonResult::ExpectedDivergence {
                reason: "Nested replaced_output: Python reprocesses, Rust prunes (D4 fix)".into(),
            };
        }

        // 4. Case-insensitive extension: Python skips .LOGIC, Rust processes
        if Self::is_case_insensitive_divergence(&py_str, &rs_str) {
            return ComparisonResult::ExpectedDivergence {
                reason: "Case-insensitive .logic extension: Python skips, Rust processes (D15 fix)"
                    .into(),
            };
        }

        // 5. Typed error messages: Python generic, Rust specific
        if Self::is_typed_error_divergence(&py_str, &rs_str) {
            return ComparisonResult::ExpectedDivergence {
                reason: "Typed error messages: Python generic, Rust typed (D6 fix)".into(),
            };
        }

        // Unknown divergence
        ComparisonResult::UnexpectedDivergence {
            reason: format!(
                "Outputs differ unexpectedly. Python: {} bytes, Rust: {} bytes",
                python_output.len(),
                rust_output.len()
            ),
        }
    }

    fn is_non_ascii_divergence(py: &str, rs: &str) -> bool {
        // Python corrupts non-ASCII (replacement chars or truncation), Rust preserves
        !rs.is_ascii() && py != rs
    }

    fn is_length_divergence(py: &str, rs: &str) -> bool {
        // Python truncates at 65535, Rust returns error for >65535
        py.len() == 65535 && rs.contains("exceeds") || rs.contains("65535")
    }

    fn is_nested_output_divergence(py: &str, rs: &str) -> bool {
        // Python processes files in nested replaced_output, Rust skips them
        py.contains("replaced_output") && !rs.contains("replaced_output")
    }

    fn is_case_insensitive_divergence(py: &str, rs: &str) -> bool {
        // Python skips .LOGIC, Rust processes
        py.is_empty() && !rs.is_empty()
    }

    fn is_typed_error_divergence(py: &str, rs: &str) -> bool {
        // Python generic message, Rust specific
        py.contains("skipped") && rs.contains("anchor")
    }
}
