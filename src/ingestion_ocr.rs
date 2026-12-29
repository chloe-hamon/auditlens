use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command;
use tokio::time::timeout;

const CACHE_VERSION: u8 = 4;
const TOOL_TIMEOUT: Duration = Duration::from_secs(60);
const OCR_DPI: &str = "300";
const OCR_LANGUAGE: &str = "fra";
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "tif", "tiff"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedDocument {
    pub file_name: String,
    pub sha256: String,
    pub ocr_used: bool,
    pub ocr_pages: Vec<usize>,
    pub extraction_method: String,
    pub extraction_tools: Vec<String>,
    pub pages: Vec<String>,
    pub(crate) page_text_sha256: String,
    pub(crate) cache_version: u8,
}

pub fn compute_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub fn is_supported_image_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| {
                IMAGE_EXTENSIONS
                    .iter()
                    .any(|ok| ext.eq_ignore_ascii_case(ok))
            })
            .unwrap_or(false)
}

pub async fn ingest_with_cache(
    file_path: &Path,
    cache_dir: &Path,
) -> Result<(CachedDocument, bool), Box<dyn std::error::Error>> {
    fs::create_dir_all(cache_dir)?;

    let file_name = file_path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "document_inconnu".to_string());

    if file_path.is_dir() {
        return ingest_image_directory(file_path, &file_name, cache_dir).await;
    }
    if !file_path.exists() {
        return Err(format!("Fichier introuvable : {}", file_path.display()).into());
    }

    let bytes = fs::read(file_path)?;
    let hash = compute_sha256(&bytes);
    let cache_file = cache_dir.join(format!("v{CACHE_VERSION}-{hash}.json"));

    let is_pdf = bytes.starts_with(b"%PDF-");
    let has_pdf_extension = file_path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.eq_ignore_ascii_case("pdf"))
        .unwrap_or(false);

    if has_pdf_extension && !is_pdf {
        return Err(
            "Le fichier porte l'extension PDF mais ne contient pas une signature PDF valide."
                .into(),
        );
    }

    if cache_file.exists() {
        let cached: CachedDocument = serde_json::from_slice(&fs::read(&cache_file)?)?;
        validate_cached_document(&cached, &hash, &file_name)?;
        return Ok((cached, true));
    }

    let (pages, ocr_pages, extraction_method, extraction_tools) = if is_pdf {
        extract_pdf(file_path).await?
    } else if is_supported_image_file(file_path) {
        let (text, version) = ocr_image_file(file_path, 1).await?;
        (
            vec![text],
            vec![1],
            "image_tesseract_ocr".to_string(),
            vec![format!(
                "tesseract: {version}; langue={OCR_LANGUAGE}; psm=3"
            )],
        )
    } else {
        let raw_text = String::from_utf8(bytes)
            .map_err(|error| format!("Le fichier n'est pas un texte UTF-8 valide : {error}"))?;
        if raw_text.contains('\0') {
            return Err(
                "Le fichier contient des octets NUL et n'est pas accepte comme texte.".into(),
            );
        }
        (
            raw_text.split('\x0c').map(str::to_string).collect(),
            Vec::new(),
            "plain_text_utf8_form_feed_pages".to_string(),
            Vec::new(),
        )
    };

    finalize_and_cache(
        &cache_file,
        file_name,
        hash,
        pages,
        ocr_pages,
        extraction_method,
        extraction_tools,
    )
}

