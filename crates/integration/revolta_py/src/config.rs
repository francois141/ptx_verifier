//! The launch a Python call gives: a `dict` of a launch file's keys, or a launch file's path.

use std::collections::HashMap;
use std::path::PathBuf;

use pyo3::prelude::*;
use pyo3::types::PyDict;
use revolta_common::launch::LaunchFile;

use crate::error::RevoltaError;

/// `config` as a launch: a `dict` of a launch file's keys, or the path of a launch file, whose
/// `spec` is resolved against its directory; `None` is the empty launch an NKI kernel stating
/// its shapes in `assert`s needs.
pub(crate) fn launch(py: Python<'_>, config: Option<&Bound<'_, PyAny>>) -> PyResult<LaunchFile> {
    let Some(config) = config else {
        return Ok(LaunchFile::default());
    };

    if let Ok(dict) = config.cast::<PyDict>() {
        let text: String = py
            .import("json")?
            .call_method1("dumps", (dict,))?
            .extract()?;

        return LaunchFile::from_json(&text)
            .map_err(|e| RevoltaError::new_err(format!("config: {e}")));
    }

    let path: PathBuf = py
        .import("os")?
        .call_method1("fspath", (config,))
        .and_then(|path| path.extract())
        .map_err(|_| {
            RevoltaError::new_err(
                "config is a dict of a launch file's keys, or a launch file's path",
            )
        })?;
    let text = std::fs::read_to_string(&path)
        .map_err(|e| RevoltaError::new_err(format!("read {}: {e}", path.display())))?;

    let mut launch = LaunchFile::from_json(&text)
        .map_err(|e| RevoltaError::new_err(format!("{}: {e}", path.display())))?;
    if let (Some(spec), Some(dir)) = (&mut launch.spec, path.parent()) {
        spec.path = dir.join(&spec.path);
    }

    Ok(launch)
}

/// The spec source `spec` gives at `dims`, else the launch file's spec read from its path at
/// its dims (`dims` overriding them); `None` when neither names one.
pub(crate) fn spec_source(
    spec: Option<&str>,
    dims: Option<HashMap<String, u64>>,
    launch: &LaunchFile,
) -> PyResult<Option<(String, HashMap<String, u64>)>> {
    if let Some(spec) = spec {
        return Ok(Some((spec.to_string(), dims.unwrap_or_default())));
    }

    let Some(file) = &launch.spec else {
        return Ok(None);
    };

    let text = std::fs::read_to_string(&file.path)
        .map_err(|e| RevoltaError::new_err(format!("read spec {}: {e}", file.path.display())))?;

    let mut values: HashMap<String, u64> = file.dims.iter().map(|(k, v)| (k.clone(), *v)).collect();
    values.extend(dims.unwrap_or_default());

    Ok(Some((text, values)))
}
