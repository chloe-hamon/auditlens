use crate::ingestion_ocr::compute_sha256;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
pub struct ReviewEvent {
    pub recorded_at: String,
    pub report_sha256: String,
    pub finding_id: String,
    pub decision: String,
    pub reviewer: String,
    pub comment: String,
}

#[derive(Debug, Clone, Default)]
pub struct WorkpaperOptions {
    pub template_xlsx: Option<PathBuf>,
    pub xlsx_out: Option<PathBuf>,
    pub dossier: Option<String>,
    pub cycle: Option<String>,
    pub exercice: Option<String>,
    pub seuil_signification: Option<String>,
}

#[allow(dead_code)]
pub fn export_workpaper(
    report_path: &Path,
    review_path: Option<&Path>,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    export_workpaper_with_options(report_path, review_path, &WorkpaperOptions::default())
}

pub fn export_workpaper_with_options(
    report_path: &Path,
    review_path: Option<&Path>,
    options: &WorkpaperOptions,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let report_bytes = fs::read(report_path)?;
    let report_sha256 = compute_sha256(&report_bytes);
    let report: Value = serde_json::from_slice(&report_bytes)?;
    let findings = required_array(&report, "findings")?;
    let finding_ids: HashSet<&str> = findings
        .iter()
        .filter_map(|finding| finding.get("finding_id").and_then(Value::as_str))
        .collect();
    if finding_ids.len() != findings.len() {
        return Err("Le rapport contient un finding_id absent ou duplique.".into());
    }

    let (review_path, explicit_review_path) = match review_path {
        Some(path) => (path.to_path_buf(), true),
        None => (
            PathBuf::from(format!("{}.reviews.jsonl", report_path.display())),
            false,
        ),
    };
    if explicit_review_path && !review_path.is_file() {
        return Err(format!(
            "Le journal de revue fourni est introuvable : {}",
            review_path.display()
        )
        .into());
    }
    let reviews = if review_path.exists() {
        let contents = fs::read_to_string(&review_path)?;
        parse_review_events(&contents, &report_sha256, &finding_ids)?
    } else {
        Vec::new()
    };

    let workpaper = render_workpaper(report_path, &report, &report_sha256, &reviews, options)?;
    let workpaper_path = PathBuf::from(format!("{}.workpaper.md", report_path.display()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&workpaper_path)?;
    file.write_all(workpaper.as_bytes())?;
    file.sync_all()?;

    if let Some(template_path) = &options.template_xlsx {
        let xlsx_out = options
            .xlsx_out
            .clone()
            .unwrap_or_else(|| PathBuf::from(format!("{}.ft1.xlsx", report_path.display())));
        crate::workpaper_xlsx::populate_ft1_xlsx(
            template_path,
            &xlsx_out,
            report_path,
            &report,
            &report_sha256,
            &reviews,
            options,
        )?;
    }

    Ok(workpaper_path)
}

fn required_array<'a>(
    value: &'a Value,
    field: &str,
) -> Result<&'a Vec<Value>, Box<dyn std::error::Error>> {
    value
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("Le champ requis '{field}' est absent ou invalide.").into())
}

fn parse_review_events(
    contents: &str,
    report_sha256: &str,
    finding_ids: &HashSet<&str>,
) -> Result<Vec<ReviewEvent>, Box<dyn std::error::Error>> {
    let mut reviews = Vec::new();
    for (index, line) in contents.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event: ReviewEvent = serde_json::from_str(line)
            .map_err(|error| format!("Événement JSONL invalide ligne {} : {error}", index + 1))?;
        if event.report_sha256 != report_sha256 {
            return Err(format!(
                "Empreinte de rapport incohérente dans l'événement JSONL ligne {}.",
                index + 1
            )
            .into());
        }
        if !finding_ids.contains(event.finding_id.as_str()) {
            return Err(format!(
                "Constat {} introuvable dans le rapport (événement ligne {}).",
                event.finding_id,
                index + 1
            )
            .into());
        }
        if !["VALIDE", "AMENDE", "REJETE", "A_COMPLETER"].contains(&event.decision.as_str()) {
            return Err(format!(
                "Décision invalide dans l'événement JSONL ligne {}.",
                index + 1
            )
            .into());
        }
        reviews.push(event);
    }
    Ok(reviews)
}

