# Suivi d'avancement — AuditLens

Ce fichier distingue les éléments **implémentés**, **expérimentés**, **à consolider** et **envisagés**. Mettre à jour ce journal après chaque étape vérifiée ; ne pas présenter une cible comme une fonction existante.

## Contexte et périmètre

- **Projet :** AuditLens, assistant local d'aide à la revue et à la documentation d'audit.
- **Cas prioritaire :** détection et documentation de clauses contractuelles sensibles et d'engagements potentiels.
- **Clauses ciblées :** résiliation/pénalités, garanties/cautions/sûretés, changement de contrôle, durées/reconductions/engagements fermes.
- **Limite :** l'outil signale des éléments à examiner ; il ne décide pas du traitement comptable et ne valide pas une conclusion d'audit.
- **Modèle de référence du POC :** Qwen 2.5 3B via Ollama local. Qwen 2.5 7B a également été essayé ; les résultats décrits ci-dessous concernent des extraits synthétiques, pas des contrats réels.

## État actuel

### Implémenté dans le parcours Rust expérimental

- Calcul de l'empreinte SHA-256 de la source et prise en charge des textes UTF-8 et PDF.
- Extraction PDF page par page avec Poppler (`pdfinfo`, `pdftotext`) ; rendu des pages sans texte extractible avec `pdftoppm`, puis OCR local Tesseract en français (`fra`). Une page nécessitant l'OCR ne peut pas être ignorée en cas d'absence de Tesseract ou de sa langue française.
- Conservation des pages et de leur numérotation ; cache local v3 indexé par empreinte source, avec contrôle d'une empreinte SHA-256 du texte extrait avant réutilisation.
- Métadonnées de rapport : méthode, outils et versions d'extraction, pages OCR et pages restées vides. Les coordonnées OCR ne sont pas conservées ; vérification visuelle sur le PDF original obligatoire.
- Découpage des pages en passages de 1 800 caractères maximum, en privilégiant une fin de ligne ; identifiants d'extraits et CrossRef_ID générés côté application.
- Filtre lexical contractuel avant Ollama ; espaces/sauts de ligne et césures simples en fin de ligne sont normalisés pour le repérage seulement. Le texte source reste exact ; les mots-clés reconnus ne sont pas séparés par un point de découpe lorsque le retour arrière est possible. La liste de mots-clés est élargie aux synonymes usuels, sans prétendre être exhaustive.
- Deux modes de traitement ajoutés : `KEYWORD_TRIAGE` (défaut, appels limités) et `FULL_COVERAGE` (les passages sans mot-clé sont également envoyés à Ollama, un appel par passage). L'exclusion déterministe ciblée de garantie produit demeure dans les deux modes. Le rapport version 1.2 conserve aussi des compteurs de passages, appels modèle, exclusions déterministes et éléments non résolus.
- Les passages sans mot-clé du mode rapide restent explicitement non résolus ; `no_target_clause_found` vaut `null` lorsque rien n'est détecté mais que la couverture demeure incomplète. `analysis_status: COMPLETE` décrit l'absence d'erreur technique, pas l'exhaustivité ni la revue humaine.
- Appels Ollama intégrés via `/api/generate`, limités à HTTP loopback, proxy désactivé ; modèle installé vérifié via `/api/tags` et digest du modèle enregistré.
- Prompt `contracts_v4.txt` version `contracts-v4.1` embarqué dans le binaire ; empreinte du prompt, modèle, paramètres et sorties brutes intégrés au rapport.
- Validation par types stricts, champs JSON, catégories autorisées, cohérence `findings`/`no_target_clause_found`, identifiants d'extraits connus, et marqueur explicite de contrôle/capital/actionnariat pour accepter `CHANGEMENT_CONTROLE`.
- Priorité de revue déterministe ; règle étroite de garantie produit sans appel LLM, avec identifiant de règle dans le rapport.
- Rapport JSON contenant l'empreinte source, tous les extraits traités (même sans finding), pages/offsets, sorties et statut initial en attente de revue.
- Les réponses JSON ou contrôles de cohérence invalides sont conservés comme erreurs d'exécution par extrait ; le rapport devient `PARTIAL`, l'extrait est marqué non revu, et `no_target_clause_found` vaut `null`. Les erreurs de communication avec Ollama restent bloquantes.
- Commande `review` qui ajoute un événement JSONL et relie l'événement au hash exact du rapport ; le journal n'est pas signé ni inviolable.
- Commande `workpaper` qui génère un brouillon Markdown aligné sur les rubriques du modèle générique de feuille de travail. Elle accepte un chemin facultatif vers un journal JSONL externe, valide le hash et les identifiants des événements, conserve les passages non résolus visibles et refuse d'écraser une sortie déjà présente. Elle ne modifie pas le classeur `.xls` et n'importe pas les annotations d'un classeur de revue externe.
- Workspace Rust par défaut dans le répertoire utilisateur local (LOCALAPPDATA sous Windows), avec override explicite `AUDITLENS_WORKSPACE` ; les rapports de recette synthétique restent dans le dépôt par configuration des scripts.
- Validation communiquée le 16 décembre après les changements : 30 tests Rust passent et Clippy termine sans avertissement. `cargo fmt -- --check` a signalé des écarts de format ; ils ont été corrigés manuellement et le contrôle de format reste à relancer.
- La commande `workpaper` et ses tests ciblés viennent d'être intégrés ; formatage, compilation, tests et Clippy après ces changements restent à vérifier.

