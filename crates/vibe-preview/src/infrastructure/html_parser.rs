use scraper::{Html, Selector};
use vibe_protocol::domain::{BBox, ElemType, ElementInfo};

/// Parses OfficeCLI HTML output and injects interactive data attributes
pub struct HtmlParser;

impl HtmlParser {
    /// Parse raw HTML and annotate with data-path attributes for interactivity
    pub fn parse_and_annotate(raw_html: &str) -> AnnotatedResult {
        let doc = Html::parse_document(raw_html);
        let mut elements: Vec<ElementInfo> = Vec::new();
        let mut annotated_html = raw_html.to_string();

        // Select elements that look interactive based on OfficeCLI output patterns
        let selector = Selector::parse(
            "[class*='shape'], [class*='text-box'], [class*='cell'], \
             [class*='paragraph'], [class*='title'], [class*='slide-']"
        ).unwrap_or_else(|_| Selector::parse("*").unwrap());

        for (idx, element) in doc.select(&selector).enumerate() {
            let elem_path = Self::extract_path(&element, idx);
            let elem_type = Self::detect_type(&element);
            let text_content = element.text().collect::<Vec<_>>().join("");
            let editable = matches!(elem_type, ElemType::Text | ElemType::Cell | ElemType::Title);

            elements.push(ElementInfo {
                path: elem_path.clone(),
                element_type: elem_type,
                editable,
                bbox: None,
                current_value: if editable { Some(text_content) } else { None },
                properties: Self::extract_style_props(&element),
            });

            // Inject data attributes into the HTML
            let old_tag = Self::get_opening_tag_str(&element);
            if !old_tag.is_empty() {
                let inject = format!(
                    " data-path=\"{}\" data-type=\"{:?}\" data-editable=\"{}\" data-idx=\"{}\"",
                    elem_path, elem_type, editable, idx
                );
                if let Some(pos) = annotated_html.find(&old_tag) {
                    let close_pos = pos + old_tag.len() - 1; // position of '>'
                    annotated_html.insert_str(close_pos, &inject);
                }
            }
        }

        AnnotatedResult {
            html: annotated_html,
            elements,
        }
    }

    fn extract_path(element: &scraper::ElementRef, fallback_idx: usize) -> String {
        if let Some(id) = element.value().attr("id") {
            if id.starts_with('/') {
                return id.to_string();
            }
        }
        if let Some(class) = element.value().attr("class") {
            if let Some(path) = Self::class_to_path(class) {
                return path;
            }
        }
        format!("/element[{}]", fallback_idx + 1)
    }

    fn class_to_path(class: &str) -> Option<String> {
        let parts: Vec<&str> = class.split(|c: char| c == '-' || c == ' ')
            .filter(|s| !s.is_empty())
            .collect();

        if parts.len() >= 4 && parts[0] == "slide" {
            let slide_num = parts[1].parse::<usize>().ok()?;
            let elem_type = parts[2];
            let elem_num = parts[3].parse::<usize>().ok()?;
            Some(format!("/slide[{}]/{}[{}]", slide_num, elem_type, elem_num))
        } else {
            None
        }
    }

    fn detect_type(element: &scraper::ElementRef) -> ElemType {
        let class = element.value().attr("class").unwrap_or("");
        let tag = element.value().name();

        if class.contains("title") || class.contains("heading") {
            ElemType::Title
        } else if class.contains("text") || tag == "p" || tag == "span" {
            ElemType::Text
        } else if class.contains("image") || tag == "img" {
            ElemType::Image
        } else if class.contains("table") || tag == "table" {
            ElemType::Table
        } else if class.contains("cell") || tag == "td" || tag == "th" {
            ElemType::Cell
        } else {
            ElemType::Shape
        }
    }

    fn extract_style_props(
        element: &scraper::ElementRef,
    ) -> std::collections::HashMap<String, String> {
        let mut props = std::collections::HashMap::new();
        if let Some(style) = element.value().attr("style") {
            for part in style.split(';') {
                let kv: Vec<&str> = part.splitn(2, ':').collect();
                if kv.len() == 2 {
                    props.insert(kv[0].trim().to_string(), kv[1].trim().to_string());
                }
            }
        }
        props
    }

    fn get_opening_tag_str(element: &scraper::ElementRef) -> String {
        let html = element.html();
        match html.find('>') {
            Some(pos) => html[..=pos].to_string(),
            None => String::new(),
        }
    }
}

pub struct AnnotatedResult {
    pub html: String,
    pub elements: Vec<ElementInfo>,
}