fn render_workpaper(
    report_path: &Path,
    report: &Value,
    report_sha256: &str,
    reviews: &[ReviewEvent],
    options: &WorkpaperOptions,
) -> Result<String, Box<dyn std::error::Error>> {
    let document = report
        .get("document")
        .ok_or("Le bloc document est absent du rapport.")?;
    let run = report
        .get("run")
        .ok_or("Le bloc run est absent du rapport.")?;
    let findings = required_array(report, "findings")?;
    let excerpts = required_array(report, "source_excerpts")?;
    let executions = required_array(report, "executions")?;
    let reviews_by_finding = index_reviews(reviews);
    let mut output = String::new();

    output.push_str("# Fiche de travail — analyse contractuelle assistée\n\n");
    output.push_str("> Document de travail généré à partir du rapport JSON et de son journal de revue. À relire, compléter et valider selon les procédures de mission ; ce document n’est pas une conclusion d’audit autonome.\n\n");
    output.push_str("## Dossier et objectif\n\n");
    output.push_str("| Champ du modèle | Valeur à renseigner / référence |\n|---|---|\n");
    push_table_row(
        &mut output,
        "DOSSIER / mission",
        options
            .dossier
            .clone()
            .unwrap_or_else(|| "À renseigner par l’équipe de mission".to_string()),
    );
    push_table_row(
        &mut output,
        "Cycle / objectif",
        options.cycle.clone().unwrap_or_else(|| {
            "À définir par l’auditeur selon le risque et l’assertion visés".to_string()
        }),
    );
    output.push_str("| REF | À renseigner selon l’indexation du dossier de travail |\n");
    push_table_row(
        &mut output,
        "Exercice clos le",
        options
            .exercice
            .clone()
            .unwrap_or_else(|| "À renseigner".to_string()),
    );
    push_table_row(
        &mut output,
        "Seuil de signification (indicatif)",
        options
            .seuil_signification
            .clone()
            .unwrap_or_else(|| "Non renseigné".to_string()),
    );
    output.push_str("| Fait par / date | À compléter par le préparateur humain |\n");
    output.push_str("| Revu par / date | À compléter selon le circuit de supervision |\n\n");

    output.push_str("## Source, extraction et exécution\n\n");
    output.push_str("| Champ | Valeur |\n|---|---|\n");
    push_table_row(
        &mut output,
        "Document source",
        string_value(document.get("file_name")),
    );
    push_table_row(
        &mut output,
        "SHA-256 source",
        string_value(document.get("sha256")),
    );
    push_table_row(
        &mut output,
        "Pagination",
        string_value(document.get("page_count")),
    );
    push_table_row(
        &mut output,
        "Extraction / OCR",
        format!(
            "{} ; OCR utilisé : {} ; pages OCR : {}",
            string_value(document.get("extraction_method")),
            string_value(document.get("ocr_used")),
            string_value(document.get("ocr_pages"))
        ),
    );
    push_table_row(
        &mut output,
        "Outils d’extraction",
        string_value(document.get("extraction_tools")),
    );
    push_table_row(
        &mut output,
        "Rapport JSON",
        report_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("rapport.json")
            .to_string(),
    );
    push_table_row(&mut output, "SHA-256 rapport", report_sha256.to_string());
    push_table_row(
        &mut output,
        "Version rapport / état technique",
        format!(
            "{} / {}",
            string_value(report.get("report_version")),
            string_value(report.get("analysis_status"))
        ),
    );
    push_table_row(
        &mut output,
        "Modèle / digest",
        format!(
            "{} / {}",
            string_value(run.get("model")),
            string_value(run.get("model_digest"))
        ),
    );
    push_table_row(
        &mut output,
        "Prompt / règles / mode",
        format!(
            "{} / {} / {}",
            string_value(run.get("prompt_version")),
            string_value(run.get("rules_version")),
            string_value(run.get("analysis_mode"))
        ),
    );
    push_table_row(
        &mut output,
        "SHA-256 du prompt",
        string_value(run.get("prompt_sha256")),
    );
    push_table_row(
        &mut output,
        "Version application / inférence",
        format!(
            "{} ; température : {} ; limite tokens : {}",
            string_value(run.get("app_version")),
            string_value(run.get("temperature")),
            string_value(run.get("num_predict"))
        ),
    );
    if let Some(metrics) = report.get("coverage_metrics") {
        push_table_row(
            &mut output,
            "Couverture",
            format!(
                "{} passages ; {} appels modèle ; {} filtrés sans appel ; {} exclusions déterministes ; {} non résolus ; {} erreurs",
                string_value(metrics.get("total_excerpt_count")),
                string_value(metrics.get("model_call_count")),
                string_value(metrics.get("screened_only_count")),
                string_value(metrics.get("deterministic_exclusion_count")),
                string_value(metrics.get("unresolved_excerpt_count")),
                string_value(metrics.get("processing_error_count"))
            ),
        );
    }
    output.push('\n');

    output.push_str("## Réalisation des travaux\n\n");
    output.push_str("1. Vérifier la concordance du PDF original, de son empreinte et de la pagination avec la pièce conservée au dossier.\n");
    output.push_str("2. Le programme extrait le texte, le segmente en passages et applique le mode de couverture consigné ci-dessus. Les constats ci-après sont des propositions du modèle ; leur citation et leur interprétation nécessitent une vérification humaine.\n");
    output.push_str("3. Examiner les constats et les décisions consignées séparément dans le journal JSONL. Les événements ci-dessous ont été vérifiés comme rattachés au hash exact du rapport ; ils ne modifient pas le JSON source.\n\n");
    output.push_str("> Les commentaires, classifications ou constats saisis dans un classeur de revue externe ne sont pas importés par cette commande. Les rapprocher séparément et les conserver dans le dossier ; ne pas les présenter comme des événements JSONL.\n\n");

    if findings.is_empty() {
        output.push_str("Aucun constat machine n’est présent dans le rapport. Cela ne démontre pas l’absence de clauses pertinentes.\n\n");
    }
    for finding in findings {
        let finding_id = string_value(finding.get("finding_id"));
        output.push_str(&format!(
            "### {} — {}\n\n",
            finding_id,
            string_value(finding.get("categories"))
        ));
        output.push_str("| Champ | Valeur |\n|---|---|\n");
        push_table_row(
            &mut output,
            "Page / extrait",
            format!(
                "{} / {}",
                string_value(finding.get("source_page")),
                string_value(finding.get("excerpt_id"))
            ),
        );
        push_table_row(
            &mut output,
            "Offsets caractères (début inclus, fin exclue)",
            format!(
                "{} / {}",
                string_value(finding.get("source_char_start")),
                string_value(finding.get("source_char_end"))
            ),
        );
        push_table_row(
            &mut output,
            "CrossRef_ID",
            string_value(finding.get("crossref_id")),
        );
        push_table_row(
            &mut output,
            "Priorité proposée",
            string_value(finding.get("review_priority")),
        );
        push_table_row(
            &mut output,
            "Champs extraits par IA",
            string_value(finding.get("extracted_fields")),
        );
        push_table_row(
            &mut output,
            "Rationale IA",
            string_value(finding.get("rationale")),
        );
        output.push_str("\n**Citation issue de l’extraction (à comparer au PDF original) :**\n\n");
        output.push_str("> ");
        output.push_str(&string_value(finding.get("exact_source_text")).replace('\n', "\n> "));
        output.push_str("\n\n**Revue humaine consignée :**\n\n");
        if let Some(events) = reviews_by_finding.get(finding_id.as_str()) {
            for event in events {
                output.push_str(&format!(
                    "- `{}` par `{}` le `{}` — {}\n  - Commentaire : {}\n",
                    event.decision,
                    markdown_escape(&event.reviewer),
                    event.recorded_at,
                    markdown_escape(&event.finding_id),
                    markdown_escape(&event.comment)
                ));
            }
        } else {
            output.push_str("- Aucune décision trouvée dans le journal lié à ce rapport ; statut à compléter par le réviseur.\n");
        }
        output.push('\n');
    }

    render_unresolved(&mut output, report, excerpts, executions)?;
    output.push_str("## Conclusion et supervision\n\n");
    output.push_str("- Conclusion sur l’objectif d’audit : à établir et documenter par l’auditeur à partir des éléments suffisants et appropriés ; aucune conclusion n’est générée par le modèle.\n");
    output.push_str("- Contrôles complémentaires, pièces corroborantes et éventuels avenants/conditions particulières : à renseigner.\n");
    output.push_str(
        "- Revue de supervision et date : à compléter selon la méthodologie du cabinet.\n",
    );
    output.push_str("- Le rapport et ce document dérivé ne constituent pas, isolément, une preuve suffisante et appropriée au sens de la NEP 500. Évaluer l’authenticité, la pertinence, la fiabilité et la suffisance de la pièce source ainsi que les travaux de corroboration.\n");
    Ok(output)
}