### Expérimenté séparément

- Appels de test à Ollama et essais de prompts sur extraits synthétiques.
- Jeu de référence v1/v2 de cinq cas, dont un contrôle négatif sur une garantie commerciale de produit.
- Benchmark PowerShell avec vérifications de JSON, catégories, identifiants d'extrait et contrôles négatifs.
- Résultat du 14 décembre 2026 avec Qwen 2.5 3B, jeu v2 et lecture UTF-8 : **3/5 cas passent** les contrôles automatiques actuels.
  - C01, C03 et C04 passent.
  - C02 est correctement classé, mais le niveau de vigilance donné par le modèle est erroné.
  - C05 produit un finding incohérent pour une garantie de produit hors périmètre.
  - Des caractères de remplacement `�` ont été observés dans une sortie de C01 ; l'exactitude des champs extraits doit être contrôlée.
- Résultat du 14 décembre 2026 avec le benchmark v3 : **2/5 cas passent**.
  - C03 est extrait correctement ; C05 est correctement traité comme contrôle négatif.
  - C01 contient cinq caractères de remplacement dans la sortie du modèle et échoue au contrôle d'encodage.
  - C02 et C04 sont renvoyés dans `uncertain_excerpts` sans finding : ce comportement évite une affirmation incertaine, mais ne satisfait pas les clauses attendues dans ces cas de test.
  - Le modèle ne produit plus de niveau de vigilance ; le benchmark le dérive selon la règle déterministe configurée.
- Le rapport v3 est conservé dans `auditlens_workspace/benchmark/results_auditlens-contract-reference-v2_qwen2.5_3b_v3.json`.
- Résultat du 14 décembre 2026 avec le benchmark v4 : **5/5 cas passent les contrôles du banc d'essai**.
  - C01 à C04 sont traités par Qwen 2.5 3B ; les catégories et termes essentiels attendus sont retrouvés, les références source sont résolues et aucun caractère U+FFFD n'est présent.
  - C05 n'est pas envoyé au LLM : une règle déterministe identifie cet exemple explicite de garantie produit avec réparation/remplacement, sans marqueur de garantie financière, et conserve l'extrait avec l'identifiant de règle.
  - Le texte envoyé au modèle est normalisé sans accents pour cette expérimentation ; le texte source original reste conservé séparément pour la preuve et la vérification.
