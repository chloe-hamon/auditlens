use crate::config::AppConfig;
use crate::detector_keywords::{
    contract_clause_keyword_hits, normalize_contract_text_for_matching,
};
use crate::ingestion_ocr::{compute_sha256, ingest_with_cache, CachedDocument};
use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAX_EXCERPT_CHARS: usize = 1800;
const MAX_GENERATED_TOKENS: u32 = 512;
const CONTRACT_PROMPT: &str = include_str!("../prompts/contracts_v4.txt");
const CONTRACT_RULES_VERSION: &str = "contracts-rules-v1.3";

const ALLOWED_CATEGORIES: [&str; 5] = [
    "RESILIATION_PENALITES",
    "GARANTIE_CAUTION_SURETE",
    "CHANGEMENT_CONTROLE",
    "REMBOURSEMENT_ANTICIPE",
    "DUREE_RECONDUCTION_ENGAGEMENT_FERME",
];

#[derive(Debug, Clone)]
struct SourceExcerpt {
    excerpt_id: String,
    crossref_id: String,
    page: usize,
    char_start: usize,
    char_end: usize,
    text: String,
    matched_keywords: Vec<String>,
    route: ExcerptRoute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExcerptRoute {
    ProductWarrantyExclusion,
    NoKeywordCandidate,
    Ollama,
    OllamaFullCoverage,
}

fn effective_route(route: ExcerptRoute, analysis_mode: AnalysisMode) -> ExcerptRoute {
    match (analysis_mode, route) {
        (AnalysisMode::FullCoverage, ExcerptRoute::NoKeywordCandidate) => {
            ExcerptRoute::OllamaFullCoverage
        }
        (_, route) => route,
    }
}

impl ExcerptRoute {
    fn as_str(self) -> &'static str {
        match self {
            Self::ProductWarrantyExclusion => "deterministic_product_exclusion",
            Self::NoKeywordCandidate => "keyword_filter_no_candidate",
            Self::Ollama => "ollama_generate",
            Self::OllamaFullCoverage => "ollama_full_coverage",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisMode {
    KeywordTriage,
    FullCoverage,
}

impl AnalysisMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KeywordTriage => "KEYWORD_TRIAGE",
            Self::FullCoverage => "FULL_COVERAGE",
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ModelResponse {
    findings: Vec<ModelFinding>,
    no_target_clause_found: bool,
    uncertain_excerpts: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ModelFinding {
    categories: Vec<String>,
    excerpt_id: String,
    extracted_fields: BTreeMap<String, Option<String>>,
    rationale: String,
}

#[derive(Debug, Deserialize)]
struct OllamaResponse {
    response: String,
    #[serde(default)]
    total_duration: Option<u64>,
}

#[derive(Debug, Serialize)]
struct DocumentMetadata {
    file_name: String,
    sha256: String,
    page_count: usize,
    extraction_method: String,
    ocr_used: bool,
    ocr_pages: Vec<usize>,
    extraction_tools: Vec<String>,
}

#[derive(Debug, Serialize)]
struct RunMetadata {
    app_version: String,
    prompt_version: String,
    prompt_sha256: String,
    rules_version: &'static str,
    analysis_mode: &'static str,
    model: String,
    model_digest: String,
    temperature: u8,
    num_predict: u32,
}

#[derive(Debug, Serialize)]
struct AnalysisReport {
    report_version: &'static str,
    created_at: String,
    analysis_status: &'static str,
    review_status: &'static str,
    document: DocumentMetadata,
    run: RunMetadata,
    coverage_metrics: CoverageMetrics,
    source_excerpts: Vec<SourceExcerptEvidence>,
    empty_pages: Vec<usize>,
    unreviewed_excerpt_ids: Vec<String>,
    coverage_status: &'static str,
    findings: Vec<AuditFinding>,
    uncertain_excerpts: Vec<UncertainExcerpt>,
    no_target_clause_found: Option<bool>,
    executions: Vec<ExcerptExecution>,
}

#[derive(Debug, Serialize)]
struct CoverageMetrics {
    total_excerpt_count: usize,
    model_call_count: usize,
    screened_only_count: usize,
    deterministic_exclusion_count: usize,
    unresolved_excerpt_count: usize,
    processing_error_count: usize,
}

#[derive(Debug, Serialize)]
struct SourceExcerptEvidence {
    excerpt_id: String,
    crossref_id: String,
    page: usize,
    char_start: usize,
    char_end: usize,
    exact_source_text: String,
    matched_keywords: Vec<String>,
    processing_route: &'static str,
}

#[derive(Debug, Serialize)]
struct AuditFinding {
    finding_id: String,
    categories: Vec<String>,
    excerpt_id: String,
    crossref_id: String,
    source_page: usize,
    source_char_start: usize,
    source_char_end: usize,
    exact_source_text: String,
    extracted_fields: BTreeMap<String, Option<String>>,
    rationale: String,
    review_priority: &'static str,
    review_status: &'static str,
}

#[derive(Debug, Serialize)]
struct UncertainExcerpt {
    excerpt_id: String,
    crossref_id: String,
    source_page: usize,
    source_char_start: usize,
    source_char_end: usize,
    exact_source_text: String,
}

#[derive(Debug, Serialize)]
struct ExcerptExecution {
    excerpt_id: String,
    crossref_id: String,
    mode: &'static str,
    rule_id: Option<&'static str>,
    model_output: Option<String>,
    total_duration_ns: Option<u64>,
    processing_error: Option<String>,
}

pub struct AnalysisOutcome {
    pub report_path: PathBuf,
    pub analysis_status: &'static str,
    pub processing_error_count: usize,
    pub analysis_mode: &'static str,
    pub model_call_count: usize,
    pub screened_only_count: usize,
    pub deterministic_exclusion_count: usize,
    pub total_excerpt_count: usize,
    pub unresolved_excerpt_count: usize,
}

#[derive(Debug, Serialize)]
struct ReviewEvent {
    recorded_at: String,
    report_sha256: String,
    finding_id: String,
    decision: String,
    reviewer: String,
    comment: String,
}

pub async fn analyze_file(
    input_path: &Path,
    config: &AppConfig,
    analysis_mode: AnalysisMode,
) -> Result<AnalysisOutcome, Box<dyn std::error::Error>> {
    let (document, _) = ingest_with_cache(input_path, &config.cache_dir).await?;
    let prompt = CONTRACT_PROMPT;
    let prompt_hash = compute_sha256(prompt.as_bytes());
    validate_local_ollama_url(&config.ollama_url)?;
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(300))
        .build()?;
    let model_digest = get_model_digest(&client, config).await?;
    let excerpts = build_excerpts(&document);

    let mut findings = Vec::new();
    let mut uncertain_excerpts = Vec::new();
    let mut executions = Vec::new();

    for excerpt in &excerpts {
        let effective_route = effective_route(excerpt.route, analysis_mode);
        let (analysis_result, mut execution) = match effective_route {
            ExcerptRoute::ProductWarrantyExclusion => {
                executions.push(ExcerptExecution {
                    excerpt_id: excerpt.excerpt_id.clone(),
                    crossref_id: excerpt.crossref_id.clone(),
                    mode: effective_route.as_str(),
                    rule_id: Some("PRODUCT_WARRANTY_REPAIR_REPLACEMENT_NO_FINANCIAL_GUARANTEE"),
                    model_output: None,
                    total_duration_ns: None,
                    processing_error: None,
                });
                continue;
            }
            ExcerptRoute::NoKeywordCandidate => {
                executions.push(ExcerptExecution {
                    excerpt_id: excerpt.excerpt_id.clone(),
                    crossref_id: excerpt.crossref_id.clone(),
                    mode: effective_route.as_str(),
                    rule_id: Some("CONTRACT_KEYWORD_SCREEN_V1"),
                    model_output: None,
                    total_duration_ns: None,
                    processing_error: None,
                });
                continue;
            }
            ExcerptRoute::Ollama | ExcerptRoute::OllamaFullCoverage => {
                let (raw_output, duration) =
                    request_ollama(&client, config, prompt, &document.sha256, excerpt).await?;
                let first_parse = parse_model_output(&raw_output);
                let (final_output, total_duration, parsed_result, retried) = match first_parse {
                    Ok(parsed) => (raw_output, duration, Ok(parsed), false),
                    Err(first_err) => {
                        let (retry_output, retry_duration) = request_ollama_retry(
                            &client,
                            config,
                            prompt,
                            &document.sha256,
                            excerpt,
                            &first_err,
                        )
                        .await?;
                        let combined_duration = match (duration, retry_duration) {
                            (Some(a), Some(b)) => Some(a.saturating_add(b)),
                            (a, b) => a.or(b),
                        };
                        let retry_parse = parse_model_output(&retry_output);
                        (retry_output, combined_duration, retry_parse, true)
                    }
                };
                let rule_id = if retried {
                    Some("JSON_PARSE_RETRY_ONCE")
                } else if effective_route == ExcerptRoute::OllamaFullCoverage {
                    Some("FULL_COVERAGE_NO_KEYWORD_CANDIDATE")
                } else {
                    None
                };
                (
                    parsed_result,
                    ExcerptExecution {
                        excerpt_id: excerpt.excerpt_id.clone(),
                        crossref_id: excerpt.crossref_id.clone(),
                        mode: effective_route.as_str(),
                        rule_id,
                        model_output: Some(final_output),
                        total_duration_ns: total_duration,
                        processing_error: None,
                    },
                )
            }
        };

        let analysis = match analysis_result {
            Ok(analysis) => match validate_response(&analysis, excerpt) {
                Ok(()) => analysis,
                Err(error) => {
                    execution.processing_error = Some(error.to_string());
                    executions.push(execution);
                    continue;
                }
            },
            Err(error) => {
                execution.processing_error = Some(error);
                executions.push(execution);
                continue;
            }
        };

        for (index, finding) in analysis.findings.into_iter().enumerate() {
            let review_priority = if finding
                .categories
                .iter()
                .any(|category| category == "GARANTIE_CAUTION_SURETE")
            {
                "PRIORITAIRE"
            } else {
                "A_EXAMINER"
            };
            findings.push(AuditFinding {
                finding_id: format!("{}-F{:03}", excerpt.crossref_id, index + 1),
                categories: finding.categories,
                excerpt_id: excerpt.excerpt_id.clone(),
                crossref_id: excerpt.crossref_id.clone(),
                source_page: excerpt.page,
                source_char_start: excerpt.char_start,
                source_char_end: excerpt.char_end,
                exact_source_text: excerpt.text.clone(),
                extracted_fields: finding.extracted_fields,
                rationale: finding.rationale,
                review_priority,
                review_status: "EN_ATTENTE_REVUE",
            });
        }

        for uncertain_id in analysis.uncertain_excerpts {
            if uncertain_id == excerpt.excerpt_id {
                uncertain_excerpts.push(UncertainExcerpt {
                    excerpt_id: excerpt.excerpt_id.clone(),
                    crossref_id: excerpt.crossref_id.clone(),
                    source_page: excerpt.page,
                    source_char_start: excerpt.char_start,
                    source_char_end: excerpt.char_end,
                    exact_source_text: excerpt.text.clone(),
                });
            }
        }
        executions.push(execution);
    }

    let has_findings = !findings.is_empty();
    let (analysis_status, processing_error_count) = derive_analysis_status(&executions);
    let unreviewed_excerpt_ids =
        collect_unreviewed_excerpt_ids(&excerpts, &executions, analysis_mode, &uncertain_excerpts);
    let unresolved_excerpt_count = unreviewed_excerpt_ids.len();
    let empty_pages: Vec<usize> = document
        .pages
        .iter()
        .enumerate()
        .filter_map(|(index, page)| page.trim().is_empty().then_some(index + 1))
        .collect();
    let no_target_clause_found = derive_no_target_clause_found(
        has_findings,
        !unreviewed_excerpt_ids.is_empty() || !empty_pages.is_empty(),
    );
    let model_call_count = executions
        .iter()
        .filter(|execution| matches!(execution.mode, "ollama_generate" | "ollama_full_coverage"))
        .count();
    let screened_only_count = if analysis_mode == AnalysisMode::KeywordTriage {
        excerpts
            .iter()
            .filter(|excerpt| excerpt.route == ExcerptRoute::NoKeywordCandidate)
            .count()
    } else {
        0
    };
    let deterministic_exclusion_count = executions
        .iter()
        .filter(|execution| execution.mode == "deterministic_product_exclusion")
        .count();
    let report = AnalysisReport {
        report_version: "1.2",
        created_at: Utc::now().to_rfc3339(),
        analysis_status,
        review_status: "EN_ATTENTE_REVUE_HUMAINE",
        document: DocumentMetadata {
            file_name: document.file_name,
            sha256: document.sha256,
            page_count: document.pages.len(),
            extraction_method: document.extraction_method,
            ocr_used: document.ocr_used,
            ocr_pages: document.ocr_pages,
            extraction_tools: document.extraction_tools,
        },
        run: RunMetadata {
            app_version: config.versions.app_version.clone(),
            prompt_version: config.versions.prompt_version.clone(),
            prompt_sha256: prompt_hash,
            rules_version: CONTRACT_RULES_VERSION,
            analysis_mode: analysis_mode.as_str(),
            model: config.default_model.clone(),
            model_digest,
            temperature: 0,
            num_predict: MAX_GENERATED_TOKENS,
        },
        coverage_metrics: CoverageMetrics {
            total_excerpt_count: excerpts.len(),
            model_call_count,
            screened_only_count,
            deterministic_exclusion_count,
            unresolved_excerpt_count,
            processing_error_count,
        },
        source_excerpts: excerpts
            .iter()
            .map(|excerpt| SourceExcerptEvidence {
                excerpt_id: excerpt.excerpt_id.clone(),
                crossref_id: excerpt.crossref_id.clone(),
                page: excerpt.page,
                char_start: excerpt.char_start,
                char_end: excerpt.char_end,
                exact_source_text: excerpt.text.clone(),
                matched_keywords: excerpt.matched_keywords.clone(),
                processing_route: effective_route(excerpt.route, analysis_mode).as_str(),
            })
            .collect(),
        empty_pages,
        unreviewed_excerpt_ids,
        coverage_status: match analysis_mode {
            AnalysisMode::KeywordTriage => "NON_EXHAUSTIVE_KEYWORD_TRIAGE",
            AnalysisMode::FullCoverage => "FULL_EXCERPT_ROUTING_WITH_DETERMINISTIC_EXCLUSIONS",
        },
        findings,
        uncertain_excerpts,
        no_target_clause_found,
        executions,
    };

    let report_directory = config.workspace_dir.join("reports");
    fs::create_dir_all(&report_directory)?;
    let timestamp = Utc::now().format("%Y%m%dT%H%M%S%3fZ");
    let file_name = format!(
        "auditlens-{}-{}.json",
        &report.document.sha256[..12],
        timestamp
    );
    let report_path = report_directory.join(file_name);
    let report_bytes = serde_json::to_vec_pretty(&report)?;
    let mut report_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&report_path)?;
    report_file.write_all(&report_bytes)?;
    report_file.sync_all()?;
    Ok(AnalysisOutcome {
        report_path,
        analysis_status,
        processing_error_count,
        analysis_mode: analysis_mode.as_str(),
        model_call_count,
        screened_only_count,
        deterministic_exclusion_count,
        total_excerpt_count: excerpts.len(),
        unresolved_excerpt_count,
    })
}

fn derive_analysis_status(executions: &[ExcerptExecution]) -> (&'static str, usize) {
    let processing_error_count = executions
        .iter()
        .filter(|execution| execution.processing_error.is_some())
        .count();
    if processing_error_count == 0 {
        ("COMPLETE", 0)
    } else {
        ("PARTIAL", processing_error_count)
    }
}

fn derive_no_target_clause_found(
    has_findings: bool,
    has_unresolved_excerpts: bool,
) -> Option<bool> {
    if has_findings {
        Some(false)
    } else if has_unresolved_excerpts {
        None
    } else {
        Some(true)
    }
}

fn collect_unreviewed_excerpt_ids(
    excerpts: &[SourceExcerpt],
    executions: &[ExcerptExecution],
    analysis_mode: AnalysisMode,
    uncertain_excerpts: &[UncertainExcerpt],
) -> Vec<String> {
    let mut unreviewed_excerpt_ids: Vec<String> = if analysis_mode == AnalysisMode::KeywordTriage {
        excerpts
            .iter()
            .filter(|excerpt| excerpt.route == ExcerptRoute::NoKeywordCandidate)
            .map(|excerpt| excerpt.excerpt_id.clone())
            .collect()
    } else {
        Vec::new()
    };
    for uncertain in uncertain_excerpts {
        if !unreviewed_excerpt_ids.contains(&uncertain.excerpt_id) {
            unreviewed_excerpt_ids.push(uncertain.excerpt_id.clone());
        }
    }
    for execution in executions
        .iter()
        .filter(|execution| execution.processing_error.is_some())
    {
        if !unreviewed_excerpt_ids.contains(&execution.excerpt_id) {
            unreviewed_excerpt_ids.push(execution.excerpt_id.clone());
        }
    }
    unreviewed_excerpt_ids
}

fn validate_local_ollama_url(url: &str) -> Result<(), Box<dyn std::error::Error>> {
    let parsed = reqwest::Url::parse(url)?;
    let is_loopback = matches!(
        parsed.host_str(),
        Some("127.0.0.1") | Some("localhost") | Some("[::1]")
    );
    if parsed.scheme() != "http" || !is_loopback {
        return Err(
            "AuditLens n'envoie le contenu qu'a une instance Ollama HTTP locale (localhost/loopback)."
                .into(),
        );
    }
    Ok(())
}

async fn get_model_digest(
    client: &Client,
    config: &AppConfig,
) -> Result<String, Box<dyn std::error::Error>> {
    #[derive(Deserialize)]
    struct ModelList {
        models: Vec<ModelEntry>,
    }
    #[derive(Deserialize)]
    struct ModelEntry {
        name: String,
        digest: String,
    }

    let base_url = config.ollama_url.trim_end_matches('/');
    let model_list = client
        .get(format!("{base_url}/api/tags"))
        .send()
        .await
        .map_err(|error| format!("Ollama est inaccessible : {error}"))?
        .error_for_status()
        .map_err(|error| format!("Ollama a retourne une erreur HTTP : {error}"))?
        .json::<ModelList>()
        .await
        .map_err(|error| format!("Liste des modeles Ollama invalide : {error}"))?;
    model_list
        .models
        .into_iter()
        .find(|model| model.name == config.default_model)
        .map(|model| model.digest)
        .ok_or_else(|| {
            format!(
                "Le modele '{}' n'est pas installe dans Ollama.",
                config.default_model
            )
            .into()
        })
}

async fn request_ollama_with_instruction(
    client: &Client,
    config: &AppConfig,
    system_prompt: &str,
    document_id: &str,
    excerpt: &SourceExcerpt,
    instruction: &str,
) -> Result<(String, Option<u64>), Box<dyn std::error::Error>> {
    let input = json!({
        "document_id": document_id,
        "excerpts": [{
            "excerpt_id": excerpt.excerpt_id,
            "page": excerpt.page,
            "text": excerpt.text,
        }]
    });
    let prompt = format!(
        "SYSTEM:\n{system_prompt}\n\nUSER:\n{instruction}\n{}",
        serde_json::to_string_pretty(&input)?
    );
    let base_url = config.ollama_url.trim_end_matches('/');
    let response = client
        .post(format!("{base_url}/api/generate"))
        .json(&json!({
            "model": config.default_model,
            "prompt": prompt,
            "format": "json",
            "stream": false,
            "options": {
                "temperature": 0,
                "num_predict": MAX_GENERATED_TOKENS,
            }
        }))
        .send()
        .await
        .map_err(|error| format!("Echec de l'appel Ollama : {error}"))?
        .error_for_status()
        .map_err(|error| format!("Ollama a retourne une erreur HTTP : {error}"))?
        .json::<OllamaResponse>()
        .await
        .map_err(|error| format!("Reponse Ollama invalide : {error}"))?;
    Ok((response.response, response.total_duration))
}

async fn request_ollama(
    client: &Client,
    config: &AppConfig,
    system_prompt: &str,
    document_id: &str,
    excerpt: &SourceExcerpt,
) -> Result<(String, Option<u64>), Box<dyn std::error::Error>> {
    request_ollama_with_instruction(
        client,
        config,
        system_prompt,
        document_id,
        excerpt,
        "Analyse uniquement l'extrait suivant :",
    )
    .await
}

async fn request_ollama_retry(
    client: &Client,
    config: &AppConfig,
    system_prompt: &str,
    document_id: &str,
    excerpt: &SourceExcerpt,
    parse_error: &str,
) -> Result<(String, Option<u64>), Box<dyn std::error::Error>> {
    let instruction = format!(
        "Correction unique : la reponse precedente n'etait pas un JSON valide ({parse_error}). \
         Retourne UNIQUEMENT un objet JSON complet, concis (rationale <= 20 mots) et conforme au schema pour l'extrait suivant :"
    );
    request_ollama_with_instruction(
        client,
        config,
        system_prompt,
        document_id,
        excerpt,
        &instruction,
    )
    .await
}

fn parse_model_output(raw_output: &str) -> Result<ModelResponse, String> {
    let mut value: serde_json::Value = serde_json::from_str(raw_output)
        .map_err(|error| format!("Sortie du modele non conforme au JSON attendu : {error}"))?;

    normalize_model_json(&mut value);

    serde_json::from_value::<ModelResponse>(value)
        .map_err(|error| format!("Sortie du modele non conforme au JSON attendu : {error}"))
}

fn normalize_model_json(value: &mut serde_json::Value) {
    let Some(root) = value.as_object_mut() else {
        return;
    };

    // 1) Normaliser uncertain_excerpts : [{"excerpt_id": "E0004", "text": "..."}] -> ["E0004"]
    if let Some(uncertain) = root
        .get_mut("uncertain_excerpts")
        .and_then(serde_json::Value::as_array_mut)
    {
        for item in uncertain.iter_mut() {
            if let Some(obj) = item.as_object() {
                if let Some(id) = obj.get("excerpt_id").and_then(serde_json::Value::as_str) {
                    *item = serde_json::Value::String(id.to_string());
                }
            }
        }
    }

    // 2) Normaliser findings[*].extracted_fields : valeurs non-string/non-null -> chaîne JSON compacte
    if let Some(findings) = root
        .get_mut("findings")
        .and_then(serde_json::Value::as_array_mut)
    {
        for finding in findings.iter_mut() {
            let Some(finding_obj) = finding.as_object_mut() else {
                continue;
            };
            if let Some(fields) = finding_obj
                .get_mut("extracted_fields")
                .and_then(serde_json::Value::as_object_mut)
            {
                for field_val in fields.values_mut() {
                    match field_val {
                        serde_json::Value::Null | serde_json::Value::String(_) => {}
                        serde_json::Value::Bool(b) => {
                            *field_val = serde_json::Value::String(b.to_string());
                        }
                        serde_json::Value::Number(n) => {
                            *field_val = serde_json::Value::String(n.to_string());
                        }
                        serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
                            if let Ok(compact) = serde_json::to_string(field_val) {
                                *field_val = serde_json::Value::String(compact);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn build_excerpts(document: &CachedDocument) -> Vec<SourceExcerpt> {
    let hash_prefix = &document.sha256[..12];
    let mut excerpts = Vec::new();

    for (page_index, page_text) in document.pages.iter().enumerate() {
        let chars: Vec<char> = page_text.chars().collect();
        let mut start = 0;
        let mut page_excerpt_index = 1;
        while start < chars.len() {
            let target_end = (start + MAX_EXCERPT_CHARS).min(chars.len());
            let end = if target_end < chars.len() {
                chars[start..target_end]
                    .iter()
                    .rposition(|character| *character == '\n')
                    .map(|offset| start + offset + 1)
                    .or_else(|| {
                        chars[start..target_end]
                            .iter()
                            .rposition(|character| character.is_whitespace())
                            .map(|offset| start + offset + 1)
                    })
                    .filter(|boundary| *boundary > start)
                    .unwrap_or(target_end)
            } else {
                target_end
            };
            let end = if end < chars.len() {
                move_boundary_before_split_keyword(&chars, start, end)
            } else {
                end
            };
            let text: String = chars[start..end].iter().collect();
            let excerpt_id = format!("E{:04}", excerpts.len() + 1);
            let crossref_id = format!(
                "AL-CON-{hash_prefix}-P{:04}-E{:04}",
                page_index + 1,
                page_excerpt_index
            );
            let matched_keywords = contract_clause_keyword_hits(&text);
            let route = if is_product_warranty_exclusion(&text) {
                ExcerptRoute::ProductWarrantyExclusion
            } else if matched_keywords.is_empty() {
                ExcerptRoute::NoKeywordCandidate
            } else {
                ExcerptRoute::Ollama
            };
            excerpts.push(SourceExcerpt {
                excerpt_id,
                crossref_id,
                page: page_index + 1,
                char_start: start,
                char_end: end,
                matched_keywords,
                route,
                text,
            });
            start = end;
            page_excerpt_index += 1;
        }
    }
    excerpts
}

fn move_boundary_before_split_keyword(chars: &[char], start: usize, end: usize) -> usize {
    let lookahead_end = (end + MAX_EXCERPT_CHARS).min(chars.len());
    let left: String = chars[start..end].iter().collect();
    let right: String = chars[end..lookahead_end].iter().collect();
    let left_hits = contract_clause_keyword_hits(&left);
    let right_hits = contract_clause_keyword_hits(&right);
    let combined = format!("{left}{right}");
    let crossing_keyword = contract_clause_keyword_hits(&combined)
        .into_iter()
        .find(|keyword| !left_hits.contains(keyword) && !right_hits.contains(keyword));
    let Some(keyword) = crossing_keyword else {
        return end;
    };

    let mut cursor = end;
    let mut whitespace_runs = 0;
    let mut in_whitespace = false;
    while cursor > start {
        cursor -= 1;
        let is_whitespace = chars[cursor].is_whitespace();
        if is_whitespace && !in_whitespace {
            whitespace_runs += 1;
            if whitespace_runs == keyword.split_whitespace().count() && cursor + 1 > start {
                return cursor + 1;
            }
        }
        in_whitespace = is_whitespace;
    }

    end
}

fn validate_response(
    response: &ModelResponse,
    excerpt: &SourceExcerpt,
) -> Result<(), Box<dyn std::error::Error>> {
    if response.no_target_clause_found != response.findings.is_empty() {
        return Err(format!(
            "Sortie incoherente pour {} : no_target_clause_found ne correspond pas a findings.",
            excerpt.excerpt_id
        )
        .into());
    }

    for finding in &response.findings {
        if finding.excerpt_id != excerpt.excerpt_id {
            return Err(format!(
                "Identifiant d'extrait inconnu dans la sortie : {}.",
                finding.excerpt_id
            )
            .into());
        }
        let unique_categories: std::collections::HashSet<&str> =
            finding.categories.iter().map(String::as_str).collect();
        if finding.categories.is_empty()
            || unique_categories.len() != finding.categories.len()
            || finding
                .categories
                .iter()
                .any(|category| !ALLOWED_CATEGORIES.contains(&category.as_str()))
        {
            return Err(format!(
                "Categorie absente ou non autorisee dans l'extrait {}.",
                excerpt.excerpt_id
            )
            .into());
        }
        if finding.rationale.trim().is_empty() {
            return Err(format!("Rationale vide pour l'extrait {}.", excerpt.excerpt_id).into());
        }
        if finding
            .categories
            .iter()
            .any(|category| category == "CHANGEMENT_CONTROLE")
            && !has_explicit_control_change_marker(&excerpt.text)
        {
            return Err(format!(
                "Categorie CHANGEMENT_CONTROLE sans marqueur explicite de controle, capital ou actionnariat dans l'extrait {}.",
                excerpt.excerpt_id
            )
            .into());
        }
    }

    if response
        .uncertain_excerpts
        .iter()
        .any(|excerpt_id| excerpt_id != &excerpt.excerpt_id)
    {
        return Err(format!(
            "Identifiant d'extrait incertain inconnu dans la sortie pour {}.",
            excerpt.excerpt_id
        )
        .into());
    }
    Ok(())
}

fn has_explicit_control_change_marker(text: &str) -> bool {
    let text = normalize_contract_text_for_matching(text);
    [
        "changement de contrôle",
        "changement de controle",
        "prise de contrôle",
        "prise de controle",
        "contrôle du capital",
        "controle du capital",
        "actionnariat",
        "actionnaire",
        "droits de vote",
        "cession de parts",
        "cession de titres",
        "transfert de parts",
        "transfert de titres",
        "prise de participation",
        "majorité du capital",
        "majorite du capital",
    ]
    .iter()
    .any(|marker| text.contains(*marker))
}

fn is_product_warranty_exclusion(text: &str) -> bool {
    let text = text.to_lowercase();
    let product_warranty = text.contains("garantie produit")
        || text.contains("garantie des produits")
        || text.contains("garantie du produit")
        || text.contains("garantie de conformite")
        || text.contains("garantie de conformité");
    let product_remedy =
        text.contains("reparation") || text.contains("réparation") || text.contains("remplacement");
    let financial_guarantee = [
        "caution",
        "surete",
        "sûreté",
        "nantissement",
        "garantie financiere",
        "garantie financière",
        "garantie bancaire",
        "premiere demande",
        "première demande",
        "se porte garant",
    ]
    .iter()
    .any(|marker| text.contains(marker));
    let other_target_clause = [
        "resiliation",
        "résiliation",
        "penalite",
        "pénalité",
        "indemnite",
        "indemnité",
        "changement de controle",
        "changement de contrôle",
        "remboursement anticipe",
        "remboursement anticipé",
        "duree ferme",
        "durée ferme",
        "reconduction",
        "engagement ferme",
    ]
    .iter()
    .any(|marker| text.contains(marker));
    let negated_warranty = [
        "ne garantit pas",
        "ne garantira pas",
        "sans garantie",
        "aucune garantie",
    ]
    .iter()
    .any(|marker| text.contains(marker));
    product_warranty
        && product_remedy
        && !financial_guarantee
        && !other_target_clause
        && !negated_warranty
}

pub fn append_review_event(
    report_path: &Path,
    finding_id: &str,
    decision: &str,
    reviewer: &str,
    comment: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    const DECISIONS: [&str; 4] = ["VALIDE", "AMENDE", "REJETE", "A_COMPLETER"];
    if !DECISIONS.contains(&decision) {
        return Err(format!(
            "Decision invalide : {decision}. Valeurs autorisees : {}.",
            DECISIONS.join(", ")
        )
        .into());
    }
    if reviewer.trim().is_empty() {
        return Err("L'identifiant du reviseur ne peut pas etre vide.".into());
    }
    if comment.trim().is_empty() {
        return Err("Un commentaire de revue est requis pour conserver la justification.".into());
    }

    let report_bytes = fs::read(report_path)?;
    let report: serde_json::Value = serde_json::from_slice(&report_bytes)?;
    let finding_exists = report
        .get("findings")
        .and_then(serde_json::Value::as_array)
        .map(|findings| {
            findings.iter().any(|finding| {
                finding
                    .get("finding_id")
                    .and_then(serde_json::Value::as_str)
                    == Some(finding_id)
            })
        })
        .unwrap_or(false);
    if !finding_exists {
        return Err(format!("Constat introuvable dans le rapport : {finding_id}.").into());
    }

    let event = ReviewEvent {
        recorded_at: Utc::now().to_rfc3339(),
        report_sha256: compute_sha256(&report_bytes),
        finding_id: finding_id.to_string(),
        decision: decision.to_string(),
        reviewer: reviewer.to_string(),
        comment: comment.to_string(),
    };
    let log_path = PathBuf::from(format!("{}.reviews.jsonl", report_path.display()));
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    serde_json::to_writer(&mut log, &event)?;
    log.write_all(b"\n")?;
    log.sync_all()?;
    Ok(log_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_excerpt(text: &str) -> SourceExcerpt {
        SourceExcerpt {
            excerpt_id: "E0001".to_string(),
            crossref_id: "AL-CON-0123456789ab-P0001-E0001".to_string(),
            page: 1,
            char_start: 0,
            char_end: text.chars().count(),
            text: text.to_string(),
            matched_keywords: vec!["garantie".to_string()],
            route: ExcerptRoute::Ollama,
        }
    }

    #[test]
    fn invalid_model_execution_marks_report_partial_and_excerpt_unreviewed() {
        let excerpt = test_excerpt("La clause de résiliation prévoit une indemnité.");
        let execution = ExcerptExecution {
            excerpt_id: excerpt.excerpt_id.clone(),
            crossref_id: excerpt.crossref_id.clone(),
            mode: "ollama_generate",
            rule_id: None,
            model_output: Some(
                r#"{"findings":[],"no_target_clause_found":false,"uncertain_excerpts":[]}"#
                    .to_string(),
            ),
            total_duration_ns: Some(1),
            processing_error: Some(
                "Sortie incoherente : no_target_clause_found ne correspond pas a findings."
                    .to_string(),
            ),
        };

        let (status, error_count) = derive_analysis_status(&[execution]);
        let unreviewed = collect_unreviewed_excerpt_ids(
            &[excerpt],
            &[ExcerptExecution {
                excerpt_id: "E0001".to_string(),
                crossref_id: "AL-CON-0123456789ab-P0001-E0001".to_string(),
                mode: "ollama_generate",
                rule_id: None,
                model_output: Some("invalid response".to_string()),
                total_duration_ns: None,
                processing_error: Some("invalid response".to_string()),
            }],
            AnalysisMode::FullCoverage,
            &[],
        );

        assert_eq!(status, "PARTIAL");
        assert_eq!(error_count, 1);
        assert_eq!(unreviewed, vec!["E0001".to_string()]);
        assert_eq!(derive_no_target_clause_found(false, true), None);
    }

    #[test]
    fn keyword_triage_does_not_claim_no_target_when_excerpts_were_screened_only() {
        let mut excerpt = test_excerpt("Le contrat est signe.");
        excerpt.route = ExcerptRoute::NoKeywordCandidate;
        let executions = [ExcerptExecution {
            excerpt_id: excerpt.excerpt_id.clone(),
            crossref_id: excerpt.crossref_id.clone(),
            mode: "keyword_filter_no_candidate",
            rule_id: Some("CONTRACT_KEYWORD_SCREEN_V1"),
            model_output: None,
            total_duration_ns: None,
            processing_error: None,
        }];
        let unresolved = collect_unreviewed_excerpt_ids(
            &[excerpt],
            &executions,
            AnalysisMode::KeywordTriage,
            &[],
        );

        assert_eq!(unresolved, vec!["E0001".to_string()]);
        assert_eq!(
            derive_no_target_clause_found(false, !unresolved.is_empty()),
            None
        );
    }

    #[test]
    fn full_coverage_routes_screened_passages_to_the_model() {
        assert_eq!(
            effective_route(ExcerptRoute::NoKeywordCandidate, AnalysisMode::FullCoverage),
            ExcerptRoute::OllamaFullCoverage
        );
        assert_eq!(
            effective_route(
                ExcerptRoute::NoKeywordCandidate,
                AnalysisMode::KeywordTriage
            ),
            ExcerptRoute::NoKeywordCandidate
        );
    }

    #[test]
    fn uncertain_excerpts_remain_unresolved() {
        let excerpt = test_excerpt("Texte ambigü.");
        let uncertain = [UncertainExcerpt {
            excerpt_id: excerpt.excerpt_id.clone(),
            crossref_id: excerpt.crossref_id.clone(),
            source_page: excerpt.page,
            source_char_start: excerpt.char_start,
            source_char_end: excerpt.char_end,
            exact_source_text: excerpt.text.clone(),
        }];

        let unresolved =
            collect_unreviewed_excerpt_ids(&[excerpt], &[], AnalysisMode::FullCoverage, &uncertain);

        assert_eq!(unresolved, vec!["E0001".to_string()]);
        assert_eq!(derive_no_target_clause_found(false, true), None);
    }

    #[test]
    fn no_target_is_true_only_when_all_processed_excerpts_are_resolved() {
        assert_eq!(derive_no_target_clause_found(false, false), Some(true));
        assert_eq!(derive_no_target_clause_found(true, true), Some(false));
    }

    #[test]
    fn splits_pages_without_dropping_or_reordering_source_characters() {
        let source: String = (0..4000)
            .map(|index| char::from(b'a' + (index % 26) as u8))
            .collect();
        let document = CachedDocument {
            file_name: "test.txt".to_string(),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
            ocr_used: false,
            ocr_pages: Vec::new(),
            extraction_method: "plain_text_utf8_form_feed_pages".to_string(),
            extraction_tools: Vec::new(),
            pages: vec![source.clone(), String::new(), "page 3".to_string()],
            page_text_sha256: String::new(),
            cache_version: 3,
        };

        let excerpts = build_excerpts(&document);
        let reconstructed: String = excerpts
            .iter()
            .filter(|excerpt| excerpt.page == 1)
            .map(|excerpt| excerpt.text.as_str())
            .collect();

        assert_eq!(reconstructed, source);
        assert_eq!(excerpts[0].char_start, 0);
        assert_eq!(excerpts[1].char_start, MAX_EXCERPT_CHARS);
        assert_eq!(excerpts[1].page, 1);
        assert_eq!(excerpts[2].char_start, MAX_EXCERPT_CHARS * 2);
        assert_eq!(excerpts[3].page, 3);
        assert!(excerpts
            .iter()
            .all(|excerpt| excerpt.text.chars().count() <= MAX_EXCERPT_CHARS));
    }

    #[test]
    fn prefers_a_line_boundary_when_splitting_long_pages() {
        let text = format!("{}\n{}", "a".repeat(1790), "b".repeat(30));
        let document = CachedDocument {
            file_name: "test.txt".to_string(),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
            ocr_used: false,
            ocr_pages: Vec::new(),
            extraction_method: "plain_text_utf8_form_feed_pages".to_string(),
            extraction_tools: Vec::new(),
            pages: vec![text.clone()],
            page_text_sha256: String::new(),
            cache_version: 3,
        };

        let excerpts = build_excerpts(&document);

        assert_eq!(excerpts.len(), 2);
        assert!(excerpts[0].text.ends_with('\n'));
        assert_eq!(
            excerpts
                .iter()
                .map(|excerpt| excerpt.text.as_str())
                .collect::<String>(),
            text
        );
    }

    #[test]
    fn avoids_splitting_keyword_words_at_chunk_boundaries() {
        let text = format!("{} résiliation avec indemnité", "a".repeat(1798));
        let document = CachedDocument {
            file_name: "test.txt".to_string(),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
            ocr_used: false,
            ocr_pages: Vec::new(),
            extraction_method: "plain_text_utf8_form_feed_pages".to_string(),
            extraction_tools: Vec::new(),
            pages: vec![text],
            page_text_sha256: String::new(),
            cache_version: 3,
        };

        let excerpts = build_excerpts(&document);

        assert_eq!(excerpts[0].char_end, 1799);
        assert_eq!(excerpts[1].route, ExcerptRoute::Ollama);
        assert!(excerpts[1]
            .matched_keywords
            .contains(&"résiliation".to_string()));
    }

    #[test]
    fn keeps_a_contract_keyword_split_by_the_chunk_boundary_in_one_excerpt() {
        let text = format!(
            "{} changement de contrôle {}",
            "x".repeat(1780),
            "y".repeat(30)
        );
        let document = CachedDocument {
            file_name: "test.txt".to_string(),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
            ocr_used: false,
            ocr_pages: Vec::new(),
            extraction_method: "plain_text_utf8_form_feed_pages".to_string(),
            extraction_tools: Vec::new(),
            pages: vec![text],
            page_text_sha256: String::new(),
            cache_version: 3,
        };

        let excerpts = build_excerpts(&document);

        assert_eq!(excerpts.len(), 2);
        assert!(excerpts
            .iter()
            .all(|excerpt| excerpt.text.chars().count() <= MAX_EXCERPT_CHARS));
        assert_eq!(excerpts[0].route, ExcerptRoute::NoKeywordCandidate);
        assert_eq!(excerpts[1].route, ExcerptRoute::Ollama);
        assert!(excerpts[1]
            .matched_keywords
            .contains(&"changement de contrôle".to_string()));
    }

    #[test]
    fn rejects_inconsistent_model_output_and_unknown_categories() {
        let excerpt = test_excerpt("La clause est presente.");
        let inconsistent = ModelResponse {
            findings: Vec::new(),
            no_target_clause_found: false,
            uncertain_excerpts: Vec::new(),
        };
        assert!(validate_response(&inconsistent, &excerpt).is_err());

        let invalid_category = ModelResponse {
            findings: vec![ModelFinding {
                categories: vec!["AUTRE".to_string()],
                excerpt_id: "E0001".to_string(),
                extracted_fields: BTreeMap::new(),
                rationale: "Texte".to_string(),
            }],
            no_target_clause_found: false,
            uncertain_excerpts: Vec::new(),
        };
        assert!(validate_response(&invalid_category, &excerpt).is_err());
    }

    #[test]
    fn rejects_control_change_category_without_control_or_ownership_evidence() {
        let excerpt = test_excerpt(
            "Le changement de domicile ou de raison sociale n'entraine pas la rupture du contrat.",
        );
        let response = ModelResponse {
            findings: vec![ModelFinding {
                categories: vec!["CHANGEMENT_CONTROLE".to_string()],
                excerpt_id: excerpt.excerpt_id.clone(),
                extracted_fields: BTreeMap::new(),
                rationale: "Le changement entraine la rupture.".to_string(),
            }],
            no_target_clause_found: false,
            uncertain_excerpts: Vec::new(),
        };

        assert!(validate_response(&response, &excerpt).is_err());
    }

    #[test]
    fn accepts_control_change_category_with_explicit_control_evidence() {
        let excerpt =
            test_excerpt("En cas de changement de\r\ncontrôle du Locataire, le prêteur peut agir.");
        let response = ModelResponse {
            findings: vec![ModelFinding {
                categories: vec!["CHANGEMENT_CONTROLE".to_string()],
                excerpt_id: excerpt.excerpt_id.clone(),
                extracted_fields: BTreeMap::new(),
                rationale: "Le changement de contrôle constitue le déclencheur.".to_string(),
            }],
            no_target_clause_found: false,
            uncertain_excerpts: Vec::new(),
        };

        assert!(validate_response(&response, &excerpt).is_ok());
    }

    #[test]
    fn accepts_only_known_source_excerpt_ids() {
        let excerpt = test_excerpt("La clause est presente.");
        let response = ModelResponse {
            findings: vec![ModelFinding {
                categories: vec!["RESILIATION_PENALITES".to_string()],
                excerpt_id: "UNKNOWN".to_string(),
                extracted_fields: BTreeMap::new(),
                rationale: "La clause indique une penalite.".to_string(),
            }],
            no_target_clause_found: false,
            uncertain_excerpts: Vec::new(),
        };

        assert!(validate_response(&response, &excerpt).is_err());
    }

    #[test]
    fn product_warranty_rule_does_not_exclude_financial_guarantees() {
        assert!(is_product_warranty_exclusion(
            "Garantie des produits : réparation ou remplacement."
        ));
        assert!(!is_product_warranty_exclusion(
            "Garantie des produits : réparation ou remplacement. Une caution bancaire est aussi prévue."
        ));
        assert!(!is_product_warranty_exclusion(
            "Garantie des produits : réparation ou remplacement. Le contrat prévoit une durée ferme de cinq ans."
        ));
        assert!(!is_product_warranty_exclusion(
            "Aucune garantie des produits n'est accordée ; réparation ou remplacement selon les cas."
        ));
    }

    #[test]
    fn keyword_screen_separates_llm_candidates_from_unreviewed_text() {
        let document = CachedDocument {
            file_name: "test.txt".to_string(),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
            ocr_used: false,
            ocr_pages: Vec::new(),
            extraction_method: "plain_text_utf8_form_feed_pages".to_string(),
            extraction_tools: Vec::new(),
            pages: vec![
                "La facture est reçue et classée.".to_string(),
                "Résiliation anticipée avec indemnité.".to_string(),
            ],
            page_text_sha256: String::new(),
            cache_version: 3,
        };

        let excerpts = build_excerpts(&document);

        assert_eq!(excerpts[0].route, ExcerptRoute::NoKeywordCandidate);
        assert_eq!(excerpts[0].matched_keywords, Vec::<String>::new());
        assert_eq!(excerpts[1].route, ExcerptRoute::Ollama);
        assert!(excerpts[1]
            .matched_keywords
            .contains(&"résiliation".to_string()));
    }

    #[test]
    fn line_wrapped_pdf_clause_is_screened_without_rewriting_source_evidence() {
        let source = "ARTICLE 8\nCHANGEMENT     de\r\ncontrôle du preneur.";
        let document = CachedDocument {
            file_name: "test.txt".to_string(),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
            ocr_used: false,
            ocr_pages: Vec::new(),
            extraction_method: "plain_text_utf8_form_feed_pages".to_string(),
            extraction_tools: Vec::new(),
            pages: vec![source.to_string()],
            page_text_sha256: String::new(),
            cache_version: 3,
        };

        let excerpts = build_excerpts(&document);

        assert_eq!(excerpts.len(), 1);
        assert_eq!(excerpts[0].route, ExcerptRoute::Ollama);
        assert!(excerpts[0]
            .matched_keywords
            .contains(&"changement de contrôle".to_string()));
        assert_eq!(excerpts[0].text, source);
    }

    #[test]
    fn product_warranty_exclusion_uses_the_deterministic_route() {
        let document = CachedDocument {
            file_name: "test.txt".to_string(),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
            ocr_used: false,
            ocr_pages: Vec::new(),
            extraction_method: "plain_text_utf8_form_feed_pages".to_string(),
            extraction_tools: Vec::new(),
            pages: vec![
                "Garantie des produits : réparation ou remplacement du produit.".to_string(),
            ],
            page_text_sha256: String::new(),
            cache_version: 3,
        };

        let excerpts = build_excerpts(&document);

        assert_eq!(excerpts[0].route, ExcerptRoute::ProductWarrantyExclusion);
    }

    #[test]
    fn ollama_endpoint_must_be_loopback_http() {
        assert!(validate_local_ollama_url("http://127.0.0.1:11434").is_ok());
        assert!(validate_local_ollama_url("http://localhost:11434").is_ok());
        assert!(validate_local_ollama_url("https://example.com").is_err());
        assert!(validate_local_ollama_url("http://192.0.2.10:11434").is_err());
    }

    #[test]
    fn normalizes_uncertain_excerpt_objects_and_non_string_extracted_fields() {
        let raw = r#"{
            "findings": [{
                "categories": ["RESILIATION_PENALITES"],
                "excerpt_id": "E0004",
                "extracted_fields": {
                    "montant": 1200,
                    "actif": true,
                    "details": {"delai": "14 jours"}
                },
                "rationale": "Clause identifiee."
            }],
            "no_target_clause_found": false,
            "uncertain_excerpts": [
                {"excerpt_id": "E0004", "text": "Extrait incertain"}
            ]
        }"#;

        let parsed = parse_model_output(raw).unwrap();
        assert_eq!(parsed.uncertain_excerpts, vec!["E0004".to_string()]);
        let fields = &parsed.findings[0].extracted_fields;
        assert_eq!(fields.get("montant"), Some(&Some("1200".to_string())));
        assert_eq!(fields.get("actif"), Some(&Some("true".to_string())));
        assert_eq!(
            fields.get("details"),
            Some(&Some(r#"{"delai":"14 jours"}"#.to_string()))
        );
    }
}