async fn ingest_image_directory(
    dir_path: &Path,
    file_name: &str,
    cache_dir: &Path,
) -> Result<(CachedDocument, bool), Box<dyn std::error::Error>> {
    let mut images: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(dir_path)? {
        let entry = entry?;
        let p = entry.path();
        if is_supported_image_file(&p) {
            images.push(p);
        }
    }
    images.sort_by(|a, b| natural_path_cmp(a, b));

    if images.is_empty() {
        return Err(format!(
            "Aucune image supportee (png, jpg, jpeg, tif, tiff) trouvee dans le dossier : {}",
            dir_path.display()
        )
        .into());
    }

    let mut hasher = Sha256::new();
    hasher.update(b"auditlens-image-dir-v1\n");
    for img in &images {
        let name = img
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let bytes = fs::read(img)?;
        hasher.update(name.as_bytes());
        hasher.update(b"\0");
        hasher.update(compute_sha256(&bytes).as_bytes());
        hasher.update(b"\n");
    }
    let dir_hash = format!("{:x}", hasher.finalize());
    let cache_file = cache_dir.join(format!("v{CACHE_VERSION}-{dir_hash}.json"));

    if cache_file.exists() {
        let cached: CachedDocument = serde_json::from_slice(&fs::read(&cache_file)?)?;
        validate_cached_document(&cached, &dir_hash, file_name)?;
        return Ok((cached, true));
    }

    ensure_tesseract_french().await?;
    let version = tool_version("tesseract", "AUDITLENS_TESSERACT", "--version").await?;

    let mut pages = Vec::with_capacity(images.len());
    let mut ocr_pages = Vec::with_capacity(images.len());
    for (idx, img) in images.iter().enumerate() {
        let page_num = idx + 1;
        let text = recognize_image(img).await?;
        pages.push(text);
        ocr_pages.push(page_num);
    }

    let extraction_tools = vec![format!(
        "tesseract: {version}; langue={OCR_LANGUAGE}; psm=3; images={}",
        images.len()
    )];

    finalize_and_cache(
        &cache_file,
        file_name.to_string(),
        dir_hash,
        pages,
        ocr_pages,
        "image_dir_tesseract_ocr".to_string(),
        extraction_tools,
    )
}

fn finalize_and_cache(
    cache_file: &Path,
    file_name: String,
    hash: String,
    pages: Vec<String>,
    ocr_pages: Vec<usize>,
    extraction_method: String,
    extraction_tools: Vec<String>,
) -> Result<(CachedDocument, bool), Box<dyn std::error::Error>> {
    if pages.iter().any(|page| page.contains('\0')) {
        return Err("L'extraction contient des octets NUL et ne peut pas etre analysee.".into());
    }
    if pages.iter().all(|page| page.trim().is_empty()) {
        return Err("Aucun texte exploitable n'a ete extrait du document.".into());
    }

    let page_text_sha256 = compute_pages_sha256(&pages)?;
    let document = CachedDocument {
        file_name,
        sha256: hash,
        ocr_used: !ocr_pages.is_empty(),
        ocr_pages,
        extraction_method,
        extraction_tools,
        pages,
        page_text_sha256,
        cache_version: CACHE_VERSION,
    };

    fs::write(cache_file, serde_json::to_vec_pretty(&document)?)?;
    Ok((document, false))
}

fn natural_path_cmp(a: &Path, b: &Path) -> std::cmp::Ordering {
    let sa = a
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let sb = b
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    natural_str_cmp(&sa, &sb)
}

fn natural_str_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ia = a.bytes().peekable();
    let mut ib = b.bytes().peekable();
    loop {
        match (ia.peek(), ib.peek()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(&ca), Some(&cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let na: String =
                    std::iter::from_fn(|| ia.next_if(|c| c.is_ascii_digit()).map(|c| c as char))
                        .collect();
                let nb: String =
                    std::iter::from_fn(|| ib.next_if(|c| c.is_ascii_digit()).map(|c| c as char))
                        .collect();
                let cmp = na
                    .trim_start_matches('0')
                    .len()
                    .cmp(&nb.trim_start_matches('0').len())
                    .then_with(|| na.trim_start_matches('0').cmp(nb.trim_start_matches('0')));
                if cmp != std::cmp::Ordering::Equal {
                    return cmp;
                }
            }
            _ => {
                let ca = ia.next().unwrap();
                let cb = ib.next().unwrap();
                if ca != cb {
                    return ca.cmp(&cb);
                }
            }
        }
    }
}