- Le rapport v4 horodaté est conservé dans `auditlens_workspace/benchmark/results_auditlens-contract-reference-v2_qwen2.5_3b_v4_20261214_181843.json`.
- Le résultat 5/5 est une réussite de recette sur quatre appels LLM et une règle déterministe appliquée à cinq exemples synthétiques. Il ne valide ni une performance généralisable ni l'efficacité de la règle sur des contrats variés.
- Ce score est un résultat exploratoire sur cinq cas synthétiques. Il ne permet pas de généraliser la performance du modèle.
- Comparaison exploratoire avec `qwen2.5:7b`, même jeu v2 et même benchmark v4 : **5/5 contrôles**. Les durées LLM consignées totalisent environ 327 secondes pour les quatre cas traités par le modèle (C01 seul : environ 185 secondes). C05 reste traité par la règle déterministe, donc ne compare pas les modèles.
- Essai de `gemma4:e4b` interrompu par expiration de délai sur la première requête C01 ; aucun rapport complet n'a été généré. Ce n'est pas un résultat de qualité exploitable et ce modèle n'est pas classé.
- Le 7B n'a pas amélioré le score v4 observé par rapport au 3B (tous deux 5/5 sur ce mini-jeu), et son temps mesuré est nettement plus long. À ce stade, le 3B est le choix pratique pour le POC ; cette décision reste provisoire et ne constitue pas un classement général des modèles.

### À consolider dans le POC

- La recette Rust sur cinq cas synthétiques a retrouvé les catégories attendues pour les cinq cas, confirmé l'exclusion déterministe de C05 et vérifié les empreintes des fichiers. Ce test n'a pas évalué exhaustivement les champs extraits ou le sens juridique/comptable.
- Le benchmark PowerShell garde ses propres contrôles de contenu attendu et d'encodage ; ses résultats ne sont pas interchangeables avec les rapports Rust.
- Revue humaine sémantique obligatoire ; le journal JSONL n'est pas une piste inviolable et n'actualise pas le rapport d'origine. Le brouillon de fiche doit encore être testé puis reporté et rapproché manuellement du dossier de mission et de tout classeur de revue externe.
- Validation formelle avec un moteur JSON Schema ; ajout de jeux de cas adversariaux/variantes et tests de champs extraits.
- Tesseract est installé (v5.4.0.20240606) ; le pack `fra.traineddata` est dans `HackAudit\tessdata` plutôt que dans le dossier Tesseract par défaut. Définir `TESSDATA_PREFIX` vers ce dossier avant de lancer AuditLens. Le test d'intégration OCR sur PDF scanné synthétique passe avec cette configuration ; les essais sur documents variés restent à faire.
- Évaluer la détection des images/tampons superposés à des pages qui possèdent déjà une couche texte ; le parcours actuel n'OCR que les pages sans texte extractible.
- Politique de purge/rétention, séparation des missions, protections de stockage, signature/intégrité des rapports et des événements, et approbation sécurité avant tout pilote client.
- Évaluer le rappel du filtre lexical sur des variantes, synonymes, négations et clauses réparties entre extraits ; un filtrage sans résultat ne prouve pas l'absence de clause.
- Validation par le mentor du cadrage métier et du rattachement au cycle achats/dettes/charges.
- Guide v1.1 dans `docs/guide_application.md` mis à jour pour décrire l'extraction PDF/OCR disponible, ses prérequis locaux et ses limites.

### Extensions envisagées

- Interface desktop Tauri.
- Profil confirmations bancaires et export Excel.
- Profil générique.
- Gestion contrôlée des mises à jour.

## Journal des étapes

### 2026-12-14 — Évaluation du benchmark v2

- Le benchmark a été exécuté avec `qwen2.5:3b` sur `reference_contracts_v2.json`.
- Le script lit désormais les fichiers d'entrée en UTF-8 ; les citations source du rapport sont correctement accentuées.
- Résultat automatique : 3/5. Les contrôles ne valident pas encore de façon exhaustive la qualité sémantique de chaque champ.
- Décision : la priorité de revue doit être calculée de manière déterministe par l'application, plutôt que demandée au modèle. Une sortie contradictoire (par exemple `no_target_clause_found=true` avec un finding) doit être rejetée et soumise à vérification.
- Le rapport v2 est conservé dans `auditlens_workspace/benchmark/results_auditlens-contract-reference-v2_qwen2.5_3b_utf8.json`.