fn render_unresolved(
    output: &mut String,
    report: &Value,
    excerpts: &[Value],
    executions: &[Value],
) -> Result<(), Box<dyn std::error::Error>> {
    let unresolved: HashSet<String> = report
        .get("unreviewed_excerpt_ids")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    let excerpt_pages: HashMap<&str, String> = excerpts
        .iter()
        .filter_map(|excerpt| {
            Some((
                excerpt.get("excerpt_id")?.as_str()?,
                string_value(excerpt.get("page")),
            ))
        })
        .collect();

    output.push_str("## Passages non résolus / erreurs\n\n");
    if unresolved.is_empty() {
        output.push_str("Aucun passage n’est marqué non résolu dans le rapport ; cela ne signifie pas que l’auditeur a terminé sa revue.\n\n");
        return Ok(());
    }
    let execution_errors: HashMap<&str, String> = executions
        .iter()
        .filter_map(|execution| {
            let error = execution.get("processing_error")?;
            if error.is_null() {
                return None;
            }
            Some((
                execution.get("excerpt_id")?.as_str()?,
                string_value(Some(error)),
            ))
        })
        .collect();
    output.push_str("Ces passages ne doivent pas être interprétés comme des absences de clauses. Leur texte source et leurs repères restent consultables dans le rapport JSON.\n\n");
    let mut ids: Vec<&String> = unresolved.iter().collect();
    ids.sort();
    for excerpt_id in ids {
        let page = excerpt_pages
            .get(excerpt_id.as_str())
            .map(String::as_str)
            .unwrap_or("?");
        let error = execution_errors
            .get(excerpt_id.as_str())
            .map(|value| format!(" — erreur : {}", markdown_escape(value)))
            .unwrap_or_default();
        output.push_str(&format!("- `{excerpt_id}`, page {page}{error}\n"));
    }
    output.push('\n');
    Ok(())
}

