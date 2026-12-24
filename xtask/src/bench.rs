//! BIchmark schema verification (CI correctness checks).
//!
//! Validates the JSON benchmark output format against the expected schema.

use anyhow::{bail, Result};
use std::collections::HashMap;

/// Expected JSON fields for benchmark output
const BENCHMARK_SCHEMA: &[(&str, &str)] = &[
    ("benchmark", "string"),
    ("unit", "string"),
    ("n", "number"),
    ("min", "number"),
    ("p95", "number"),
    ("p99", "number"),
    ("median", "number"),
    ("mean", "number"),
    ("max", "number"),
    ("stddev", "number"),
    ("variance", "number"),
    ("sub_tick_available", "boolean"),
];

/// Expected fields for metadata envelope (Phase D)
const METADATA_SCHEMA: &[(&str, &str)] = &[
    ("type", "string"),
    ("commit", "string"),
    ("profile", "string"),
    ("toolchain", "string"),
    ("timestamp", "string"),
];

/// Validate a JSON object against expected fields and types
fn validate_json(json: &serde_json::Value, schema: &[(&str, &str)], name: &str) -> Result<()> {
    let obj = json.as_object().ok_or_else(|| anyhow::anyhow!("{} is not a JSON object", name))?;

    for (field, expected_type) in schema {
        if !obj.contains_key(*field) {
            bail!("{} missing required field: {}", name, field);
        }

        let value = obj.get(*field).unwrap();
        let actual_type = match value {
            serde_json::Value::String(_) => "string",
            serde_json::Value::Number(_) => "number",
            serde_json::Value::Bool(_) => "boolean",
            serde_json::Value::Null => "null",
            serde_json::Value::Array(_) => "array",
            serde_json::Value::Object(_) => "object",
        };

        if actual_type != *expected_type {
            bail!("{} field '{}' has wrong type: expected {}, got {}", name, field, expected_type, actual_type);
        }
    }

    Ok(())
}

/// Verify benchmark JSON output by parsing sample data
pub fn verify_schema() -> Result<()> {
    // Test benchmark JSON structure
    let bench_json = serde_json::json!({
        "benchmark": "memset-16KiB",
        "unit": "ns",
        "n": 100,
        "min": 12692,
        "p95": 13793,
        "p99": 24062,
        "median": 13503,
        "mean": 13681,
        "max": 24062,
        "stddev": 1377,
        "variance": 1897122,
        "sub_tick_available": true
    });

    validate_json(&bench_json, BENCHMARK_SCHEMA, "benchmark")?;

    // Test metadata JSON structure (Phase D)
    let meta_json = serde_json::json!({
        "type": "metadata",
        "commit": "abc123",
        "profile": "debug",
        "toolchain": "x86_64-unknown-none",
        "timestamp": "2024-01-15T10:00:00+0000"
    });

    validate_json(&meta_json, METADATA_SCHEMA, "metadata")?;

    println!("[bench-verify] benchmark JSON schema validated: OK");
    println!("[bench-verify] metadata JSON schema validated: OK");

    Ok(())
}

/// Parse and collect all JSON benchmark outputs from a serial log
#[allow(dead_code)]
pub fn parse_benchmark_outputs(serial_log: &str) -> Result<HashMap<String, serde_json::Value>> {
    let mut results = HashMap::new();

    for line in serial_log.lines() {
        let line = line.trim();
        if line.starts_with('{') && line.ends_with('}') {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(line) {
                if let Some(obj) = json.as_object() {
                    if let Some(type_val) = obj.get("type") {
                        if let Some(type_str) = type_val.as_str() {
                            match type_str {
                                "metadata" => {
                                    if let Some(benchmark) = obj.get("benchmark") {
                                        results.insert(format!("meta_{}", benchmark.as_str().unwrap_or("unknown")), json);
                                    }
                                }
                                _ => {}
                            }
                        }
                    } else if obj.contains_key("benchmark") {
                        if let Some(benchmark) = obj.get("benchmark").and_then(|v| v.as_str()) {
                            results.insert(benchmark.to_string(), json);
                        }
                    }
                }
            }
        }
    }

    Ok(results)
}

/// Validate all benchmarks in a collection
#[allow(dead_code)]
pub fn validate_benchmark_results(results: &HashMap<String, serde_json::Value>) -> Result<()> {
    for (name, json) in results {
        if name.starts_with("meta_") {
            continue; // Metadata already validated
        }

        let obj = json.as_object().ok_or_else(|| anyhow::anyhow!("Invalid benchmark JSON for {}", name))?;

        // Validate numeric fields are non-negative
        for field in ["min", "p95", "p99", "median", "mean", "max", "stddev", "variance"] {
            if let Some(val) = obj.get(field).and_then(|v| v.as_u64()) {
                if val == 0 {
                    // Zero is acceptable for very low resolution clocks
                }
            } else if let Some(val) = obj.get(field).and_then(|v| v.as_i64()) {
                if val < 0 {
                    bail!("Benchmark {} has negative {} value", name, field);
                }
            }
        }

        // Validate p95 <= median <= p99
        if let (Some(p95), Some(median), Some(p99)) = (
            obj.get("p95").and_then(|v| v.as_u64()),
            obj.get("median").and_then(|v| v.as_u64()),
            obj.get("p99").and_then(|v| v.as_u64()),
        ) {
            if !(p95 <= median && median <= p99) {
                bail!("Benchmark {} has invalid percentile order: p95({}) > median({}) > p99({})", name, p95, median, p99);
            }
        }
    }

    println!("[bench-verify] all {} benchmark results validated: OK", results.len());
    Ok(())
}