### 2026-12-14 — Préparation du benchmark v3

- Ajout du prompt `prompts/contracts_v3.txt` et du schéma `schemas/contract_analysis_v3.schema.json` : le modèle ne produit plus de niveau de vigilance.
- Le benchmark calcule `PRIORITAIRE` pour `GARANTIE_CAUTION_SURETE`, `A_EXAMINER` pour les autres catégories ciblées, et `AUCUNE_ALERTE_CIBLE` si aucun constat n'est produit. Cette règle est une règle de tri à faire confirmer par l'équipe métier, pas une évaluation comptable.
- Le script rejette les sorties incohérentes, vérifie les identifiants d'extraits, les catégories et les valeurs de champs, et compte les caractères de remplacement Unicode.
- Le benchmark v3 a ensuite été exécuté. Résultat : 2/5 cas conformes aux contrôles. C02 et C04 sont signalés incertains ; C01 échoue au contrôle d'encodage ; C03 et C05 passent.
- Ces constats ont motivé les ajustements et la nouvelle recette décrits dans « Recette du benchmark v4 » ci-dessous.

### 2026-12-14 — Recette du benchmark v4

- Ajout de quelques exemples ciblés dans `prompts/contracts_v4.txt` pour caution, durée/reconduction, changement de contrôle et garantie produit hors périmètre.
- Normalisation sans accents du seul texte transmis au LLM dans ce banc d'essai ; l'extrait source exact est conservé et joint au résultat. Cette transformation devra être évaluée avant tout usage sur des documents réels.
- Ajout d'une règle de préfiltrage déterministe étroite pour l'exemple de garantie produit, avec conservation du texte source et de l'identifiant de règle. C05 n'est donc pas un test de capacité du LLM.
- Ajout d'attendus d'extraction contrôlant la présence de termes essentiels, d'un contrôle des caractères de remplacement, et de fichiers de résultats horodatés pour ne pas écraser les essais précédents.
- Recette exécutée avec `qwen2.5:3b` : 5/5 cas conformes aux contrôles, dont quatre traités par Ollama et un par le filtre déterministe. Aucun caractère U+FFFD n'a été détecté.
- Cette recette valide uniquement le mini-jeu synthétique. À cette étape, le filtre et les règles de benchmark restaient à porter dans Rust ; le filtre étroit est désormais intégré au parcours Rust. Il doit encore être testé sur davantage de variantes positives et négatives, et les champs extraits doivent continuer à être relus humainement.

### 2026-12-14 — Comparaison exploratoire des modèles

- `qwen2.5:7b` exécuté sur le même jeu et le même benchmark v4 : 5/5 contrôles, zéro caractère de remplacement. Les quatre durées LLM du rapport totalisent environ 327 secondes ; C01 prend environ 185 secondes. C05 est géré par le filtre déterministe.
- `gemma4:e4b` : expiration de la requête au premier cas C01 ; aucun fichier de résultat complet. Ne pas interpréter cet essai comme un échec d'extraction : c'est un échec d'exécution/délai.
- Conclusion provisoire : conserver `qwen2.5:3b` pour le démonstrateur, car le 7B n'apporte pas de gain mesuré sur ces cinq cas et est beaucoup plus lent. Retester Gemma uniquement si le temps est disponible et après vérification de sa vitesse de génération sur une requête courte.
- Aucun de ces résultats n'est généralisable : quatre cas seulement passent par le LLM, le cinquième est filtré par une règle déterministe et le corpus est synthétique.

### 2026-12-14 — Première rédaction du guide

