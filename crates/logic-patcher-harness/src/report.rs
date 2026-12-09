use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct FileResult {
    pub file: String,
    pub status: String,
    pub reason: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ComparisonReport {
    pub total: usize,
    pub matched: usize,
    pub expected_divergences: usize,
    pub unexpected_divergences: usize,
    pub python_errors: usize,
    pub rust_errors: usize,
    pub python_output_missing: usize,
    pub rust_output_missing: usize,
    pub files: Vec<FileResult>,
    pub elapsed_ms: u64,
}

impl ComparisonReport {
    pub fn from_results(results: Vec<(String, crate::divergences::ComparisonResult)>, _elapsed_ms: u64) -> Self {
        let mut matched = 0;
        let mut expected = 0;
        let mut unexpected = 0;
        let mut py_errors = 0;
        let mut rs_errors = 0;
        let mut files = Vec::new();

        for (file, result) in results {
            let (status, reason) = match &result {
                crate::divergences::ComparisonResult::Match => {
                    ("MATCH", None)
                }
                crate::divergences::ComparisonResult::ExpectedDivergence { reason } => {
                    ("EXPECTED_DIVERGENCE", Some(reason.clone()))
                }
                crate::divergences::ComparisonResult::UnexpectedDivergence { reason } => {
                    ("UNEXPECTED_DIVERGENCE", Some(reason.clone()))
                }
                crate::divergences::ComparisonResult::PythonError { stderr } => {
                    ("PYTHON_ERROR", Some(stderr.clone()))
                }
                crate::divergences::ComparisonResult::RustError { error } => {
                    ("RUST_ERROR", Some(error.clone()))
                }
            };

            match status {
                "MATCH" => matched += 1,
                "EXPECTED_DIVERGENCE" => expected += 1,
                "UNEXPECTED_DIVERGENCE" => unexpected += 1,
                "PYTHON_ERROR" => py_errors += 1,
                "RUST_ERROR" => rs_errors += 1,
                _ => {}
            }

            files.push(FileResult {
                file: file.clone(),
                status: status.to_string(),
                reason,
            });
        }

        let total = matched + expected + unexpected + py_errors + rs_errors;

        Self {
            total,
            matched,
            expected_divergences: expected,
            unexpected_divergences: unexpected,
            python_errors: py_errors,
            rust_errors: rs_errors,
            python_output_missing: 0,
            rust_output_missing: 0,
            files,
            elapsed_ms: 0,
        }
    }

    pub fn print_summary(&self) {
        println!("\n=== Harness Summary ===");
        println!("Total files:      {}", self.total);
        println!("Matched:          {} ✓", self.matched);
        println!("Expected div.:    {} ⚠", self.expected_divergences);
        println!("Unexpected div.:  {} ✗", self.unexpected_divergences);
        println!("Python errors:    {}", self.python_errors);
        println!("Rust errors:      {}", self.rust_errors);
        println!("Elapsed:          {}ms", self.elapsed_ms);

        if self.unexpected_divergences > 0 {
            println!("\n=== UNEXPECTED DIVERGENCES ===");
            for f in &self.files {
                if f.status == "UNEXPECTED_DIVERGENCE" {
                    println!("  {}: {}", f.file, f.reason.as_deref().unwrap_or(""));
                }
            }
        }

        if self.expected_divergences > 0 {
            println!("\n=== EXPECTED DIVERGENCES ===");
            for f in &self.files {
                if f.status == "EXPECTED_DIVERGENCE" {
                    println!("  {}: {}", f.file, f.reason.as_deref().unwrap_or(""));
                }
            }
        }
    }
}

impl ComparisonReport {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap()
    }
}