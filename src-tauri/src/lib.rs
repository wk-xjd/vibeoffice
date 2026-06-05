use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use lopdf::Document as LopdfDocument;
use serde_json::{json, Value};
use tauri::{Emitter, Manager};

pub mod gateway;
pub mod officecli;
pub mod session_store;

// ─── OfficeCLI (bundled binary) — see officecli.rs ───

#[tauri::command]
fn exec_officecli(app: tauri::AppHandle, args: Vec<String>, officecli_path: Option<String>) -> Result<String, String> {
    let resource_dir = app.path().resource_dir()
        .map_err(|e| format!("无法获取资源目录: {e}"))?;
    let app_data = app.path().app_data_dir()
        .map_err(|e| format!("无法获取数据目录: {e}"))?;

    // Ensure bundled binary is extracted
    let bundled_path = officecli::ensure_extracted(&app_data, &resource_dir)?;

    // Resolve: user path > bundled > system
    let binary = officecli::resolve(&app_data, officecli_path.as_deref())
        .unwrap_or(bundled_path);

    // Set env to suppress officecli batch stdin warning
    let is_batch = args.iter().any(|a| a == "batch");
    let mut cmd = Command::new(&binary);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if is_batch {
        cmd.env("OFFICECLI_BATCH_ALLOW_STDIN_REDIRECT", "1");
    }

    let child = cmd.spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                format!("OfficeCLI 未安装（找不到 '{}'）。请在设置中配置正确路径。", binary.display())
            }
            std::io::ErrorKind::PermissionDenied => {
                format!("OfficeCLI 无执行权限（'{}'）。请检查文件权限。", binary.display())
            }
            _ => format!("无法启动 OfficeCLI: {e}"),
        })?;

    let output = child.wait_with_output().map_err(|e| format!("officecli error: {e}"))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        // If stderr only contains warnings, return stdout as success
        if !stdout.is_empty() && is_only_warnings(&stderr) {
            Ok(stdout.into_owned())
        } else {
            Err(if stderr.is_empty() { stdout.into_owned() } else { stderr.into_owned() })
        }
    }
}

fn is_only_warnings(s: &str) -> bool {
    s.lines().all(|line| {
        let l = line.to_lowercase();
        l.contains("warning") || l.contains("will be ignored") || l.trim().is_empty()
    })
}

// ─── Preview cache ───

#[tauri::command]
fn read_preview_cache(cache_key: String) -> Result<String, String> {
    let cache_dir = std::env::temp_dir().join(".vibe_cache");
    let path = std::path::PathBuf::from(&cache_key);
    // Path traversal protection
    if !path.starts_with(&cache_dir) {
        return Err("Invalid cache key".into());
    }
    std::fs::read_to_string(&path).map_err(|e| format!("Cannot read cache: {e}"))
}

// ─── File commands ───

#[tauri::command]
fn read_file(path: String, max_lines: Option<usize>) -> Result<String, String> {
    let file = std::fs::File::open(&path).map_err(|e| format!("Cannot open {path}: {e}"))?;
    let reader = BufReader::new(file);
    let limit = max_lines.unwrap_or(200);
    let mut lines = Vec::new();

    for (i, line) in reader.lines().enumerate() {
        if i >= limit {
            lines.push(format!("... [truncated at {limit} lines]"));
            break;
        }
        lines.push(line.map_err(|e| format!("Read error: {e}"))?);
    }

    Ok(lines.join("\n"))
}

#[tauri::command]
fn write_file(path: String, content: String) -> Result<(), String> {
    if let Some(parent) = std::path::Path::new(&path).parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create dirs: {e}"))?;
    }
    std::fs::write(&path, &content).map_err(|e| format!("Cannot write {path}: {e}"))
}

#[tauri::command]
fn edit_file(path: String, search: String, replace: String) -> Result<String, String> {
    let content =
        std::fs::read_to_string(&path).map_err(|e| format!("Cannot read {path}: {e}"))?;

    if !content.contains(&search) {
        return Err(format!("Search text not found in {path}"));
    }

    let new_content = content.replacen(&search, &replace, 1);
    std::fs::write(&path, &new_content).map_err(|e| format!("Cannot write {path}: {e}"))?;

    Ok(format!("Edited {path}: replaced 1 occurrence"))
}

// ─── PDF command ───