fn validate_cached_document(
    cached: &CachedDocument,
    source_sha256: &str,
    file_name: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let pages_sha256 = compute_pages_sha256(&cached.pages)?;
    let page_numbers_valid = cached
        .ocr_pages
        .iter()
        .all(|page| *page > 0 && *page <= cached.pages.len());
    if cached.cache_version != CACHE_VERSION
        || cached.sha256 != source_sha256
        || cached.file_name != file_name
        || cached.page_text_sha256 != pages_sha256
        || cached.ocr_used != !cached.ocr_pages.is_empty()
        || !page_numbers_valid
        || cached.pages.iter().any(|page| page.contains('\0'))
        || cached.pages.iter().all(|page| page.trim().is_empty())
    {
        return Err(
            "Le cache d'ingestion est incoherent ou ne correspond plus a la source ; supprimez uniquement ce fichier de cache et relancez l'analyse."
                .into(),
        );
    }
    Ok(())
}

fn compute_pages_sha256(pages: &[String]) -> Result<String, serde_json::Error> {
    Ok(compute_sha256(&serde_json::to_vec(pages)?))
}

async fn extract_pdf(
    file_path: &Path,
) -> Result<(Vec<String>, Vec<usize>, String, Vec<String>), Box<dyn std::error::Error>> {
    let pdfinfo_args = vec![file_path.as_os_str().to_os_string()];
    let pdfinfo = run_tool("pdfinfo", "AUDITLENS_PDFINFO", &pdfinfo_args, "pdfinfo").await?;
    let info_text = String::from_utf8_lossy(&pdfinfo.stdout);
    let page_count = parse_pdf_page_count(&info_text)
        .ok_or("pdfinfo n'a pas retourne de nombre de pages valide.")?;
    if page_count == 0 {
        return Err("Le PDF ne contient aucune page.".into());
    }

    let pdftotext_args = vec![
        OsString::from("-layout"),
        OsString::from("-enc"),
        OsString::from("UTF-8"),
        file_path.as_os_str().to_os_string(),
        OsString::from("-"),
    ];
    let text_output = run_tool(
        "pdftotext",
        "AUDITLENS_PDFTOTEXT",
        &pdftotext_args,
        "pdftotext",
    )
    .await?;
    let extracted_text = String::from_utf8(text_output.stdout)
        .map_err(|error| format!("pdftotext a produit une sortie UTF-8 invalide : {error}"))?;
    let mut pages = split_pdf_pages(&extracted_text);
    if pages.len() != page_count {
        return Err(format!(
            "La pagination extraite ({}) ne correspond pas au nombre de pages du PDF ({page_count}) ; aucune analyse n'est lancee.",
            pages.len()
        )
        .into());
    }

    let blank_pages: Vec<usize> = pages
        .iter()
        .enumerate()
        .filter_map(|(index, page)| page.trim().is_empty().then_some(index + 1))
        .collect();
    let mut extraction_tools = vec![
        format!(
            "pdfinfo: {}",
            tool_version("pdfinfo", "AUDITLENS_PDFINFO", "-v").await?
        ),
        format!(
            "pdftotext: {}",
            tool_version("pdftotext", "AUDITLENS_PDFTOTEXT", "-v").await?
        ),
    ];
    if !blank_pages.is_empty() {
        extraction_tools.push(format!(
            "pdftoppm: {}",
            tool_version("pdftoppm", "AUDITLENS_PDFTOPPM", "-v").await?
        ));
    }

    for page_number in &blank_pages {
        let (page_text, tesseract_version) = ocr_pdf_page(file_path, *page_number).await?;
        pages[*page_number - 1] = page_text;
        if !extraction_tools
            .iter()
            .any(|tool| tool.starts_with("tesseract: "))
        {
            extraction_tools.push(format!(
                "tesseract: {tesseract_version}; langue={OCR_LANGUAGE}; dpi={OCR_DPI}; psm=3"
            ));
        }
    }

    let extraction_method = if blank_pages.is_empty() {
        "pdf_text_poppler".to_string()
    } else {
        "pdf_text_poppler_plus_selective_tesseract_ocr".to_string()
    };
    Ok((pages, blank_pages, extraction_method, extraction_tools))
}

