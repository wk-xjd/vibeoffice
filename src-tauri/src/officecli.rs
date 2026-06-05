//! Resolve and extract the bundled OfficeCLI binary for child processes.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tauri::{AppHandle, Manager};

/// Platform-specific bundled binary filename.
pub fn binary_name() -> &'static str {
    if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "officecli-mac-arm64"
        } else {
            "officecli-mac-x64"
        }
    } else if cfg!(target_os = "linux") {
        if cfg!(target_arch = "aarch64") {
            "officecli-linux-arm64"
        } else {
            "officecli-linux-x64"
        }
    } else if cfg!(target_os = "windows") {
        if cfg!(target_arch = "aarch64") {
            "officecli-win-arm64.exe"
        } else {
            "officecli-win-x64.exe"
        }
    } else {
        "officecli"
    }
}

/// Dev checkout: `src-tauri/bin/officecli-*`
fn dev_bundled_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("bin")
        .join(binary_name())
}

/// Resolve officecli binary:
/// 1. User-configured path
/// 2. Dev bundled (`src-tauri/bin/`)
/// 3. Extracted copy in app data dir
/// 4. System PATH `officecli`
pub fn resolve(app_data: &Path, user_path: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = user_path {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some(pb);
        }
    }

    let dev = dev_bundled_path();
    if dev.exists() {
        return Some(dev);
    }

    let extracted = app_data.join("bin").join(binary_name());
    if extracted.exists() {
        return Some(extracted);
    }

    if let Ok(output) = Command::new("which")
        .arg("officecli")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    {
        if output.status.success() {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !path.is_empty() {
                return Some(PathBuf::from(path));
            }
        }
    }

    None
}

/// Extract bundled officecli from resources (or dev `bin/`) into app data dir.
pub fn ensure_extracted(app_data: &Path, resource_dir: &Path) -> Result<PathBuf, String> {
    let bin_dir = app_data.join("bin");
    let name = binary_name();
    let dest = bin_dir.join(name);

    if dest.exists() {
        if Command::new(&dest)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Ok(dest);
        }
        let _ = std::fs::remove_file(&dest);
    }

    let resource_src = resource_dir.join("bin").join(name);
    let src = if resource_src.exists() {
        resource_src
    } else {
        let dev = dev_bundled_path();
        if dev.exists() {
            dev
        } else {
            return Err(format!(
                "OfficeCLI 二进制未找到: {} 或 {}。请确认 src-tauri/bin/ 已包含 officecli。",
                resource_src.display(),
                dev.display()
            ));
        }
    };

    std::fs::create_dir_all(&bin_dir).map_err(|e| format!("无法创建 bin 目录: {e}"))?;
    std::fs::copy(&src, &dest).map_err(|e| format!("无法复制 OfficeCLI: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("设置权限失败: {e}"))?;
    }

    #[cfg(target_os = "macos")]
    macos_sign_binary(&dest);

    Ok(dest)
}

/// Re-sign after copy (signature is invalidated). Prefer `VIBE_CODESIGN_IDENTITY`.
#[cfg(target_os = "macos")]
fn macos_sign_binary(path: &Path) {
    let path_str = path.to_str().unwrap_or("");
    let _ = Command::new("xattr")
        .args(["-cr", path_str])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let identity = std::env::var("VIBE_CODESIGN_IDENTITY").unwrap_or_else(|_| "-".into());
    let _ = Command::new("codesign")
        .args(["--force", "--sign", &identity, "--timestamp", path_str])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(target_os = "macos"))]
fn macos_sign_binary(_path: &Path) {}

/// Resolve officecli for gateway child processes (executor / preview).
pub fn resolve_for_app(app: &AppHandle, user_path: Option<&str>) -> Result<PathBuf, String> {
    let resource_dir = app
        .path()
        .resource_dir()
        .map_err(|e| format!("无法获取资源目录: {e}"))?;
    let app_data = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法获取数据目录: {e}"))?;

    let _ = ensure_extracted(&app_data, &resource_dir);
    resolve(&app_data, user_path).ok_or_else(|| {
        format!(
            "找不到 officecli。请在设置中配置路径，或将 {} 放入 PATH。",
            binary_name()
        )
    })
}