#[tauri::command]
fn exec_pdf(action: String, file: String, params: Value) -> Result<String, String> {
    match action.as_str() {
        "info" => pdf_info(&file),
        "extract_text" => pdf_extract_text(&file, params),
        "edit_text" => pdf_edit_text(&file, params),
        "reorder" => pdf_reorder(&file, params),
        "delete_pages" => pdf_delete_pages(&file, params),
        "merge" => pdf_merge(params),
        "split" => pdf_split(&file, params),
        "add_watermark" => pdf_watermark(&file, params),
        _ => Err(format!("Unknown PDF action: {action}")),
    }
}

fn parse_page_spec(spec: &str, total: u32) -> Result<Vec<u32>, String> {
    let mut pages = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(range) = part.find('-') {
            let start: u32 = part[..range]
                .parse()
                .map_err(|_| format!("Invalid page number in range: {part}"))?;
            let end: u32 = part[range + 1..]
                .parse()
                .map_err(|_| format!("Invalid page number in range: {part}"))?;
            for p in start..=end.min(total) {
                if p >= 1 {
                    pages.push(p);
                }
            }
        } else {
            let p: u32 = part
                .parse()
                .map_err(|_| format!("Invalid page number: {part}"))?;
            if p >= 1 && p <= total {
                pages.push(p);
            }
        }
    }
    pages.sort();
    pages.dedup();
    Ok(pages)
}

fn pdf_info(file: &str) -> Result<String, String> {
    let doc = LopdfDocument::load(file).map_err(|e| format!("Cannot open PDF: {e}"))?;
    let pages = doc.get_pages();

    let mut meta = HashMap::new();
    meta.insert("page_count".to_string(), json!(pages.len()));
    meta.insert(
        "file".to_string(),
        json!(std::path::Path::new(file)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()),
    );

    // Try to get metadata
    if let Ok(trailer) = doc.trailer.get(b"Info") {
        if let Ok(info_ref) = trailer.as_reference() {
            if let Ok(info_obj) = doc.get_object(info_ref) {
                if let Ok(info_dict) = info_obj.as_dict() {
                    for key in &["Title", "Author", "Subject", "Creator", "Producer"] {
                        if let Ok(val_obj) = info_dict.get(key.as_bytes()) {
                            if let Ok(val_string) = val_obj.as_string() {
                                meta.insert(key.to_string(), json!(val_string.to_string()));
                            } else if let Ok(val_bytes) = val_obj.as_str() {
                                meta.insert(key.to_string(), json!(String::from_utf8_lossy(val_bytes).to_string()));
                            }
                        }
                    }
                }
            }
        }
    }

    // File size
    if let Ok(metadata) = std::fs::metadata(file) {
        meta.insert("file_size_bytes".to_string(), json!(metadata.len()));
    }

    Ok(json!({ "success": true, "data": meta }).to_string())
}

fn pdf_extract_text(file: &str, params: Value) -> Result<String, String> {
    let doc = LopdfDocument::load(file).map_err(|e| format!("Cannot open PDF: {e}"))?;
    let total_pages = doc.get_pages().len() as u32;

    let pages_to_extract = if let Some(pages_spec) = params["pages"].as_str() {
        parse_page_spec(pages_spec, total_pages)?
    } else {
        (1..=total_pages).collect()
    };

    let full_text = pdf_extract::extract_text(file).map_err(|e| format!("Extract failed: {e}"))?;

    // pdf-extract returns all text; we approximate page splitting by line count
    // For a simple approach, return the full text with a page count header
    let lines: Vec<&str> = full_text.lines().collect();
    let approx_lines_per_page = if total_pages > 0 && !lines.is_empty() {
        lines.len() / total_pages as usize
    } else {
        50
    };

    let mut result_parts = Vec::new();
    for &page_num in &pages_to_extract {
        let start = ((page_num - 1) as usize) * approx_lines_per_page;
        let end = (page_num as usize) * approx_lines_per_page;
        let page_text = if start < lines.len() {
            lines[start..end.min(lines.len())].join("\n")
        } else {
            String::new()
        };
        if !page_text.trim().is_empty() {
            result_parts.push(format!("--- Page {} ---\n{}", page_num, page_text));
        }
    }

    Ok(json!({
        "success": true,
        "data": {
            "pages_extracted": pages_to_extract.len(),
            "text": result_parts.join("\n\n")
        }
    }).to_string())
}