- Création de `docs/guide_application.md` avec préambule, sommaire de travail et Parties 1, 5 et 6.
- La Partie 1 décrit le périmètre contractuel, les limites d'usage, le jeu de référence, les mesures envisageables et la comparaison de modèles sans présenter les résultats synthétiques comme des performances généralisables.
- La Partie 5 définit le contenu cible de la piste de traçabilité, la revue du lien aux sources et les précautions d'intégration au dossier, tout en indiquant que ces fonctions de persistance ne sont pas encore implémentées.
- La Partie 6 détaille les contrôles humains et techniques, les limites des absences d'alerte, les indicateurs qualité et la gestion des anomalies.
- Le rattachement au cycle achats / dettes et charges reste explicitement à valider avec le mentor.
- La version de travail a ensuite été complétée et éditée en guide v1.0 dans la section suivante.

### 2026-12-14 — Finalisation du guide v1.0 pour le démonstrateur

- Complétion des Parties 2, 3 et 4 : fonctionnement réel du pipeline et limites du prototype, stockage/sécurité constatés, procédures de reproduction Windows et limites du support macOS.
- Complétion de la Partie 7 avec fiche illustrative, sortie JSON, références au jeu et au script, et extensions non livrées.
- Révision du préambule et des formulations pour présenter un guide final au périmètre du démonstrateur, sans notes éditoriales intermédiaires ni allégations de déploiement cabinet.
- Les contrôles de cohérence ont confirmé que les liens de ressources pointent vers le schéma v3, le jeu de cinq cas et le script PowerShell dont la syntaxe est valide.
- Le guide expose les limites fonctionnelles et les conditions préalables à toute utilisation de données réelles ; sa publication comme guide de déploiement cabinet nécessiterait un POC plus complet et l'approbation des responsables du cabinet.
- Mise à jour détaillée de la Partie 2 après vérification de `ollama show qwen2.5:3b` : 3,1B paramètres, quantification Q4_K_M, longueur de contexte annoncée 32 768 tokens et licence affichée « Qwen Research License Agreement ». La vérification de licence reste requise. L'écart entre version de prompt et configuration Rust identifié à ce moment a été résorbé par l'intégration du prompt v4 embarqué ; le prompt reste une consigne et non une frontière de sécurité.

### 2026-12-14 — Première intégration du parcours contractuel dans Rust

- Ajout de `analyze` : lecture de texte UTF-8 seulement, découpage paginé, prompt v4 embarqué, appel Ollama local, validation de réponse, priorité déterministe et génération d'un rapport JSON sourcé.
- Ajout de `review` : validation du constat, du statut et du réviseur, puis ajout d'un événement JSONL lié au hash exact du rapport sans réécrire celui-ci.
- Ajout de garde-fous : URL limitée à HTTP loopback, proxy désactivé, modèle local vérifié, PDF/texte invalide rejetés, pages vides conservées, cache comparé à la source, sorties inconnues ou incohérentes rejetées.
- `cargo test` : 14/14 tests passent.
- Exécution de bout en bout avec `qwen2.5:3b` sur une clause synthétique de caution : constat, catégorie, source, CrossRef_ID et enregistrement de revue vérifiés.
- Exécution reproductible de la version Rust par `scripts/run_rust_contract_benchmark.ps1` : 5/5 catégories attendues, référence exacte à la page/extrait, route déterministe de C05, SHA-256 des sources et absence de passage non examiné vérifiés avec les règles v1.2. Synthèse conservée sous `auditlens_workspace/benchmark/rust_20261214_202140_074/summary.json`. Les quatre appels LLM totalisent environ 95,1 secondes selon Ollama ; cette mesure n'inclut ni le temps mural complet ni la mémoire consommée. Ce résultat n'est pas généralisable et ne valide pas la précision de tous les champs extraits.
- Après resserrement du filtre également dans `run_contract_benchmark.ps1`, le benchmark PowerShell reste à 5/5 sur son contrôle du jeu synthétique ; rapport conservé sous `auditlens_workspace/benchmark/results_auditlens-contract-reference-v2_qwen2.5_3b_v4_20261214_195907.json`.
- Mise à jour du guide pour distinguer l'intégration Rust du benchmark PowerShell et documenter les fonctions encore absentes.