fn index_reviews(reviews: &[ReviewEvent]) -> HashMap<&str, Vec<&ReviewEvent>> {
    let mut by_finding: HashMap<&str, Vec<&ReviewEvent>> = HashMap::new();
    for review in reviews {
        by_finding
            .entry(review.finding_id.as_str())
            .or_default()
            .push(review);
    }
    by_finding
}

fn push_table_row(output: &mut String, label: &str, value: String) {
    output.push_str(&format!(
        "| {} | {} |\n",
        markdown_escape(label),
        markdown_escape(&value)
    ));
}

fn markdown_escape(value: &str) -> String {
    value.replace('|', "\\|").replace(['\r', '\n'], " ")
}

fn string_value(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Null) | None => "non renseigné".to_string(),
        Some(value) => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn minimal_report() -> Value {
        json!({
            "report_version": "1.2",
            "document": {
                "file_name": "contrat.pdf",
                "sha256": "source-hash",
                "page_count": 2,
                "extraction_method": "pdftotext",
                "ocr_used": false,
                "ocr_pages": []
            },
            "run": {
                "model": "qwen2.5:3b",
                "model_digest": "model-digest",
                "prompt_version": "v4.1",
                "rules_version": "1",
                "analysis_mode": "FULL_COVERAGE"
            },
            "coverage_metrics": {
                "total_excerpt_count": 2,
                "model_call_count": 2,
                "screened_only_count": 0,
                "deterministic_exclusion_count": 0,
                "unresolved_excerpt_count": 1,
                "processing_error_count": 1
            },
            "findings": [{
                "finding_id": "F001",
                "categories": ["GARANTIE"],
                "source_page": 1,
                "excerpt_id": "E0001",
                "crossref_id": "X001",
                "review_priority": "HIGH",
                "extracted_fields": {},
                "rationale": "Rationale à vérifier",
                "exact_source_text": "Extrait exact"
            }],
            "source_excerpts": [
                {"excerpt_id": "E0001", "page": 1},
                {"excerpt_id": "E0002", "page": 2}
            ],
            "executions": [{
                "excerpt_id": "E0002",
                "processing_error": "Réponse invalide"
            }],
            "unreviewed_excerpt_ids": ["E0002"]
        })
    }

    #[test]
    fn refuses_review_events_linked_to_a_different_report_hash() {
        let findings = HashSet::from(["F001"]);
        let contents = r#"{"recorded_at":"2026-12-21T03:05:25Z","report_sha256":"different","finding_id":"F001","decision":"AMENDE","reviewer":"Nina","comment":"Correction"}"#;

        assert!(parse_review_events(contents, "expected", &findings).is_err());
    }

    #[test]
    fn accepts_only_valid_review_events_for_findings_in_the_report() {
        let findings = HashSet::from(["F001"]);
        let contents = r#"{"recorded_at":"2026-12-21T03:05:25Z","report_sha256":"expected","finding_id":"F001","decision":"AMENDE","reviewer":"Nina","comment":"Correction"}"#;

        let events = parse_review_events(contents, "expected", &findings).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].decision, "AMENDE");
    }

    #[test]
    fn escapes_markdown_table_delimiters_and_line_breaks() {
        assert_eq!(markdown_escape("a|b\nc"), "a\\|b c");
    }

    #[test]
    fn renders_workpaper_fields_findings_and_unresolved_passages() {
        let report = minimal_report();
        let output = render_workpaper(
            Path::new("rapport.json"),
            &report,
            "report-hash",
            &[],
            &WorkpaperOptions::default(),
        )
        .unwrap();

        assert!(output.contains("| Champ du modèle | Valeur à renseigner / référence |"));
        assert!(output.contains("| Champ | Valeur |"));
        assert!(output.contains("### F001 — [\"GARANTIE\"]"));
        assert!(output.contains("`E0002`, page 2 — erreur : Réponse invalide"));
        assert!(output.contains("classeur de revue externe ne sont pas importés"));
        assert!(output.contains("ne constituent pas, isolément, une preuve suffisante"));
    }

    #[test]
    fn reports_no_machine_findings_without_claiming_absence() {
        let mut report = minimal_report();
        report["findings"] = json!([]);

        let output = render_workpaper(
            Path::new("rapport.json"),
            &report,
            "report-hash",
            &[],
            &WorkpaperOptions::default(),
        )
        .unwrap();

        assert!(output.contains("Aucun constat machine n’est présent"));
        assert!(output.contains("Cela ne démontre pas l’absence de clauses pertinentes"));
    }
}
