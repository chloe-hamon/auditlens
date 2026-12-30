# AuditLens — prototype d'analyse contractuelle

Démonstrateur local d'aide à la revue et à la documentation de clauses contractuelles (résiliation/pénalités, garanties/cautions/sûretés, changement de contrôle, durées/reconductions/engagements fermes). Il produit des pistes sourcées à vérifier par l'auditeur ; il ne formule ni conclusion juridique/comptable ni opinion d'audit.

> **Avertissement :** n'utilisez pas de documents client avec ce prototype. Les rapports et extraits source sont enregistrés en clair dans le workspace. Tout pilote réel exige une approbation sécurité, conformité et métier, ainsi qu'une vérification des conditions de licence du modèle.

## Périmètre actuel

- **Entrées :** fichiers texte UTF-8, PDF et images `png`/`jpg`/`jpeg`/`tif`/`tiff`. Les PDF passent par Poppler, avec OCR Tesseract `fra` sur les pages sans texte extractible ; une image seule ou un dossier d’images est OCRisé directement (sans parcours récursif des sous-dossiers).
- **Découpage et filtrage :** passages de 1 800 caractères Unicode max (avec recul pour éviter de couper un mot-clé détecté quand possible) ; `KEYWORD_TRIAGE` par défaut (filtre lexical élargi) ou `--full-coverage` (appel Ollama par passage, hors exclusion déterministe étroite de garantie produit).
- **Modèle :** Ollama local en loopback (proxy désactivé), par défaut `qwen2.5:3b`.
- **Sortie et revue :** rapport JSON (`SHA-256`, `CrossRef_ID`, route, offsets, statut initial en attente de revue) et journal CLI append-only `<rapport>.reviews.jsonl` lié au hash exact du rapport (non signé, non inviolable).
- **Fiche de travail :** `cargo run -- workpaper <rapport.json>` génère un brouillon Markdown. Avec `--template-xlsx`, elle peut aussi créer une copie préremplie de FT 1 ; elle exige un modèle `.xlsx` contenant une feuille `FT 1`, ne modifie pas le modèle et refuse d’écraser la sortie.
- **Statuts :** `analysis_status: COMPLETE` indique l'absence d'erreur technique de parsing/validation, pas l'exhaustivité ni la revue humaine. En cas d'erreur de validation/JSON sur un extrait, le rapport passe en `PARTIAL`, la sortie brute est conservée et `no_target_clause_found` reste à `null` en l'absence de constat valide.

## Limites connues

- **Couverture et mise en page :** le tri lexical n'est pas exhaustif ; les clauses sur plusieurs pages, tableaux mal extraits, césures atypiques ou tampons/images sur une page déjà textuelle peuvent être manqués.
- **OCR :** aucune coordonnée de zone/mot n'est conservée ; toute citation OCR doit être vérifiée visuellement sur le PDF original.
- **Sécurité et déploiement :** pas de cloisonnement par mission, chiffrement applicatif, registre inviolable, interface graphique, export Excel consolidé, profils bancaires/génériques ni mises à jour OTA. Le préremplissage FT 1 `.xlsx` est expérimental et doit être vérifié. Recette actuelle sur Windows uniquement (macOS non testé).

## Prérequis Windows

1. Installer Rust/Cargo, Ollama et Poppler (`pdfinfo`, `pdftotext`, `pdftoppm` dans `PATH`).
2. Installer Tesseract OCR avec le pack `fra` (ou pointer vers un dossier local via `TESSDATA_PREFIX`).
3. Vérifier l'environnement :
```powershell
pdfinfo -v
pdftotext -v
pdftoppm -v
tesseract --version
tesseract --list-langs
ollama pull qwen2.5:3b
ollama list
```

## Générer un brouillon de fiche de travail

Après analyse et revue, générez un fichier Markdown adjacent au rapport :

```powershell
cargo run -- workpaper 'C:\chemin\vers\rapport.json' 'C:\chemin\vers\rapport.json.reviews.jsonl'
```

Le journal de revue est facultatif s'il se trouve à côté du rapport sous le nom `<rapport>.reviews.jsonl` ; sinon, indiquez son chemin comme ci-dessus. Un journal explicitement fourni mais introuvable, mal formé ou associé à un autre hash fait échouer la commande. Le fichier créé (`<rapport>.workpaper.md`) reprend la source, les constats et les événements de revue validés. Les informations de mission, corroborations, constats manuels issus d'un autre classeur, conclusion et supervision restent à compléter et à rapprocher par l'équipe. Ce brouillon ne constitue pas, à lui seul, un élément probant suffisant au sens de la NEP 500.

Pour créer en plus une copie `.xlsx` du modèle de cabinet, fournir un modèle ayant un onglet `FT 1` :

```powershell
cargo run -- workpaper $reportPath $reviewPath --template-xlsx 'C:\chemin\vers\modele.xlsx' --xlsx-out 'C:\chemin\vers\fiche-remplie.xlsx' --dossier 'À renseigner' --cycle 'À renseigner' --exercice 'À renseigner'
```

Le format historique `.xls` doit d’abord être enregistré comme copie `.xlsx`. Le fichier modèle n’est pas modifié ; inspecter dans Excel la sortie avant toute utilisation. Le préparateur humain, les informations de mission manquantes et la conclusion ne sont pas inventés.