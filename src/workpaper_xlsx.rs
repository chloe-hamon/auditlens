use crate::workpaper::{ReviewEvent, WorkpaperOptions};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

struct CellUpdate {
    coord: String,
    value: String,
}

pub fn populate_ft1_xlsx(
    template_path: &Path,
    xlsx_out: &Path,
    report_path: &Path,
    report: &Value,
    report_sha256: &str,
    reviews: &[ReviewEvent],
    options: &WorkpaperOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    if !has_xlsx_extension(template_path) {
        return Err("Le modèle doit être un fichier .xlsx (le format historique .xls n'est pas pris en charge).".into());
    }
    if !has_xlsx_extension(xlsx_out) {
        return Err("Le fichier de sortie doit porter l'extension .xlsx.".into());
    }
    if let Some(parent) = xlsx_out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let document = report.get("document").unwrap_or(&Value::Null);
    let run = report.get("run").unwrap_or(&Value::Null);
    let metrics = report.get("coverage_metrics").unwrap_or(&Value::Null);
    let findings = report
        .get("findings")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let dossier = options
        .dossier
        .clone()
        .unwrap_or_else(|| "À renseigner par l’équipe de mission".to_string());
    let cycle = options
        .cycle
        .clone()
        .unwrap_or_else(|| "À définir par l’auditeur".to_string());
    let exercice = options
        .exercice
        .clone()
        .unwrap_or_else(|| "À renseigner".to_string());
    let seuil = options
        .seuil_signification
        .clone()
        .unwrap_or_else(|| "Non paramétré (POC)".to_string());

    let fait_par = "À renseigner par le préparateur humain".to_string();
    let date_revue = reviews
        .iter()
        .map(|ev| ev.recorded_at.as_str())
        .max()
        .map(|recorded_at| recorded_at.chars().take(10).collect::<String>())
        .unwrap_or_else(|| "À renseigner".to_string());

    let mut decisions_count: HashMap<&str, usize> = HashMap::new();
    for ev in reviews {
        *decisions_count.entry(ev.decision.as_str()).or_insert(0) += 1;
    }

    let report_name = report_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("rapport.json");

    let objectif_text = format!(
        "Cycle : {cycle} | Revue contractuelle assistée ({}, statut {}). Document : {}",
        str_val(run.get("analysis_mode")),
        str_val(report.get("analysis_status")),
        str_val(document.get("file_name"))
    );

    let travaux_lines = vec![
        format!("Rapport : {report_name} (SHA-256 : {report_sha256})"),
        format!("Source SHA-256 : {}", str_val(document.get("sha256"))),
        format!(
            "Modèle / Prompt : {} / {}",
            str_val(run.get("model")),
            str_val(run.get("prompt_version"))
        ),
        format!(
            "Couverture : {} passages | {} constats | {} non résolus | {} erreurs",
            str_val(metrics.get("total_excerpt_count")),
            findings.len(),
            str_val(metrics.get("unresolved_excerpt_count")),
            str_val(metrics.get("processing_error_count")),
        ),
        format!(
            "Journal JSONL : {} événement(s) (AMENDE={}, VALIDE={}, REJETE={}, A_COMPLETER={})",
            reviews.len(),
            decisions_count.get("AMENDE").copied().unwrap_or(0),
            decisions_count.get("VALIDE").copied().unwrap_or(0),
            decisions_count.get("REJETE").copied().unwrap_or(0),
            decisions_count.get("A_COMPLETER").copied().unwrap_or(0),
        ),
        "Détail complet dans .workpaper.md et le classeur de revue externe (rapprochement manuel)."
            .to_string(),
    ];

    let conclusion_text = format!(
        "Brouillon pré-rempli automatiquement (à valider par l'auditeur). \
         {} décision(s) AMENDE consignée(s) dans le JSONL. \
         Vérifier conditions particulières, pièces signées et corroborations avant conclusion NEP 500.",
        decisions_count.get("AMENDE").copied().unwrap_or(0)
    );

    let commentaires_text = format!(
        "Seuil indicatif : {seuil}. \
         Phase 2 POC : exécution locale, vérification SHA-256 active ; \
         chiffrement applicatif, cloisonnement multi-missions et journal inviolable non fournis."
    );

    let mut updates = vec![
        CellUpdate {
            coord: "A2".to_string(),
            value: dossier,
        },
        CellUpdate {
            coord: "AI1".to_string(),
            value: format!("AL-WP-{}", &report_sha256[..12]),
        },
        CellUpdate {
            coord: "J3".to_string(),
            value: objectif_text,
        },
        CellUpdate {
            coord: "A6".to_string(),
            value: exercice,
        },
        CellUpdate {
            coord: "A8".to_string(),
            value: fait_par,
        },
        CellUpdate {
            coord: "E8".to_string(),
            value: date_revue,
        },
        CellUpdate {
            coord: "A42".to_string(),
            value: conclusion_text,
        },
        CellUpdate {
            coord: "A56".to_string(),
            value: commentaires_text,
        },
    ];

    let travaux_start_row = 12_u32;
    for (idx, line) in travaux_lines.into_iter().enumerate() {
        let row = travaux_start_row + idx as u32;
        updates.push(CellUpdate {
            coord: format!("A{row}"),
            value: line,
        });
    }

    let src_file = File::open(template_path)?;
    let mut archive = ZipArchive::new(src_file)?;

    let target_sheet_path = resolve_ft1_sheet_path(&mut archive)
        .ok_or("Le modèle .xlsx ne contient pas de feuille nommée « FT 1 ».")?;
    if archive.by_name(&target_sheet_path).is_err() {
        return Err(
            "La relation de la feuille « FT 1 » pointe vers une feuille absente du classeur."
                .into(),
        );
    }

    let out_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(xlsx_out)?;
    let mut writer = ZipWriter::new(out_file);

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().to_string();
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes)?;

        let options_zip =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        writer.start_file(&name, options_zip)?;

        if name == target_sheet_path {
            let xml = String::from_utf8_lossy(&bytes);
            let patched = patch_worksheet_xml(&xml, &updates);
            writer.write_all(patched.as_bytes())?;
        } else {
            writer.write_all(&bytes)?;
        }
    }

    writer.finish()?;
    Ok(())
}