fn parse_pdf_page_count(info: &str) -> Option<usize> {
    info.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key.trim() == "Pages" {
            value.trim().parse().ok()
        } else {
            None
        }
    })
}

fn split_pdf_pages(extracted_text: &str) -> Vec<String> {
    let mut pages: Vec<String> = extracted_text.split('\x0c').map(str::to_string).collect();
    if extracted_text.ends_with('\x0c') {
        pages.pop();
    }
    pages
}

async fn ensure_tesseract_french() -> Result<(), Box<dyn std::error::Error>> {
    let languages = run_tool(
        "tesseract",
        "AUDITLENS_TESSERACT",
        &[OsString::from("--list-langs")],
        "Tesseract",
    )
    .await
    .map_err(|error| {
        format!(
            "L'OCR local necessite Tesseract avec le pack de langue francais '{OCR_LANGUAGE}'. {error}"
        )
    })?;
    let available_languages = String::from_utf8_lossy(&languages.stdout);
    if !language_list_contains(&available_languages, OCR_LANGUAGE) {
        return Err(format!(
            "OCR requis, mais le pack de langue Tesseract '{OCR_LANGUAGE}' est absent. Installez le pack francais puis relancez l'ingestion."
        )
        .into());
    }
    Ok(())
}

async fn recognize_image(image_path: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let ocr_args = vec![
        image_path.as_os_str().to_os_string(),
        OsString::from("stdout"),
        OsString::from("-l"),
        OsString::from(OCR_LANGUAGE),
        OsString::from("--psm"),
        OsString::from("3"),
    ];
    let ocr_output = run_tool("tesseract", "AUDITLENS_TESSERACT", &ocr_args, "Tesseract").await?;
    String::from_utf8(ocr_output.stdout)
        .map_err(|error| format!("Tesseract a produit une sortie UTF-8 invalide : {error}").into())
}

async fn ocr_image_file(
    image_path: &Path,
    page_number: usize,
) -> Result<(String, String), Box<dyn std::error::Error>> {
    ensure_tesseract_french()
        .await
        .map_err(|e| format!("Page {page_number} ({}) : {e}", image_path.display()))?;
    let version = tool_version("tesseract", "AUDITLENS_TESSERACT", "--version").await?;
    let text = recognize_image(image_path).await?;
    Ok((text, version))
}

async fn ocr_pdf_page(
    file_path: &Path,
    page_number: usize,
) -> Result<(String, String), Box<dyn std::error::Error>> {
    ensure_tesseract_french().await.map_err(|error| {
        format!("La page {page_number} ne contient pas de texte extractible ; {error}")
    })?;
    let version = tool_version("tesseract", "AUDITLENS_TESSERACT", "--version").await?;

    let mut temporary_directory = TemporaryDirectory::create()?;
    let temporary_path = temporary_directory
        .0
        .as_deref()
        .ok_or("Le repertoire temporaire OCR est indisponible.")?;
    let page_text = render_and_recognize_page(file_path, page_number, temporary_path).await;
    let cleanup_result = temporary_directory.cleanup();
    match (page_text, cleanup_result) {
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error.into()),
        (Ok(text), Ok(())) => Ok((text, version)),
    }
}

