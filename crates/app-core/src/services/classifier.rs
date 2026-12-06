use url::Url;

use crate::models::ClipKind;

/// Result of classifying a copied text snippet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextClassification {
    pub kind: ClipKind,
    pub language_hint: Option<String>,
    pub title: String,
}

/// Automatically classifies copied text as a URL, Code snippet, or plain Text.
pub fn classify_text(raw: &str) -> TextClassification {
    let trimmed = raw.trim();
    let title = derive_title(trimmed);

    if is_url(trimmed) {
        return TextClassification {
            kind: ClipKind::Url,
            language_hint: None,
            title,
        };
    }

    if let Some(lang) = detect_code_language(trimmed) {
        return TextClassification {
            kind: ClipKind::Code,
            language_hint: Some(lang),
            title,
        };
    }

    TextClassification {
        kind: ClipKind::Text,
        language_hint: None,
        title,
    }
}

fn derive_title(trimmed: &str) -> String {
    let first_line = trimmed
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("Empty clip")
        .trim();

    let mut chars = first_line.chars();
    let preview: String = chars.by_ref().take(72).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

fn is_url(trimmed: &str) -> bool {
    if trimmed.contains(char::is_whitespace) {
        return false;
    }
    match Url::parse(trimmed) {
        Ok(parsed) => {
            matches!(
                parsed.scheme(),
                "http" | "https" | "ftp" | "ws" | "wss" | "ssh" | "file"
            ) && (parsed.has_host() || parsed.scheme() == "file")
        }
        Err(_) => false,
    }
}

fn detect_code_language(trimmed: &str) -> Option<String> {
    // JSON object or array
    if ((trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']')))
        && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
    {
        return Some("json".to_string());
    }

    // HTML / XML
    if trimmed.starts_with('<') && trimmed.ends_with('>') && trimmed.contains("</") {
        return Some("html".to_string());
    }

    // SQL
    let upper = trimmed.to_ascii_uppercase();
    if (upper.starts_with("SELECT ") && upper.contains(" FROM "))
        || upper.starts_with("INSERT INTO ")
        || upper.starts_with("CREATE TABLE ")
        || (upper.starts_with("UPDATE ") && upper.contains(" SET "))
    {
        return Some("sql".to_string());
    }

    // Rust
    if trimmed.contains("fn ")
        && (trimmed.contains("let ") || trimmed.contains("impl ") || trimmed.contains("pub fn "))
        || trimmed.contains("use std::")
        || trimmed.contains("#[derive(")
    {
        return Some("rust".to_string());
    }

    // TypeScript / JavaScript
    if trimmed.contains("const ")
        || trimmed.contains("import ") && trimmed.contains(" from ")
        || trimmed.contains("export function ")
        || trimmed.contains("interface ")
        || trimmed.contains("=> {")
    {
        return Some("typescript".to_string());
    }

    // Python
    if trimmed.starts_with("def ")
        || trimmed.starts_with("class ")
        || (trimmed.contains("def ") && trimmed.contains("):"))
        || trimmed.starts_with("import ")
    {
        return Some("python".to_string());
    }

    // Shell / Bash
    if trimmed.starts_with("#!/bin/")
        || trimmed.starts_with("cargo ")
        || trimmed.starts_with("npm ")
        || trimmed.starts_with("git ")
        || trimmed.starts_with("docker ")
    {
        return Some("shell".to_string());
    }

    // Generic multi-line code heuristic: braces + semicolons/arrows/indentation
    let line_count = trimmed.lines().count();
    if line_count >= 2 {
        let code_signals = [
            trimmed.contains('{') && trimmed.contains('}'),
            trimmed.contains("=>"),
            trimmed.contains("::"),
            trimmed.contains("();"),
            trimmed.contains("return "),
        ]
        .into_iter()
        .filter(|&b| b)
        .count();

        if code_signals >= 2 {
            return Some("code".to_string());
        }
    }

    None
}