fn pdf_edit_text(file: &str, params: Value) -> Result<String, String> {
    let search = params["search"]
        .as_str()
        .ok_or("Missing 'search' parameter")?;
    let replace = params["replace"]
        .as_str()
        .ok_or("Missing 'replace' parameter")?;

    let mut doc = LopdfDocument::load(file).map_err(|e| format!("Cannot open PDF: {e}"))?;
    let pages = doc.get_pages();
    let total_pages = pages.len() as u32;

    let pages_to_edit = if let Some(pages_spec) = params["pages"].as_str() {
        parse_page_spec(pages_spec, total_pages)?
    } else {
        (1..=total_pages).collect()
    };

    let mut replacements = 0u32;
    for page_num in pages_to_edit {
        let page_id = pages.get(&(page_num as u32));
        if let Some(&page_id) = page_id {
            if let Ok(page) = doc.get_object(page_id) {
                if let Ok(stream) = page.as_stream() {
                    if let Ok(content) = stream.decompressed_content() {
                        let content_str = String::from_utf8_lossy(&content);
                        if content_str.contains(search) {
                            let new_content = content_str.replace(search, replace);
                            // Note: this is a simplified approach; real PDF text editing
                            // is complex due to font encoding. For best results, use
                            // on PDFs with simple text encoding.
                            let new_bytes = new_content.into_bytes();
                            if let Ok(page_dict) = doc.get_object_mut(page_id) {
                                if let Ok(stream_mut) = page_dict.as_stream_mut() {
                                    stream_mut.set_content(new_bytes);
                                    let _ = stream_mut.compress();
                                    replacements += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    doc.save(file).map_err(|e| format!("Cannot save PDF: {e}"))?;

    Ok(json!({
        "success": true,
        "data": { "replacements": replacements }
    }).to_string())
}

fn pdf_reorder(file: &str, params: Value) -> Result<String, String> {
    let order = params["order"]
        .as_str()
        .ok_or("Missing 'order' parameter (e.g. '3,1,2,4')")?;

    let doc = LopdfDocument::load(file).map_err(|e| format!("Cannot open PDF: {e}"))?;
    let pages = doc.get_pages();
    let total = pages.len() as u32;
    let new_order = parse_page_spec(order, total)?;

    if new_order.len() != total as usize {
        return Err(format!(
            "Reorder must include all {} pages, got {}",
            total,
            new_order.len()
        ));
    }

    // Build page ID lookup from original doc
    let page_ids: Vec<(u32, lopdf::ObjectId)> = pages.into_iter().collect();

    let mut doc = LopdfDocument::load(file).map_err(|e| format!("Cannot open PDF: {e}"))?;
    // Update the Pages object with new order
    let pages_obj_id = doc.catalog().and_then(|cat| cat.get(b"Pages").and_then(|p| p.as_reference()));
    if let Ok(pages_id) = pages_obj_id {
        if let Ok(pages_obj) = doc.get_object_mut(pages_id) {
            if let Ok(pages_dict) = pages_obj.as_dict_mut() {
                let kids: Vec<lopdf::Object> = new_order.iter().filter_map(|&p| {
                    page_ids.iter().find(|(n, _)| *n == p).map(|(_, id)| lopdf::Object::Reference(*id))
                }).collect();
                pages_dict.set(b"Kids", lopdf::Object::Array(kids));
            }
        }
    }

    doc.save(file).map_err(|e| format!("Cannot save PDF: {e}"))?;

    Ok(json!({
        "success": true,
        "data": { "new_order": order }
    }).to_string())
}

fn pdf_delete_pages(file: &str, params: Value) -> Result<String, String> {
    let pages_spec = params["pages"]
        .as_str()
        .ok_or("Missing 'pages' parameter (e.g. '2,5-7')")?;

    let mut doc = LopdfDocument::load(file).map_err(|e| format!("Cannot open PDF: {e}"))?;
    let pages = doc.get_pages();
    let total = pages.len() as u32;
    let pages_to_delete = parse_page_spec(pages_spec, total)?;

    if pages_to_delete.len() >= total as usize {
        return Err("Cannot delete all pages".to_string());
    }

    doc.delete_pages(&pages_to_delete);

    doc.save(file).map_err(|e| format!("Cannot save PDF: {e}"))?;

    Ok(json!({
        "success": true,
        "data": {
            "deleted_pages": pages_spec,
            "remaining_pages": total as usize - pages_to_delete.len()
        }
    }).to_string())
}

fn pdf_merge(params: Value) -> Result<String, String> {
    let files = params["files"]
        .as_array()
        .ok_or("Missing 'files' parameter (array of PDF paths)")?;
    let output = params["output"]
        .as_str()
        .ok_or("Missing 'output' parameter")?;

    if files.is_empty() {
        return Err("No files to merge".to_string());
    }

    let first_path = files[0]
        .as_str()
        .ok_or("Invalid file path in files[0]")?;
    let mut doc = LopdfDocument::load(first_path).map_err(|e| format!("Cannot open {first_path}: {e}"))?;

    for file_val in files.iter().skip(1) {
        let path = file_val.as_str().ok_or("Invalid file path in files")?;
        let mut other = LopdfDocument::load(path).map_err(|e| format!("Cannot open {path}: {e}"))?;

        // Collect page count before renumbering
        let other_page_count = other.get_pages().len();

        // Renumber other's objects to avoid collision with doc
        let max_id = doc.max_id;
        other.renumber_objects_with(max_id + 1);

        // Get renumbered page IDs
        let other_page_ids: Vec<lopdf::ObjectId> = other.get_pages().values().copied().collect();

        // Copy objects from other into doc
        for (id, obj) in other.objects {
            doc.objects.insert(id, obj);
        }
        doc.max_id = doc.max_id.max(other.max_id);

        // Append other's page references to doc's page tree
        let doc_catalog = doc.catalog().map_err(|e| format!("Cannot get doc catalog: {e}"))?;
        let doc_pages_id = doc_catalog
            .get(b"Pages")
            .and_then(|p| p.as_reference())
            .map_err(|e| format!("Cannot get doc Pages ref: {e}"))?;

        if let Ok(pages_dict) = doc.get_object_mut(doc_pages_id) {
            if let Ok(dict) = pages_dict.as_dict_mut() {
                if let Ok(kids_obj) = dict.get_mut(b"Kids") {
                    if let Ok(kids_array) = kids_obj.as_array_mut() {
                        for page_id in &other_page_ids {
                            kids_array.push(lopdf::Object::Reference(*page_id));
                        }
                    }
                }
                // Update Count
                if let Ok(count) = dict.get(b"Count").and_then(|c| c.as_i64()) {
                    dict.set("Count", lopdf::Object::Integer(count + other_page_count as i64));
                }
            }
        }
    }

    if let Some(parent) = std::path::Path::new(output).parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create output dir: {e}"))?;
    }
    doc.save(output).map_err(|e| format!("Cannot save merged PDF: {e}"))?;

    Ok(json!({
        "success": true,
        "data": {
            "merged_count": files.len(),
            "output": output
        }
    }).to_string())
}

fn pdf_split(file: &str, params: Value) -> Result<String, String> {
    let ranges = params["ranges"]
        .as_str()
        .ok_or("Missing 'ranges' parameter (e.g. '1-3,4-6')")?;
    let output_dir = params["output_dir"]
        .as_str()
        .ok_or("Missing 'output_dir' parameter")?;

    let doc = LopdfDocument::load(file).map_err(|e| format!("Cannot open PDF: {e}"))?;
    let total = doc.get_pages().len() as u32;

    std::fs::create_dir_all(output_dir)
        .map_err(|e| format!("Cannot create output dir: {e}"))?;

    let stem = std::path::Path::new(file)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();

    let mut output_files = Vec::new();
    for (i, range) in ranges.split(',').enumerate() {
        let range_pages = parse_page_spec(range.trim(), total)?;
        if range_pages.is_empty() {
            continue;
        }

        let mut new_doc = LopdfDocument::load(file)
            .map_err(|e| format!("Cannot reload PDF for split: {e}"))?;

        // Delete pages NOT in this range
        let pages_to_delete: Vec<u32> = (1..=total)
            .filter(|p| !range_pages.contains(p))
            .collect();
        if !pages_to_delete.is_empty() {
            new_doc.delete_pages(&pages_to_delete);
        }

        let out_path = format!("{}/{}_part{}.pdf", output_dir, stem, i + 1);
        new_doc
            .save(&out_path)
            .map_err(|e| format!("Cannot save split PDF: {e}"))?;
        output_files.push(out_path);
    }

    Ok(json!({
        "success": true,
        "data": {
            "parts": output_files.len(),
            "files": output_files
        }
    }).to_string())
}

fn pdf_watermark(file: &str, params: Value) -> Result<String, String> {
    let text = params["text"]
        .as_str()
        .ok_or("Missing 'text' parameter")?;
    let opacity = params["opacity"].as_f64().unwrap_or(0.15);
    let rotation = params["rotation"].as_f64().unwrap_or(45.0);

    let mut doc = LopdfDocument::load(file).map_err(|e| format!("Cannot open PDF: {e}"))?;
    let pages = doc.get_pages();
    let total_pages = pages.len();

    for (_, &page_id) in pages.iter() {
        // Build watermark content stream
        let content = format!(
            "q\n/GS1 gs\nBT\n/F1 48 Tf\n{} {} {} rg\n{} 0 0 {} 300 400 Tm\n({}) Tj\nET\nQ",
            200, 200, 200, // gray color
            rotation,
            1.0,
            text.replace('(', "\\(").replace(')', "\\)")
        );

        if let Ok(page_obj) = doc.get_object_mut(page_id) {
            if let Ok(stream) = page_obj.as_stream_mut() {
                let mut existing = stream.content.to_vec();
                existing.extend_from_slice(content.as_bytes());
                stream.set_content(existing);
                let _ = stream.compress();
            }
        }
    }

    doc.save(file).map_err(|e| format!("Cannot save PDF: {e}"))?;

    Ok(json!({
        "success": true,
        "data": {
            "watermark": text,
            "opacity": opacity,
            "pages_affected": total_pages
        }
    }).to_string())
}

// ─── Shell commands ───

#[tauri::command]
fn resolve_document_path(path: String) -> Result<String, String> {
    let p = std::path::PathBuf::from(&path);
    if p.is_absolute() && p.exists() {
        return p.canonicalize()
            .map(|c| c.to_string_lossy().to_string())
            .map_err(|e| e.to_string());
    }

    let mut roots: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.to_path_buf());
            if let Some(target) = dir.parent() {
                if let Some(ws) = target.parent() {
                    roots.push(ws.to_path_buf());
                }
            }
        }
    }

    for root in roots {
        let candidate = root.join(&path);
        if candidate.exists() {
            return candidate
                .canonicalize()
                .map(|c| c.to_string_lossy().to_string())
                .map_err(|e| e.to_string());
        }
    }

    Err(format!("找不到文件: {path}"))
}

#[tauri::command]
fn open_file(path: String) -> Result<(), String> {
    open::that(&path).map_err(|e| format!("Cannot open {path}: {e}"))
}

#[tauri::command]
fn reveal_file(path: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["-R", &path])
            .spawn()
            .map_err(|e| format!("Cannot reveal {path}: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .args(["/select,", &path])
            .spawn()
            .map_err(|e| format!("Cannot reveal {path}: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(std::path::Path::new(&path).parent().unwrap_or(std::path::Path::new(".")))
            .spawn()
            .map_err(|e| format!("Cannot reveal {path}: {e}"))?;
        Ok(())
    }
}

#[tauri::command]
fn view_office_outline(app: tauri::AppHandle, path: String, officecli_path: Option<String>) -> Result<String, String> {
    let resource_dir = app.path().resource_dir()
        .map_err(|e| format!("无法获取资源目录: {e}"))?;
    let app_data = app.path().app_data_dir()
        .map_err(|e| format!("无法获取数据目录: {e}"))?;

    let bundled_path = officecli::ensure_extracted(&app_data, &resource_dir)?;
    let binary = officecli::resolve(&app_data, officecli_path.as_deref())
        .unwrap_or(bundled_path);

    let args = vec![
        "view".to_string(),
        path,
        "outline".to_string(),
        "--json".to_string(),
    ];

    let output = Command::new(&binary)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("无法启动 OfficeCLI: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(if stderr.is_empty() {
            String::from_utf8_lossy(&output.stdout).into_owned()
        } else {
            stderr.into_owned()
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[tauri::command]
fn preview_office(app: tauri::AppHandle, path: String, officecli_path: Option<String>) -> Result<String, String> {
    let resource_dir = app.path().resource_dir()
        .map_err(|e| format!("无法获取资源目录: {e}"))?;
    let app_data = app.path().app_data_dir()
        .map_err(|e| format!("无法获取数据目录: {e}"))?;

    let bundled_path = officecli::ensure_extracted(&app_data, &resource_dir)?;
    let binary = officecli::resolve(&app_data, officecli_path.as_deref())
        .unwrap_or(bundled_path);

    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    let is_pptx = ext == "pptx" || ext == "ppt";

    // Create temp output path
    let tmp_dir = std::env::temp_dir().join("vibeoffice-preview");
    std::fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("Cannot create temp dir: {e}"))?;
    let out_path = tmp_dir.join(format!("preview-{}.png", std::process::id()));

    let mut args = vec![
        "view".to_string(),
        path.clone(),
        "screenshot".to_string(),
        "--out".to_string(),
        out_path.to_string_lossy().into_owned(),
        "--screenshot-width".to_string(),
        "1200".to_string(),
    ];

    if is_pptx {
        args.push("--grid".to_string());
        args.push("3".to_string());
    }

    let output = Command::new(&binary)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("无法启动 OfficeCLI: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(if stderr.is_empty() {
            String::from_utf8_lossy(&output.stdout).into_owned()
        } else {
            stderr.into_owned()
        });
    }

    if out_path.exists() {
        Ok(out_path.to_string_lossy().into_owned())
    } else {
        Err("截图生成失败：输出文件不存在".to_string())
    }
}

// ─── Session persistence commands ────

#[tauri::command]
fn session_list(
    store: tauri::State<'_, session_store::SessionStore>,
) -> Result<Vec<session_store::SessionInfo>, String> {
    store.list_sessions().map_err(|e| e.to_string())
}

#[tauri::command]
fn session_create(
    store: tauri::State<'_, session_store::SessionStore>,
) -> Result<session_store::SessionInfo, String> {
    let id = uuid::Uuid::new_v4().to_string();
    store
        .create_session(&id, "新任务")
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn session_delete(
    store: tauri::State<'_, session_store::SessionStore>,
    session_id: String,
) -> Result<(), String> {
    store.delete_session(&session_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn session_rename(
    store: tauri::State<'_, session_store::SessionStore>,
    session_id: String,
    title: String,
) -> Result<(), String> {
    store
        .rename_session(&session_id, &title)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn session_messages(
    store: tauri::State<'_, session_store::SessionStore>,
    session_id: String,
) -> Result<Vec<session_store::StoredMessage>, String> {
    store.get_messages(&session_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn session_append_message(
    store: tauri::State<'_, session_store::SessionStore>,
    session_id: String,
    id: String,
    role: String,
    content: String,
    timestamp: i64,
    tool_calls_json: Option<String>,
) -> Result<(), String> {
    let msg = session_store::StoredMessage {
        id,
        role,
        content,
        timestamp,
        tool_calls_json,
    };
    store
        .append_message(&session_id, &msg)
        .map_err(|e| e.to_string())
}

// ─── Template commands ────

#[tauri::command]
fn template_list(app: tauri::AppHandle) -> Result<String, String> {
    let index = load_template_index(&app)?;
    Ok(index)
}

#[tauri::command]
fn template_load(app: tauri::AppHandle, template_id: String) -> Result<String, String> {
    let resource_dir = app.path().resource_dir()
        .map_err(|e| format!("Cannot get resource dir: {e}"))?;
    let templates_dir = resource_dir.join("templates");

    let index_str = std::fs::read_to_string(templates_dir.join("index.json"))
        .map_err(|e| format!("Cannot read template index: {e}"))?;
    let index: serde_json::Value = serde_json::from_str(&index_str)
        .map_err(|e| format!("Invalid template index: {e}"))?;

    let file_name = index["templates"]
        .as_array()
        .and_then(|templates| {
            templates.iter().find(|t| t["id"].as_str() == Some(&template_id))
        })
        .and_then(|t| t["file"].as_str())
        .ok_or_else(|| format!("Template not found: {template_id}"))?
        .to_string();

    let template_str = std::fs::read_to_string(templates_dir.join(&file_name))
        .map_err(|e| format!("Cannot read template {file_name}: {e}"))?;

    Ok(template_str)
}

#[tauri::command]
fn template_match(app: tauri::AppHandle, query: String) -> Result<String, String> {
    let resource_dir = app.path().resource_dir()
        .map_err(|e| format!("Cannot get resource dir: {e}"))?;
    let templates_dir = resource_dir.join("templates");

    let index_str = std::fs::read_to_string(templates_dir.join("index.json"))
        .map_err(|e| format!("Cannot read template index: {e}"))?;
    let index: serde_json::Value = serde_json::from_str(&index_str)
        .map_err(|e| format!("Invalid template index: {e}"))?;

    let query_lower = query.to_lowercase();
    let mut matches: Vec<(usize, &serde_json::Value)> = Vec::new();

    if let Some(templates) = index["templates"].as_array() {
        for tpl in templates {
            let mut score = 0usize;
            if let Some(keywords) = tpl["keywords"].as_array() {
                for kw in keywords {
                    if let Some(k) = kw.as_str() {
                        if query_lower.contains(&k.to_lowercase()) {
                            score += 2;
                        }
                    }
                }
            }
            if let Some(name) = tpl["name"].as_str() {
                if query_lower.contains(&name.to_lowercase()) {
                    score += 3;
                }
            }
            if let Some(doc_type) = tpl["doc_type"].as_str() {
                if query_lower.contains(doc_type) {
                    score += 1;
                }
            }
            if score > 0 {
                matches.push((score, tpl));
            }
        }
    }

    matches.sort_by(|a, b| b.0.cmp(&a.0));
    let top: Vec<&serde_json::Value> = matches.iter().take(3).map(|(_, v)| *v).collect();
    Ok(serde_json::to_string(&top).unwrap_or_else(|_| "[]".into()))
}

fn load_template_index(app: &tauri::AppHandle) -> Result<String, String> {
    let resource_dir = app.path().resource_dir()
        .map_err(|e| format!("Cannot get resource dir: {e}"))?;
    std::fs::read_to_string(resource_dir.join("templates").join("index.json"))
        .map_err(|e| format!("Cannot read template index: {e}"))
}

// ─── App entry ────

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(gateway::ProcessManager::new())
        .setup(|app| {
            // Open devtools in debug mode
            #[cfg(debug_assertions)]
            {
                let window = app.get_webview_window("main").unwrap();
                window.open_devtools();
            }

            // Initialize SQLite session store
            let app_data_dir = app
                .path()
                .app_data_dir()
                .expect("failed to resolve app data dir");
            match session_store::SessionStore::open(&app_data_dir) {
                Ok(store) => {
                    app.manage(store);
                    tracing::info!("Session store opened at {:?}", app_data_dir);
                }
                Err(e) => {
                    tracing::error!("Failed to open session store: {}. Sessions will not persist.", e);
                }
            }

            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let pm = app_handle.state::<gateway::ProcessManager>();
                pm.set_app_handle(app_handle.clone()).await;
                match crate::officecli::resolve_for_app(&app_handle, None) {
                    Ok(path) => pm.set_officecli_path(path).await,
                    Err(e) => tracing::error!("OfficeCLI not found: {}", e),
                }
                let binaries_dir = resolve_child_binaries_dir();
                if let Err(e) = pm.spawn_all(&binaries_dir).await {
                    tracing::error!("Failed to spawn child processes: {}. Falling back to direct mode.", e);
                } else {
                    tracing::info!("All child processes spawned successfully");
                    if let Err(e) = app_handle.emit("gateway:ready", ()) {
                        tracing::warn!("Failed to emit gateway:ready: {}", e);
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Fallback: direct-mode commands (used when child processes are unavailable)
            exec_officecli,
            read_file,
            write_file,
            edit_file,
            exec_pdf,
            open_file,
            reveal_file,
            resolve_document_path,
            preview_office,
            view_office_outline,
            read_preview_cache,
            // Primary: multi-process gateway commands
            gateway::agent_chat,
            gateway::agent_stop,
            gateway::agent_reply,
            gateway::agent_set_mode,
            gateway::preview_open,
            gateway::preview_close,
            gateway::preview_page,
            gateway::preview_edit,
            gateway::preview_ai_format,
            gateway::preview_select,
            gateway::preview_refresh,
            // Template commands
            template_list,
            template_load,
            template_match,
            // Session persistence commands
            session_list,
            session_create,
            session_delete,
            session_rename,
            session_messages,
            session_append_message,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Resolve directory containing child process binaries
fn resolve_child_binaries_dir() -> PathBuf {
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };

    // In development: look for cargo target/{debug|release}
    let dev_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("target")
        .join(profile);
    if dev_path.join("vibe-executor").exists() || dev_path.join("vibe-executor.exe").exists() {
        return dev_path;
    }

    // In production: binaries bundled via externalBin sit next to the main executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.to_path_buf();
        }
    }

    dev_path
}