fn has_xlsx_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.eq_ignore_ascii_case("xlsx"))
        .unwrap_or(false)
}

fn resolve_ft1_sheet_path(archive: &mut ZipArchive<File>) -> Option<String> {
    let mut wb_xml = String::new();
    if let Ok(mut f) = archive.by_name("xl/workbook.xml") {
        let _ = f.read_to_string(&mut wb_xml);
    }
    let mut rels_xml = String::new();
    if let Ok(mut f) = archive.by_name("xl/_rels/workbook.xml.rels") {
        let _ = f.read_to_string(&mut rels_xml);
    }
    if wb_xml.is_empty() || rels_xml.is_empty() {
        return None;
    }

    let needle = "name=\"FT 1\"";
    let pos = wb_xml.find(needle)?;
    let window = &wb_xml[pos.saturating_sub(120)..(pos + needle.len() + 240).min(wb_xml.len())];
    let rid = extract_attr(window, "r:id")?;

    let id_needle = format!("Id=\"{rid}\"");
    let rpos = rels_xml.find(&id_needle)?;
    let rwindow = &rels_xml[rpos..rels_xml.len().min(rpos + 260)];
    let target = extract_attr(rwindow, "Target")?;
    let clean = target.trim_start_matches('/');
    if clean.starts_with("xl/") {
        Some(clean.to_string())
    } else {
        Some(format!("xl/{clean}"))
    }
}

