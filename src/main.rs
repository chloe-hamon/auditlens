mod config;
mod contract_workflow;
mod detector_keywords;
mod ingestion_ocr;
mod workpaper;
mod workpaper_xlsx;

use config::AppConfig;
use contract_workflow::{analyze_file, append_review_event, AnalysisMode};
use detector_keywords::detect_and_filter;
use ingestion_ocr::ingest_with_cache;
use std::env;
use std::path::PathBuf;
use workpaper::{export_workpaper_with_options, WorkpaperOptions};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("analyze") => {
            let first_argument = args
                .next()
                .ok_or("Usage : cargo run -- analyze [--full-coverage] <fichier-texte-pdf-image-ou-dossier-images>")?;
            let (input_path, analysis_mode) = if first_argument == "--full-coverage" {
                let path = args
                    .next()
                    .map(PathBuf::from)
                    .ok_or("Chemin du document manquant apres --full-coverage.")?;
                (path, AnalysisMode::FullCoverage)
            } else if first_argument.starts_with("--") {
                return Err(format!("Option analyze inconnue : {first_argument}.").into());
            } else {
                (PathBuf::from(first_argument), AnalysisMode::KeywordTriage)
            };
            let config = AppConfig::default();
            if analysis_mode == AnalysisMode::FullCoverage {
                eprintln!(
                    "Attention : --full-coverage soumet aussi au modele les extraits sans mot-cle ; le temps de traitement augmente."
                );
            }
            let outcome = analyze_file(&input_path, &config, analysis_mode).await?;
            if outcome.analysis_status == "PARTIAL" {
                eprintln!(
                    "Attention : analyse partielle, {} extrait(s) en erreur. Verifiez les executions et les passages non revus dans le rapport.",
                    outcome.processing_error_count
                );
            }
            println!(
                "Traitement termine ({}, mode {}). Passages : {} ; appels modele : {} ; filtres sans appel : {} ; exclusions deterministes : {} ; passages non resolus : {}. Rapport en attente de revue humaine : {}",
                outcome.analysis_status,
                outcome.analysis_mode,
                outcome.total_excerpt_count,
                outcome.model_call_count,
                outcome.screened_only_count,
                outcome.deterministic_exclusion_count,
                outcome.unresolved_excerpt_count,
                outcome.report_path.display()
            );
            if analysis_mode == AnalysisMode::KeywordTriage {
                eprintln!(
                    "Couverture non exhaustive : les extraits filtres sans appel modele sont conserves comme non resolus ; une absence de constat n'est pas une preuve d'absence."
                );
            }
            Ok(())
        }
        Some("review") => {
            let report_path = args
                .next()
                .map(PathBuf::from)
                .ok_or("Usage : cargo run -- review <rapport.json> <finding_id> <decision> <reviseur> <commentaire>")?;
            let finding_id = args.next().ok_or("finding_id manquant.")?;
            let decision = args.next().ok_or("decision manquante.")?;
            let reviewer = args.next().ok_or("identifiant du reviseur manquant.")?;
            let comment = args.collect::<Vec<_>>().join(" ");
            let log_path =
                append_review_event(&report_path, &finding_id, &decision, &reviewer, &comment)?;
            println!("Evenement de revue ajoute : {}", log_path.display());
            Ok(())
        }
        Some("workpaper") => {
            let mut positional = Vec::new();
            let mut options = WorkpaperOptions::default();

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--template-xlsx" => {
                        options.template_xlsx = args.next().map(PathBuf::from);
                    }
                    "--xlsx-out" => {
                        options.xlsx_out = args.next().map(PathBuf::from);
                    }
                    "--dossier" => {
                        options.dossier = args.next();
                    }
                    "--cycle" => {
                        options.cycle = args.next();
                    }
                    "--exercice" => {
                        options.exercice = args.next();
                    }
                    "--seuil-signification" => {
                        options.seuil_signification = args.next();
                    }
                    _ => positional.push(arg),
                }
            }

            let report_path = positional
                .first()
                .map(PathBuf::from)
                .ok_or("Usage: auditlens workpaper <report.json> [reviews.jsonl] [--template-xlsx ...] [--xlsx-out ...] [--dossier ...] [--cycle ...] [--exercice ...] [--seuil-signification ...]")?;
            let review_path = positional.get(1).map(PathBuf::from);

            let output_path =
                export_workpaper_with_options(&report_path, review_path.as_deref(), &options)?;
            println!(
                "Fiche de travail generee depuis le rapport et les revues liees : {}",
                output_path.display()
            );
            if options.template_xlsx.is_some() {
                let xlsx_out = options.xlsx_out.clone().unwrap_or_else(|| {
                    PathBuf::from(format!("{}.ft1.xlsx", report_path.display()))
                });
                println!("Classeur Excel genere : {}", xlsx_out.display());
            }
            Ok(())
        }
        Some("-h") | Some("--help") => {
            print_help();
            Ok(())
        }
        first_argument => run_legacy_scan(first_argument.map(PathBuf::from)).await,
    }
}

async fn run_legacy_scan(target_file: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = AppConfig::default();

    let target_file = target_file.unwrap_or_else(|| PathBuf::from("sample_contrat.txt"));

    if !target_file.exists() {
        eprintln!(
            "Fichier introuvable : {}. Passe un chemin en argument : cargo run -- chemin/vers/fichier.txt",
            target_file.display()
        );
        return Ok(());
    }

    let (doc, from_cache) = ingest_with_cache(&target_file, &cfg.cache_dir).await?;
    let detection = detect_and_filter(&doc.pages);

    println!("=== AuditLens — Socle Ingestion & Détection ===");
    println!(
        "Fichier        : {} (from_cache = {})",
        doc.file_name, from_cache
    );
    println!("SHA-256        : {}", doc.sha256);
    println!(
        "Versions       : app={} | prompts={} | model={}",
        cfg.versions.app_version, cfg.versions.prompt_version, cfg.versions.model_version
    );
    println!("Profil détecté : {:?}", detection.profile);
    println!("Mots-clés      : {:?}", detection.matched_keywords);
    println!("IBAN détectés  : {:?}", detection.detected_ibans);
    println!("Montants       : {:?}", detection.detected_amounts);
    println!(
        "Extraits prêts : {} page(s)",
        detection.relevant_excerpts.len()
    );

    Ok(())
}

fn print_help() {
    println!(
        "AuditLens — assistant local de revue contractuelle\n\
         \n\
         Commandes :\n\
           cargo run -- analyze [--full-coverage] <fichier-ou-dossier-images> Analyse via Ollama et cree un rapport a revoir\n\
           cargo run -- review <rapport.json> <finding_id> <decision> <reviseur> <commentaire>\n\
           cargo run -- workpaper <rapport.json> [journal.reviews.jsonl] Cree un brouillon de feuille de travail\n\
           cargo run -- <fichier-ou-dossier-images>          Ancienne detection lexicale uniquement\n\
         \n\
         Decisions de revue : VALIDE, AMENDE, REJETE, A_COMPLETER\n\
         Par defaut, le filtre lexical limite les appels ; --full-coverage soumet aussi les passages sans mot-cle a Ollama.\n\
         PDF : Poppler requis ; OCR des pages sans texte / images : Tesseract avec le pack francais 'fra'."
    );
}