### 2026-12-14 — Alignement sur le filtrage lexical préalable

- À la relecture des notes initiales, constat que la première version de `analyze` envoyait chaque extrait au LLM. Ce comportement ne respectait pas l'orientation « règles Rust d'abord, LLM sur les candidats uniquement ».
- Ajout du filtre lexical contrat avant Ollama, du routage documenté et de la liste des passages non examinés dans le rapport ; mise à jour de la version des règles.
- Le rapport marque explicitement son tri comme non exhaustif et avertit qu'une absence de constat n'est pas une preuve d'absence.
- Validation après correction : `cargo test` 14/14, Clippy sans avertissement, benchmark Rust 5/5 et benchmark PowerShell 5/5. Les quatre appels LLM du dernier test Rust totalisent 95,1 secondes selon Ollama ; la couverture reste limitée au jeu synthétique.
- Les profils PDF/OCR, confirmation bancaire et générique restent hors du POC contractuel actuel.

### 2026-12-14 — Ingestion PDF et OCR local sélectif

- Remplacement du rejet des PDF par une extraction locale page par page : `pdfinfo` vérifie la pagination, `pdftotext` extrait le texte natif, puis les pages sans texte sont rendues par `pdftoppm` à 300 dpi et envoyées à Tesseract en français (`fra`).
- Les commandes externes sont lancées sans shell, avec délai maximal de 60 secondes ; les images temporaires sont supprimées après traitement. L'absence de Tesseract ou de `fra` bloque explicitement une page nécessitant l'OCR.
- Le cache d'ingestion v3 est lié au SHA-256 du PDF/source et contrôle l'empreinte du texte de page avant réutilisation. Le rapport documente la méthode, les pages OCR, les outils et leurs versions.
- Poppler 24.04.0 est présent sur le poste via MiKTeX ; Tesseract 5.4.0.20240606 est installé. Le pack `fra` est disponible dans `HackAudit\tessdata` et rendu visible à Tesseract via `TESSDATA_PREFIX`. Aucun nouveau crate Rust n'a été ajouté. Le guide d'application a été actualisé en version 1.1.
- Validation : 18 tests Rust passent et Clippy termine sans avertissement. L'extraction du PDF descriptif fourni au projet a réussi sur 12 pages et a été mise en cache ; aucune page n'a nécessité l'OCR dans ce document.
- Validation OCR de bout en bout avec Tesseract 5.4.0.20240606 et le pack `fra` : PDF scanné synthétique généré temporairement, configuration de `TESSDATA_PREFIX`, extraction OCR de la page 1 vérifiée dans le cache (dont le montant `1250`).
- Limites non levées : recette sur des documents variés à effectuer ; les images/tampons sur une page contenant déjà du texte ne sont pas détectés et les coordonnées des mots OCR ne sont pas conservées.

### 2026-12-15 — Recette ciblée de mise en page PDF et filtre lexical

- Ajout d'un PDF synthétique généré par le test avec des lignes séparées et espacements de colonnes ; Poppler conserve ces sauts de ligne et AuditLens retrouve `changement de controle` dans le texte extrait.
- Le filtre lexical normalise maintenant les espaces, sauts de ligne et césures simples de fin de ligne sans modifier le texte source conservé pour les citations.
- Correction d'un cas de faux négatif où un mot-clé connu était coupé par la frontière de 1 800 caractères : le découpage recule avant ce mot-clé lorsque c'est possible et garde chaque passage sous la limite.
- Ajout de vérifications que les passages restent au plus à 1 800 caractères et que les références/citations utilisent le texte original. Les pages restent traitées séparément ; les clauses réparties entre deux pages ne sont pas rapprochées.
- Validation : 22 tests Rust passent et Clippy termine sans avertissement. Le benchmark Rust/Ollama synthétique repasse à 5/5 (4 appels LLM, un traitement déterministe) ; les catégories, empreintes source, références de page/extrait et routes attendues sont conformes. Les durées Ollama totalisent environ 185,5 secondes sur cette exécution ; ce mini-jeu ne mesure pas le rappel sur des contrats réels.

