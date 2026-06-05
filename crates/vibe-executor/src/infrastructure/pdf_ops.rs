//! PDF operations (ported from gateway legacy implementation).

use lopdf::Document as LopdfDocument;
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn exec(action: &str, file: &str, params: Value) -> Result<String, String> {
    match action {
        "info" => pdf_info(file),
        "extract_text" => pdf_extract_text(file, params),
        "edit_text" => pdf_edit_text(file, params),
        "reorder" => pdf_reorder(file, params),
        "delete_pages" => pdf_delete_pages(file, params),
        "merge" => pdf_merge(params),
        "split" => pdf_split(file, params),
        "add_watermark" => pdf_watermark(file, params),
        other => Err(format!("Unknown PDF action: {other}")),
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
            if (1..=total).contains(&p) {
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

    if let Ok(trailer) = doc.trailer.get(b"Info") {
        if let Ok(info_ref) = trailer.as_reference() {
            if let Ok(info_obj) = doc.get_object(info_ref) {
                if let Ok(info_dict) = info_obj.as_dict() {
                    for key in &["Title", "Author", "Subject", "Creator", "Producer"] {
                        if let Ok(val_obj) = info_dict.get(key.as_bytes()) {
                            if let Ok(val_string) = val_obj.as_string() {
                                meta.insert(key.to_string(), json!(val_string.to_string()));
                            } else if let Ok(val_bytes) = val_obj.as_str() {
                                meta.insert(
                                    key.to_string(),
                                    json!(String::from_utf8_lossy(val_bytes).to_string()),
                                );
                            }
                        }
                    }
                }
            }
        }
    }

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

    let full_text =
        pdf_extract::extract_text(file).map_err(|e| format!("Extract failed: {e}"))?;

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
            result_parts.push(format!("--- Page {page_num} ---\n{page_text}"));
        }
    }

    Ok(json!({
        "success": true,
        "data": {
            "pages_extracted": pages_to_extract.len(),
            "text": result_parts.join("\n\n")
        }
    })
    .to_string())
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
        let page_id = pages.get(&page_num);
        if let Some(&page_id) = page_id {
            if let Ok(page) = doc.get_object(page_id) {
                if let Ok(stream) = page.as_stream() {
                    if let Ok(content) = stream.decompressed_content() {
                        let content_str = String::from_utf8_lossy(&content);
                        if content_str.contains(search) {
                            let new_content = content_str.replace(search, replace);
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
    })
    .to_string())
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
            "Reorder must include all {total} pages, got {}",
            new_order.len()
        ));
    }

    let page_ids: Vec<(u32, lopdf::ObjectId)> = pages.into_iter().collect();

    let mut doc = LopdfDocument::load(file).map_err(|e| format!("Cannot open PDF: {e}"))?;
    let pages_obj_id = doc
        .catalog()
        .and_then(|cat| cat.get(b"Pages").and_then(|p| p.as_reference()));
    if let Ok(pages_id) = pages_obj_id {
        if let Ok(pages_obj) = doc.get_object_mut(pages_id) {
            if let Ok(pages_dict) = pages_obj.as_dict_mut() {
                let kids: Vec<lopdf::Object> = new_order
                    .iter()
                    .filter_map(|&p| {
                        page_ids
                            .iter()
                            .find(|(n, _)| *n == p)
                            .map(|(_, id)| lopdf::Object::Reference(*id))
                    })
                    .collect();
                pages_dict.set(b"Kids", lopdf::Object::Array(kids));
            }
        }
    }

    doc.save(file).map_err(|e| format!("Cannot save PDF: {e}"))?;

    Ok(json!({
        "success": true,
        "data": { "new_order": order }
    })
    .to_string())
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
    })
    .to_string())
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
    let mut doc =
        LopdfDocument::load(first_path).map_err(|e| format!("Cannot open {first_path}: {e}"))?;

    for file_val in files.iter().skip(1) {
        let path = file_val.as_str().ok_or("Invalid file path in files")?;
        let mut other = LopdfDocument::load(path).map_err(|e| format!("Cannot open {path}: {e}"))?;

        let other_page_count = other.get_pages().len();
        let max_id = doc.max_id;
        other.renumber_objects_with(max_id + 1);

        let other_page_ids: Vec<lopdf::ObjectId> = other.get_pages().values().copied().collect();

        for (id, obj) in other.objects {
            doc.objects.insert(id, obj);
        }
        doc.max_id = doc.max_id.max(other.max_id);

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
                if let Ok(count) = dict.get(b"Count").and_then(|c| c.as_i64()) {
                    dict.set("Count", lopdf::Object::Integer(count + other_page_count as i64));
                }
            }
        }
    }

    if let Some(parent) = std::path::Path::new(output).parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create output dir: {e}"))?;
    }
    doc.save(output)
        .map_err(|e| format!("Cannot save merged PDF: {e}"))?;

    Ok(json!({
        "success": true,
        "data": {
            "merged_count": files.len(),
            "output": output
        }
    })
    .to_string())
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

        let mut new_doc =
            LopdfDocument::load(file).map_err(|e| format!("Cannot reload PDF for split: {e}"))?;

        let pages_to_delete: Vec<u32> = (1..=total)
            .filter(|p| !range_pages.contains(p))
            .collect();
        if !pages_to_delete.is_empty() {
            new_doc.delete_pages(&pages_to_delete);
        }

        let out_path = format!("{output_dir}/{stem}_part{}.pdf", i + 1);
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
    })
    .to_string())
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
        let content = format!(
            "q\n/GS1 gs\nBT\n/F1 48 Tf\n200 200 200 rg\n{} 0 0 {} 300 400 Tm\n({}) Tj\nET\nQ",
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
    })
    .to_string())
}