fn extract_attr<'a>(haystack: &'a str, attr: &str) -> Option<&'a str> {
    let pat = format!("{attr}=\"");
    let start = haystack.find(&pat)? + pat.len();
    let end = haystack[start..].find('"')? + start;
    Some(&haystack[start..end])
}

fn patch_worksheet_xml(xml: &str, updates: &[CellUpdate]) -> String {
    let mut result = xml.to_string();
    for upd in updates {
        let escaped = xml_escape(&upd.value);
        if let Some(replaced) = replace_cell_in_xml(&result, &upd.coord, &escaped) {
            result = replaced;
        } else if let Some(inserted) = insert_cell_in_row(&result, &upd.coord, &escaped) {
            result = inserted;
        }
    }
    result
}

fn build_inline_cell_xml(coord: &str, escaped_value: &str, style_attr: Option<&str>) -> String {
    match style_attr {
        Some(style) => format!(
            "<c r=\"{coord}\" s=\"{style}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{escaped_value}</t></is></c>"
        ),
        None => format!(
            "<c r=\"{coord}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{escaped_value}</t></is></c>"
        ),
    }
}

fn replace_cell_in_xml(xml: &str, coord: &str, escaped_value: &str) -> Option<String> {
    let marker = format!("r=\"{coord}\"");
    let mut search_from = 0;
    while let Some(pos) = xml[search_from..].find(&marker) {
        let abs_pos = search_from + pos;
        let Some(tag_start) = xml[..abs_pos].rfind("<c ") else {
            search_from = abs_pos + marker.len();
            continue;
        };
        let Some(tag_end_rel) = xml[abs_pos..].find('>') else {
            search_from = abs_pos + marker.len();
            continue;
        };
        let tag_end = abs_pos + tag_end_rel;
        let tag_slice = &xml[tag_start..=tag_end];
        let style = extract_attr(tag_slice, "s");
        let replacement = build_inline_cell_xml(coord, escaped_value, style);

        if tag_slice.ends_with("/>") {
            let mut out = String::with_capacity(xml.len() + replacement.len());
            out.push_str(&xml[..tag_start]);
            out.push_str(&replacement);
            out.push_str(&xml[tag_end + 1..]);
            return Some(out);
        }
        if let Some(close_rel) = xml[tag_end..].find("</c>") {
            let close_end = tag_end + close_rel + "</c>".len();
            let mut out = String::with_capacity(xml.len() + replacement.len());
            out.push_str(&xml[..tag_start]);
            out.push_str(&replacement);
            out.push_str(&xml[close_end..]);
            return Some(out);
        }
        search_from = abs_pos + marker.len();
    }
    None
}

fn insert_cell_in_row(xml: &str, coord: &str, escaped_value: &str) -> Option<String> {
    let row_num: String = coord
        .chars()
        .skip_while(|c| c.is_ascii_alphabetic())
        .collect();
    if row_num.is_empty() {
        return None;
    }
    let row_marker = format!("<row r=\"{row_num}\"");
    let row_start = xml.find(&row_marker)?;
    let row_open_end = xml[row_start..].find('>')? + row_start + 1;
    let cell_xml = build_inline_cell_xml(coord, escaped_value, None);

    let mut out = String::with_capacity(xml.len() + cell_xml.len());
    out.push_str(&xml[..row_open_end]);
    out.push_str(&cell_xml);
    out.push_str(&xml[row_open_end..]);
    Some(out)
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn str_val(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => "non renseigné".to_string(),
        Some(v) => v.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_xlsx_templates_and_outputs() {
        assert!(has_xlsx_extension(Path::new("template.xlsx")));
        assert!(has_xlsx_extension(Path::new("template.XLSX")));
        assert!(!has_xlsx_extension(Path::new("template.xls")));
        assert!(!has_xlsx_extension(Path::new("template.xlsx.tmp")));
    }

    #[test]
    fn escapes_xml_text_for_workpaper_cells() {
        assert_eq!(xml_escape("A & B < C"), "A &amp; B &lt; C");
    }
}