async fn render_and_recognize_page(
    file_path: &Path,
    page_number: usize,
    temporary_directory: &Path,
) -> Result<String, Box<dyn std::error::Error>> {
    let image_prefix = temporary_directory.join("page");
    let render_args = vec![
        OsString::from("-f"),
        OsString::from(page_number.to_string()),
        OsString::from("-l"),
        OsString::from(page_number.to_string()),
        OsString::from("-singlefile"),
        OsString::from("-png"),
        OsString::from("-r"),
        OsString::from(OCR_DPI),
        file_path.as_os_str().to_os_string(),
        image_prefix.as_os_str().to_os_string(),
    ];
    run_tool("pdftoppm", "AUDITLENS_PDFTOPPM", &render_args, "pdftoppm").await?;
    let image_path = temporary_directory.join("page.png");
    if !image_path.is_file() {
        return Err(format!(
            "pdftoppm n'a pas produit l'image OCR attendue pour la page {page_number}."
        )
        .into());
    }
    recognize_image(&image_path).await
}

fn language_list_contains(language_list: &str, expected_language: &str) -> bool {
    language_list
        .lines()
        .any(|line| line.trim() == expected_language)
}

async fn tool_version(
    tool: &str,
    environment_variable: &str,
    version_argument: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let output = run_tool(
        tool,
        environment_variable,
        &[OsString::from(version_argument)],
        tool,
    )
    .await?;
    let output_text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output_text
        .lines()
        .find(|line| !line.trim().is_empty())
        .map(str::trim)
        .map(str::to_string)
        .ok_or_else(|| format!("{tool} n'a pas retourne de version.").into())
}

