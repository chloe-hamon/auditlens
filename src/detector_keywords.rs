use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuditProfileKind {
    Contracts,
    BankConfirm,
    Generic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectionResult {
    pub profile: AuditProfileKind,
    pub matched_keywords: Vec<String>,
    pub detected_ibans: Vec<String>,
    pub detected_amounts: Vec<String>,
    pub relevant_excerpts: Vec<(usize, String)>, // (numéro de page 1-based, extrait)
}

pub fn contract_clause_keyword_hits(text: &str) -> Vec<String> {
    const KEYWORDS: &[&str] = &[
        "résiliation",
        "resiliation",
        "résilier",
        "resilier",
        "résilié",
        "resilie",
        "rupture du contrat",
        "mettre fin au contrat",
        "pénalité",
        "penalite",
        "indemnité",
        "indemnite",
        "garantie",
        "garantie bancaire",
        "garantie autonome",
        "caution",
        "cautionnement",
        "se porte caution",
        "sûreté",
        "surete",
        "nantissement",
        "gage",
        "hypothèque",
        "hypotheque",
        "changement de contrôle",
        "changement de controle",
        "prise de contrôle",
        "prise de controle",
        "actionnariat",
        "remboursement anticipé",
        "remboursement anticipe",
        "exigible par anticipation",
        "déchéance du terme",
        "decheance du terme",
        "durée ferme",
        "duree ferme",
        "durée minimale",
        "duree minimale",
        "période ferme",
        "periode ferme",
        "durée",
        "duree",
        "reconduction",
        "tacite reconduction",
        "engagement ferme",
        "engagement",
        "préavis",
        "preavis",
        "renouvellement",
        "garant",
    ];
    let normalized = normalize_contract_text_for_matching(text);
    KEYWORDS
        .iter()
        .filter(|keyword| normalized.contains(**keyword))
        .map(|keyword| (*keyword).to_string())
        .collect()
}

pub(crate) fn normalize_contract_text_for_matching(text: &str) -> String {
    let lowercase = text.to_lowercase();
    let lines: Vec<&str> = lowercase
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let mut normalized = String::with_capacity(lowercase.len());

    for (index, line) in lines.iter().enumerate() {
        let is_hyphenated_line_end =
            index + 1 < lines.len() && (line.ends_with('-') || line.ends_with('\u{00ad}'));
        let content = if is_hyphenated_line_end {
            line.strip_suffix('-')
                .or_else(|| line.strip_suffix('\u{00ad}'))
                .unwrap_or(line)
        } else {
            line
        };
        normalized.push_str(content);
        if index + 1 < lines.len() && !is_hyphenated_line_end {
            normalized.push(' ');
        }
    }

    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn detect_and_filter(pages: &[String]) -> DetectionResult {
    let bank_keywords = [
        "confirmation bancaire",
        "solde",
        "iban",
        "bic",
        "découvert",
        "nantissement",
        "compte courant",
        "établissement",
    ];
    let full_lower = pages.join("\n").to_lowercase();

    let mut bank_hits = Vec::new();
    for kw in bank_keywords {
        if full_lower.contains(kw) {
            bank_hits.push(kw.to_string());
        }
    }

    let contract_hits = contract_clause_keyword_hits(&full_lower);

    // Priorité #1 : Contrats & engagements hors-bilan, puis Confirmations bancaires, sinon Générique
    let (profile, matched_keywords) =
        if !contract_hits.is_empty() && contract_hits.len() >= bank_hits.len() {
            (AuditProfileKind::Contracts, contract_hits)
        } else if !bank_hits.is_empty() {
            (AuditProfileKind::BankConfirm, bank_hits)
        } else {
            (AuditProfileKind::Generic, Vec::new())
        };

    let iban_re = Regex::new(r"\b[A-Z]{2}\d{2}(?:[\s-]?\w{4}){2,7}\b").unwrap();
    let amount_re = Regex::new(r"\b\d[\d\s.,]*\s?(?:EUR|€|USD|\$|GBP)\b").unwrap();

    let mut detected_ibans = Vec::new();
    let mut detected_amounts = Vec::new();
    let mut relevant_excerpts = Vec::new();

    for (idx, page_text) in pages.iter().enumerate() {
        let page_num = idx + 1;
        for cap in iban_re.find_iter(page_text) {
            let val = cap.as_str().trim().to_string();
            if !detected_ibans.contains(&val) {
                detected_ibans.push(val);
            }
        }
        for cap in amount_re.find_iter(page_text) {
            let val = cap.as_str().trim().to_string();
            if !detected_amounts.contains(&val) {
                detected_amounts.push(val);
            }
        }

        let trimmed = page_text.trim();
        if !trimmed.is_empty() {
            // Limite la taille d'extrait envoyée au LLM pour garder l'inférence rapide
            let excerpt: String = trimmed.chars().take(1800).collect();
            relevant_excerpts.push((page_num, excerpt));
        }
    }

    DetectionResult {
        profile,
        matched_keywords,
        detected_ibans,
        detected_amounts,
        relevant_excerpts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_keyword_screen_matches_accented_and_unaccented_text() {
        assert!(contract_clause_keyword_hits("Résiliation anticipée")
            .contains(&"résiliation".to_string()));
        assert!(contract_clause_keyword_hits("remboursement anticipe")
            .contains(&"remboursement anticipe".to_string()));
        assert!(contract_clause_keyword_hits("renouvellement du contrat")
            .contains(&"renouvellement".to_string()));
        assert!(contract_clause_keyword_hits("facture sans clause cible").is_empty());
    }

    #[test]
    fn contract_keyword_screen_normalizes_pdf_line_wraps_and_table_spacing() {
        assert!(
            contract_clause_keyword_hits("CHANGEMENT     de\r\ncontrôle")
                .contains(&"changement de contrôle".to_string())
        );
        assert!(contract_clause_keyword_hits("résilia-\ntion anticipée")
            .contains(&"résiliation".to_string()));
        assert!(contract_clause_keyword_hits("Durée          ferme")
            .contains(&"durée ferme".to_string()));
    }

    #[test]
    fn contract_keyword_screen_covers_common_clause_synonyms() {
        assert!(
            contract_clause_keyword_hits("prise de contrôle du locataire")
                .contains(&"prise de contrôle".to_string())
        );
        assert!(contract_clause_keyword_hits("cautionnement solidaire")
            .contains(&"cautionnement".to_string()));
        assert!(contract_clause_keyword_hits("déchéance du terme")
            .contains(&"déchéance du terme".to_string()));
        assert!(contract_clause_keyword_hits("durée minimale irrévocable")
            .contains(&"durée minimale".to_string()));
    }
}
