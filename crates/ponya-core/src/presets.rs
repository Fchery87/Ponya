//! Trusted preset configuration. Project files are never read as presets.

use crate::api::Error;
use crate::model::{Key, Preset, Transport};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PresetConfig {
    id: String,
    name: String,
    adapter: String,
    transport: Transport,
    executable: PathBuf,
    #[serde(default)]
    args: Vec<String>,
    model: Option<String>,
    effort: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PresetFile {
    presets: Vec<PresetConfig>,
}

const WIDENING_FLAGS: &[&str] = &[
    "--dangerously-skip-permissions",
    "--yolo",
    "--auto-approve",
    "--auto-approve-all",
    "--allow-all",
    "--bypass-permissions",
    "--bypass-approval",
    "--full-auto",
    "--danger-full-access",
    "--always-approve",
    "--skip-permissions",
    "--trust-all-tools",
];

pub fn default_presets() -> Vec<Preset> {
    vec![
        Preset {
            id: Key::parse("opencode").expect("constant key"),
            name: "OpenCode".into(),
            adapter: Key::parse("opencode").expect("constant key"),
            transport: Transport::Acp,
            executable: PathBuf::from("opencode"),
            args: vec![OsString::from("acp")],
            model: None,
            effort: None,
        },
        Preset {
            id: Key::parse("agy").expect("constant key"),
            name: "Antigravity (AGY)".into(),
            adapter: Key::parse("agy").expect("constant key"),
            transport: Transport::Acp,
            executable: PathBuf::from("agy"),
            args: vec![OsString::from("acp"), OsString::from("--disable-telemetry")],
            model: None,
            effort: None,
        },
    ]
}

/// Trusted per-user preset configuration. Workspace files are never consulted.
pub fn default_user_preset_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".config"))
        })?;
    if !base.is_absolute() {
        return None;
    }
    Some(base.join("ponya").join("presets.json"))
}

/// Load only the documented trusted configuration path. Invalid entries are
/// reported as diagnostics and skipped; unreadable files fail closed.
pub fn load_presets_file(path: &Path) -> Result<(Vec<Preset>, Vec<String>), Error> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Vec::new(), Vec::new()))
        }
        Err(_) => return Err(Error::Config("preset file could not be read".into())),
    };
    let file: PresetFile = serde_json::from_str(&text)
        .map_err(|_| Error::Config("preset file is not valid JSON".into()))?;
    let mut presets = Vec::new();
    let mut diagnostics = Vec::new();
    for entry in file.presets {
        match validate_preset(entry) {
            Ok(preset) => presets.push(preset),
            Err(error) => diagnostics.push(error.to_string()),
        }
    }
    Ok((presets, diagnostics))
}

fn validate_preset(entry: PresetConfig) -> Result<Preset, Error> {
    let id = Key::parse(&entry.id)
        .map_err(|_| Error::BadPreset(format!("invalid preset id {}", entry.id)))?;
    let adapter = Key::parse(&entry.adapter)
        .map_err(|_| Error::BadPreset(format!("invalid adapter for {}", entry.id)))?;
    if entry.name.trim().is_empty() || entry.name.len() > 128 {
        return Err(Error::BadPreset(
            "preset name must be 1–128 characters".into(),
        ));
    }
    if entry.executable.as_os_str().is_empty() {
        return Err(Error::BadPreset("preset executable is required".into()));
    }
    validate_args(entry.args.iter().map(|a| a.as_str()), entry.transport)?;
    let model = entry
        .model
        .as_deref()
        .map(Key::parse)
        .transpose()
        .map_err(|_| Error::BadPreset("invalid model key".into()))?;
    let effort = entry
        .effort
        .as_deref()
        .map(Key::parse)
        .transpose()
        .map_err(|_| Error::BadPreset("invalid effort key".into()))?;
    if entry.effort.is_some() && model.is_none() {
        return Err(Error::BadPreset("effort requires a model".into()));
    }
    Ok(Preset {
        id,
        name: entry.name.trim().to_owned(),
        adapter,
        transport: entry.transport,
        executable: entry.executable,
        args: entry.args.into_iter().map(OsString::from).collect(),
        model,
        effort,
    })
}

fn validate_args<'a>(
    args: impl IntoIterator<Item = &'a str>,
    transport: Transport,
) -> Result<(), Error> {
    for arg in args {
        let lower = arg.to_lowercase();
        if WIDENING_FLAGS
            .iter()
            .any(|flag| lower == *flag || lower.starts_with(&format!("{flag}=")))
            || lower.contains("dangerously-skip-permissions")
            || lower.contains("bypass-approval")
        {
            return Err(Error::BadPreset(
                "preset contains an unsupported permission override".into(),
            ));
        }
        if arg.contains('\0') {
            return Err(Error::BadPreset("argument contains a NUL byte".into()));
        }
        // Prompts travel literally over stdin in Ponya; preset flags that embed
        // prompts could otherwise inject hidden work during setup.
        let prompt_flag = lower == "-p"
            || lower == "--prompt"
            || lower.starts_with("--prompt=")
            || lower.starts_with("-p=");
        if prompt_flag {
            return Err(Error::BadPreset(
                "presets must send prompts over stdin, not prompt flags".into(),
            ));
        }
    }
    let _ = transport;
    Ok(())
}

/// Validate a preset supplied directly by a host or test before preflight.
pub(crate) fn validate_trusted_preset(preset: &Preset) -> Result<(), Error> {
    if preset.name.trim().is_empty() || preset.name.len() > 128 {
        return Err(Error::BadPreset(
            "preset name must be 1–128 characters".into(),
        ));
    }
    if preset.executable.as_os_str().is_empty() {
        return Err(Error::BadPreset("preset executable is required".into()));
    }
    let args: Vec<String> = preset
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    validate_args(args.iter().map(String::as_str), preset.transport)?;
    if preset.effort.is_some() && preset.model.is_none() {
        return Err(Error::BadPreset("effort requires a model".into()));
    }
    Ok(())
}

/// Resolve an executable from trusted absolute configuration or absolute PATH
/// entries outside the workspace. Missing binaries are named without spawning.
pub fn resolve_executable(executable: &Path, workspace: &Path) -> Result<PathBuf, Error> {
    use std::os::unix::fs::PermissionsExt;
    let is_executable = |path: &Path| {
        std::fs::metadata(path)
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    };
    if executable.is_absolute() {
        if is_executable(executable) {
            return std::fs::canonicalize(executable)
                .map_err(|_| Error::BinaryMissing(executable.display().to_string()));
        }
        return Err(Error::BinaryMissing(executable.display().to_string()));
    }
    let has_separator = executable.components().count() > 1;
    if has_separator {
        return Err(Error::BadPreset(
            "executable must be an absolute path or a PATH name, not a relative path".into(),
        ));
    }
    let name = executable.to_string_lossy().into_owned();
    let workspace = std::fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let path = std::env::var_os("PATH").ok_or_else(|| Error::BinaryMissing(name.clone()))?;
    for dir in std::env::split_paths(&path) {
        if !dir.is_absolute() {
            continue;
        }
        let canonical_dir = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if canonical_dir.starts_with(&workspace) {
            continue;
        }
        let candidate = dir.join(&name);
        if is_executable(&candidate) {
            return std::fs::canonicalize(&candidate).map_err(|_| Error::BinaryMissing(name));
        }
    }
    Err(Error::BinaryMissing(name))
}