async fn run_tool(
    tool: &str,
    environment_variable: &str,
    args: &[OsString],
    operation: &str,
) -> Result<Output, Box<dyn std::error::Error>> {
    let executable = std::env::var_os(environment_variable).unwrap_or_else(|| OsString::from(tool));
    let mut command = Command::new(&executable);
    command.kill_on_drop(true);
    command.args(args);
    let output = timeout(TOOL_TIMEOUT, command.output())
        .await
        .map_err(|_| format!("{operation} a depasse le delai maximal de 60 secondes."))?
        .map_err(|error| {
            format!(
                "{operation} indisponible (executable '{}') : {error}",
                Path::new(&executable).display()
            )
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let details = stderr.trim();
        let details = if details.chars().count() > 500 {
            details.chars().take(500).collect::<String>()
        } else {
            details.to_string()
        };
        return Err(format!("{operation} a echoue : {details}").into());
    }
    Ok(output)
}

struct TemporaryDirectory(Option<PathBuf>);

impl TemporaryDirectory {
    fn create() -> io::Result<Self> {
        let base = std::env::temp_dir();
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        for attempt in 0..10 {
            let path = base.join(format!(
                "auditlens-ocr-{}-{timestamp}-{attempt}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(Some(path))),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Impossible de creer un repertoire temporaire OCR unique.",
        ))
    }

    fn cleanup(&mut self) -> io::Result<()> {
        if let Some(path) = self.0.take() {
            fs::remove_dir_all(path)?;
        }
        Ok(())
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detector_keywords::contract_clause_keyword_hits;
    use std::fmt::Write as FmtWrite;
    use std::path::PathBuf;
    use std::process::Command as StdCommand;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_directory() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after UNIX epoch")
            .as_nanos();
        std::env::temp_dir().join(format!("auditlens-ingestion-{unique}"))
    }

    fn sample_document(pages: Vec<String>) -> CachedDocument {
        let page_text_sha256 = compute_pages_sha256(&pages).unwrap();
        CachedDocument {
            file_name: "contract.txt".to_string(),
            sha256: compute_sha256(b"source"),
            ocr_used: false,
            ocr_pages: Vec::new(),
            extraction_method: "plain_text_utf8_form_feed_pages".to_string(),
            extraction_tools: Vec::new(),
            pages,
            page_text_sha256,
            cache_version: CACHE_VERSION,
        }
    }

    fn make_pdf(pages: &[&str]) -> Vec<u8> {
        let font_object_id = 3 + pages.len() * 2;
        let page_references = (0..pages.len())
            .map(|index| format!("{} 0 R", 3 + index * 2))
            .collect::<Vec<_>>()
            .join(" ");
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!(
                "<< /Type /Pages /Kids [{page_references}] /Count {} >>",
                pages.len()
            ),
        ];
        for (index, page_text) in pages.iter().enumerate() {
            let page_object_id = 3 + index * 2;
            let content_object_id = page_object_id + 1;
            let content = page_text
                .lines()
                .enumerate()
                .map(|(line_index, line)| {
                    let escaped_text = line
                        .replace('\\', "\\\\")
                        .replace('(', "\\(")
                        .replace(')', "\\)");
                    let y_position = 720 - line_index * 20;
                    format!("BT /F1 12 Tf 72 {y_position} Td ({escaped_text}) Tj ET")
                })
                .collect::<Vec<_>>()
                .join("\n");
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 {font_object_id} 0 R >> >> /Contents {content_object_id} 0 R >>"
            ));
            objects.push(format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ));
        }
        objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string());

        let mut pdf = "%PDF-1.4\n".to_string();
        let mut offsets = vec![0usize];
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            writeln!(&mut pdf, "{} 0 obj\n{}\nendobj", index + 1, object).unwrap();
        }
        let xref_offset = pdf.len();
        writeln!(&mut pdf, "xref\n0 {}\n0000000000 65535 f ", offsets.len()).unwrap();
        for offset in offsets.iter().skip(1) {
            writeln!(&mut pdf, "{offset:010} 00000 n ").unwrap();
        }
        writeln!(
            &mut pdf,
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF",
            offsets.len()
        )
        .unwrap();
        pdf.into_bytes()
    }

    fn poppler_available() -> bool {
        ["pdfinfo", "pdftotext"]
            .iter()
            .all(|tool| StdCommand::new(tool).arg("-v").output().is_ok())
    }

    #[test]
    fn splits_pdf_pages_without_a_phantom_trailing_page() {
        assert_eq!(
            split_pdf_pages("page 1\x0cpage 2\x0c"),
            vec!["page 1".to_string(), "page 2".to_string()]
        );
        assert_eq!(
            split_pdf_pages("\x0c\x0c"),
            vec![String::new(), String::new()]
        );
    }

    #[test]
    fn parses_page_count_and_requires_exact_french_language_tag() {
        assert_eq!(
            parse_pdf_page_count("Title: Example\nPages: 12\n"),
            Some(12)
        );
        assert_eq!(parse_pdf_page_count("Pages: not-a-number\n"), None);
        assert!(language_list_contains(
            "List of available languages (2):\neng\nfra\n",
            "fra"
        ));
        assert!(!language_list_contains(
            "List of available languages (1):\nfr\n",
            "fra"
        ));
    }

    #[test]
    fn validates_cache_integrity_against_source_and_page_text() {
        let document = sample_document(vec!["Clause exacte".to_string()]);
        assert!(validate_cached_document(&document, &document.sha256, &document.file_name).is_ok());

        let mut tampered = document.clone();
        tampered.pages[0] = "Clause modifiee".to_string();
        assert!(
            validate_cached_document(&tampered, &tampered.sha256, &tampered.file_name).is_err()
        );
    }

    #[test]
    fn sorts_image_names_naturally() {
        let a = PathBuf::from("page_2.png");
        let b = PathBuf::from("page_10.png");
        let c = PathBuf::from("page_1.png");
        let mut v = vec![a.clone(), b.clone(), c.clone()];
        v.sort_by(|x, y| natural_path_cmp(x, y));
        assert_eq!(v, vec![c, a, b]);
    }

    #[tokio::test]
    async fn ingests_and_reuses_utf8_text_cache() {
        let directory = temporary_directory();
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("contract.txt");
        let cache_dir = directory.join("cache");
        fs::write(&source, " page one \x0c\x0cpage three ").unwrap();

        let (document, from_cache) = ingest_with_cache(&source, &cache_dir).await.unwrap();
        assert!(!from_cache);
        assert_eq!(document.pages, vec![" page one ", "", "page three "]);
        let (cached, from_cache) = ingest_with_cache(&source, &cache_dir).await.unwrap();
        assert!(from_cache);
        assert_eq!(cached.pages, document.pages);
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn extracts_pdf_text_page_by_page_and_reuses_the_extraction_cache() {
        if !poppler_available() {
            eprintln!("Skipping Poppler integration test: pdfinfo/pdftotext are unavailable.");
            return;
        }
        let directory = temporary_directory();
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("contract.pdf");
        let cache_dir = directory.join("cache");
        fs::write(
            &source,
            make_pdf(&[
                "Contract page one - guarantee",
                "Contract page two - renewal",
            ]),
        )
        .unwrap();

        let (document, from_cache) = ingest_with_cache(&source, &cache_dir).await.unwrap();

        assert!(!from_cache);
        assert_eq!(document.pages.len(), 2);
        assert!(document.pages[0].contains("Contract page one - guarantee"));
        assert!(document.pages[1].contains("Contract page two - renewal"));
        assert!(!document.ocr_used);
        assert!(document.ocr_pages.is_empty());
        assert_eq!(document.extraction_method, "pdf_text_poppler");
        let (cached, from_cache) = ingest_with_cache(&source, &cache_dir).await.unwrap();
        assert!(from_cache);
        assert_eq!(cached.pages, document.pages);
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn screens_poppler_text_with_wrapped_and_table_like_spacing() {
        if !poppler_available() {
            eprintln!("Skipping Poppler integration test: pdfinfo/pdftotext are unavailable.");
            return;
        }
        let directory = temporary_directory();
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("wrapped-layout.pdf");
        let cache_dir = directory.join("cache");
        fs::write(
            &source,
            make_pdf(&["ARTICLE 8\nCHANGEMENT\n             de     controle du preneur"]),
        )
        .unwrap();

        let (document, _) = ingest_with_cache(&source, &cache_dir).await.unwrap();

        assert_eq!(document.pages.len(), 1);
        assert!(document.pages[0].contains('\n'));
        assert!(contract_clause_keyword_hits(&document.pages[0])
            .contains(&"changement de controle".to_string()));
        assert!(document.pages[0].contains("CHANGEMENT"));
        assert!(document.pages[0].contains("controle du preneur"));
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn does_not_silently_accept_a_pdf_page_without_extractable_text() {
        if !poppler_available() {
            eprintln!("Skipping Poppler integration test: pdfinfo/pdftotext are unavailable.");
            return;
        }
        let directory = temporary_directory();
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("scanned.pdf");
        let cache_dir = directory.join("cache");
        fs::write(&source, make_pdf(&[""])).unwrap();

        let result = ingest_with_cache(&source, &cache_dir).await;

        let error = result.unwrap_err().to_string();
        if StdCommand::new("tesseract")
            .arg("--version")
            .output()
            .is_err()
        {
            assert!(error.contains("Tesseract"));
        }
        assert_eq!(fs::read_dir(&cache_dir).unwrap().count(), 0);
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn rejects_pdf_extension_with_non_pdf_contents() {
        let directory = temporary_directory();
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("contract.PDF");
        fs::write(&source, b"not a pdf").unwrap();

        let result = ingest_with_cache(&source, &directory.join("cache")).await;

        assert!(result.is_err());
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn rejects_invalid_utf8_instead_of_replacing_source_characters() {
        let directory = temporary_directory();
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("contract.txt");
        fs::write(&source, [0x66, 0x80, 0x67]).unwrap();

        let result = ingest_with_cache(&source, &directory.join("cache")).await;

        assert!(result.is_err());
        fs::remove_dir_all(directory).unwrap();
    }
}