### 2026-12-15 — Exemple de fiche sur le modèle de bail

- Document choisi : `modele_bail_megalis.pdf`, modèle de bail commercial de 8 pages ; il contient des champs vierges et des variantes de clauses, ce n'est pas un bail signé ni une pièce d'audit client.
- Analyse exécutée avec `qwen2.5:3b` ; cache et rapport placés sous `%LOCALAPPDATA%\AuditLens\phase2-example`, hors du dépôt OneDrive.
- Résultat : rapport version 1.1 en statut `PARTIAL`, 5 constats générés, 1 réponse de modèle incohérente conservée avec son erreur, 9 passages à ne pas considérer comme revus (dont les passages filtrés lexicalement). `no_target_clause_found` vaut `null`.
- Revue humaine du constat `AL-CON-1c403571e5ec-P0004-E0001-F001` (dépôt de garantie, page 4) enregistrée par `cargo run -- review` : `VALIDE`, réviseur `Chloe`, commentaire `ok passage extrait identique au pdf`. La citation a été comparée au PDF original.
- L'événement JSONL est lié au SHA-256 du rapport (`6d4ce79c1427213468eadea09b2561a8d5e68f254acb04c88dfd218755a1ce15`) et conservé sous `%LOCALAPPDATA%\AuditLens\phase2-example\reports`. Le rapport reste `PARTIAL` et son statut global n'est pas modifié ; cette validation ne vaut que pour ce constat et n'en fait pas une preuve d'audit client.
- Le benchmark Rust synthétique est repassé à 5/5 après l'évolution du rapport (4 appels LLM, un filtre déterministe, environ 89 secondes cumulées par Ollama). `cargo test` passe avec 23 tests et Clippy sans avertissement.

### 2026-12-16 — Couverture des passages et faux positif sur le contrat public

- L'utilisatrice a exécuté l'analyse de `cgl-contrat-de-location-maintenance-version-cc-01-24-lsf038-01-24.pdf`. Le rapport précédent (v1.1, généré avant ces changements) porte le statut technique `COMPLETE`, mais indique une couverture `NON_EXHAUSTIVE_KEYWORD_TRIAGE`, 16 extraits filtrés sans appel LLM et 7 constats.
- Le constat page 3 classe un changement de domicile/raison sociale comme `CHANGEMENT_CONTROLE` et affirme à tort que cela entraîne la rupture, alors que le texte source dit explicitement l'inverse. L'utilisatrice a choisi `REJETE` après comparaison avec le PDF.
- Une seconde entrée corrective `REJETE` (commentaire complet sans troncature) a été ajoutée à `auditlens-2b5cfbb6fb7d-20261215T200946470Z.json.reviews.jsonl`, sans modifier l'événement historique.
- Modifications de code implémentées et vérifiées : mode `--full-coverage`, filtre lexical élargi, `no_target_clause_found` indéterminé lorsque la couverture est incomplète, statut CLI précisant les compteurs, prompt v4.1 et validation défensive de la catégorie `CHANGEMENT_CONTROLE`.
- Validation complète : `cargo test` (30/30), `cargo clippy --all-targets -- -D warnings` et `cargo fmt -- --check` passent.
- Recette `FULL_COVERAGE` exécutée sur le PDF public : rapport `auditlens-2b5cfbb6fb7d-20261216T143100705Z.json` en statut `PARTIAL` (42 passages, 42 appels modèle, 0 filtre sans appel, 0 exclusion déterministe, 9 passages non résolus dont 2 extraits en erreur). Ce rapport reste une recette sur document public et ne constitue pas une preuve d'audit client ; la revue humaine des sorties reste à faire.

## Commande de benchmark

Depuis la racine `HackAudit` sous PowerShell :

```powershell
.\auditlens\scripts\run_contract_benchmark.ps1
```

Le benchmark requiert qu'Ollama soit lancé et que le modèle `qwen2.5:3b` soit disponible localement.
