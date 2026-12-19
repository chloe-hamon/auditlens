# AuditLens — prototype d'analyse contractuelle

AuditLens est un démonstrateur local d'aide à la revue de clauses contractuelles. Il produit des pistes sourcées à vérifier par l'auditeur ; il ne formule ni conclusion juridique/comptable ni opinion d'audit.

## Périmètre actuel

- Entrée : fichier texte UTF-8 ; PDF textuels et PDF scannés pris en charge.
- Extraction PDF : Poppler (`pdfinfo`, `pdftotext`) extrait les pages ; les pages sans texte extractible sont rendues puis traitées localement par Tesseract (`fra`).
- Filtrage : toutes les pages sont segmentées en passages d'au plus 1 800 caractères Unicode. Le mode par défaut utilise un filtre lexical élargi pour réduire les appels à Ollama ; `--full-coverage` envoie aussi les passages sans mot-clé au modèle, sauf exclusion déterministe étroite de garantie produit.
- Modèle : Ollama local, par défaut `qwen2.5:3b`.
- Sortie : rapport JSON avec source, SHA-256, CrossRef_ID, mots-clés, route appliquée et statut initial en attente de revue.
- Robustesse : une réponse de modèle invalide est conservée dans le rapport avec son erreur ; le rapport est marqué `PARTIAL`, l'extrait reste non revu et l'indicateur d'absence de constat est laissé à `null`.
- Revue : commande CLI qui ajoute un événement dans un fichier JSONL séparé, lié au hash du rapport.

Les 1 800 caractères sont une taille maximale de passage, pas une limite de pages ni de tokens ; il n'existe pas de plafond de pages configuré, mais les documents volumineux restent contraints par la mémoire et le temps de traitement. Le filtre lexical normalise les espaces/sauts de ligne et les mots coupés par un trait d'union en fin de ligne uniquement pour le repérage ; les citations source gardent le texte extrait original. Le découpage évite aussi, dans les cas détectés, de couper un mot-clé lexical entre deux passages. La liste de mots-clés inclut des synonymes usuels, mais le tri reste non exhaustif : une clause répartie sur plusieurs pages, un tableau mal extrait, une césure atypique ou un vocabulaire absent de la liste peut être manqué.

Par défaut (`KEYWORD_TRIAGE`), un passage sans mot-clé est conservé dans le rapport avec la route `keyword_filter_no_candidate`, mais il n'est pas analysé sémantiquement par le modèle. C'est uniquement un résultat négatif du filtre lexical, pas une conclusion d'absence. Ces passages sont comptés comme non résolus ; si aucun constat n'est trouvé mais qu'il reste des passages non résolus, `no_target_clause_found` vaut `null`. Le mode `--full-coverage` soumet ces passages à Ollama, avec un appel par passage : il augmente le temps de traitement et n'élimine ni les limites du modèle ni la nécessité d'une revue humaine. Dans les deux modes, un résultat sans constat ne prouve pas l'absence de clause.

L'OCR ne s'applique qu'aux pages où l'extraction PDF ne retourne aucun texte ; une page contenant du texte plus un tampon ou une image n'est pas détectée comme nécessitant l'OCR. Les coordonnées de mots et de zones OCR ne sont pas conservées. Les profils bancaires/génériques, les exports Excel, l'interface graphique et les mises à jour OTA ne sont pas encore implémentés. Un rapport sans finding ne prouve pas l'absence de clause.

`analysis_status: COMPLETE` signifie uniquement que les traitements lancés se sont terminés sans erreur de parsing/validation ; il ne signifie pas que chaque passage a été envoyé au modèle ou qu'un auditeur a tout examiné. Le mode, la couverture, les compteurs d'appels et les passages non résolus sont indiqués séparément. Si une réponse de modèle ne passe pas l'analyse JSON ou les contrôles de cohérence, l'extrait est marqué en erreur, sa sortie brute est conservée et le traitement continue sur les autres passages. Le rapport indique alors `analysis_status: PARTIAL`, ajoute l'extrait à `unreviewed_excerpt_ids` et laisse `no_target_clause_found` à `null` lorsqu'aucun finding ne permet d'établir la présence d'une clause. Les erreurs de communication avec Ollama ou d'accès aux outils d'ingestion restent des erreurs bloquantes.

**N'utilisez pas de documents client avec ce prototype.** Les rapports et extraits source sont enregistrés en clair dans le workspace. Tout pilote réel exige une approbation sécurité, conformité et métier. Vérifiez également les conditions de licence du modèle avant tout usage en cabinet.

## Prérequis Windows

1. Installer Rust/Cargo et Ollama.
2. Pour l'ingestion PDF, installer Poppler et rendre `pdfinfo` et `pdftotext` accessibles dans `PATH`. Pour les PDF contenant des pages scannées, installer Tesseract OCR avec le pack de langue français `fra` ; `pdftoppm` doit aussi être accessible pour rendre les pages en images.
3. Vérifier les outils et les langues disponibles :

```powershell
pdfinfo -v
pdftotext -v
pdftoppm -v
tesseract --version
tesseract --list-langs
```

Le résultat de `tesseract --list-langs` doit contenir `fra`. Si le pack est dans un dossier séparé (par exemple `C:\Users\chloe\OneDrive\Documents\E4\HackAudit\tessdata`), indique ce dossier pour la session PowerShell avant de lancer AuditLens :

```powershell
$env:TESSDATA_PREFIX = 'C:\chemin\vers\le\dossier\tessdata'
tesseract --list-langs
cargo run -- analyze .\contrat_scanné.pdf
```

Le résultat doit maintenant inclure `fra`. AuditLens et les processus Tesseract héritent de cette variable pour la session. Les outils PDF/OCR restent locaux ; AuditLens les lance sans passer par un shell et applique un délai maximal par commande. Leur installation et leurs mises à jour doivent être effectuées depuis des sources approuvées par le cabinet.
4. Démarrer Ollama et installer le modèle une première fois :

```powershell
ollama pull qwen2.5:3b
ollama list
```

Le téléchargement initial requiert un accès réseau. Une fois les dépendances et le modèle présents, le parcours d'analyse interroge uniquement une instance Ollama HTTP en loopback ; les proxys sont désactivés dans le client Rust.

## Vérifier et analyser un document texte synthétique

Depuis PowerShell, dans le dossier `auditlens` :

```powershell
cargo test
cargo run -- analyze .\contrat_synthetique.txt
cargo run -- analyze .\contrat_synthetique.pdf
cargo run -- analyze --full-coverage .\contrat_synthetique.pdf
```

La commande `--full-coverage` est plus lente : elle appelle aussi le modèle pour les passages sans marqueur lexical. Le mode standard est préférable pour une première recette rapide ; comparer les deux rapports permet de relever les constats supplémentaires et les faux positifs éventuels.

Le rapport est créé dans `%LOCALAPPDATA%\AuditLens\workspace\reports\` par défaut. Le cache d'extraction est indexé par SHA-256 sous `cache\ingestion` ; il inclut le texte de page et une empreinte de ce texte. Les pages OCR sont consignées dans le rapport. Pour changer le modèle ou le répertoire :

```powershell
$env:AUDITLENS_MODEL = 'qwen2.5:3b'
$env:AUDITLENS_WORKSPACE = 'C:\AuditLens\workspace-local'
cargo run -- analyze .\contrat_synthetique.txt
```

Les exécutables peuvent être configurés individuellement si leurs noms ne sont pas dans `PATH` : `AUDITLENS_PDFINFO`, `AUDITLENS_PDFTOTEXT`, `AUDITLENS_PDFTOPPM` et `AUDITLENS_TESSERACT`. Pour vérifier l'ingestion seule sans appeler Ollama, lancez la commande CLI historique avec le chemin du fichier : `cargo run -- .\contrat_synthetique.pdf`.

Les décisions possibles sont `VALIDE`, `AMENDE`, `REJETE` et `A_COMPLETER`. Reprenez le chemin du rapport et le `finding_id` exacts affichés dans son JSON :

```powershell
$reportPath = 'C:\chemin\vers\rapport.json'
$report = Get-Content -Raw -Encoding UTF8 -LiteralPath $reportPath | ConvertFrom-Json
$findingId = $report.findings[0].finding_id
$reviewComment = "Source comparee au PDF original, passage verifie."
cargo run -- review $reportPath $findingId VALIDE auditeur $reviewComment
```

Ce court exemple suppose qu'au moins un finding existe ; sinon, aucun finding n'est à viser. Utiliser une variable de commentaire évite qu'une apostrophe incluse dans un argument entre apostrophes soit interprétée par PowerShell comme la fin de cet argument. L'événement est ajouté à côté du rapport dans `<rapport>.reviews.jsonl`. Il ne modifie pas le rapport initial et le journal n'est pas signé ni inviolable.

## Recette sur le jeu synthétique

Depuis le dossier parent `HackAudit` :

```powershell
.\auditlens\scripts\run_rust_contract_benchmark.ps1
.\auditlens\scripts\run_contract_benchmark.ps1
```

Les rapports et synthèses sont conservés dans `auditlens\auditlens_workspace\benchmark\`. Les scores obtenus sur cinq cas synthétiques ne sont pas généralisables et ne valident pas l'exactitude sémantique de tous les champs.

## Limites de déploiement

Le prototype n'est pas une application cabinet : il n'a ni cloisonnement par mission, chiffrement applicatif, registre inviolable ou interface de revue. Le texte OCR ne conserve pas les coordonnées de page ; toute citation extraite par OCR doit être comparée visuellement au PDF original. Le traitement ne détecte pas les images/tampons présents sur des pages qui contiennent déjà du texte extractible. Windows est le seul environnement de recette actuel ; macOS n'a pas été compilé ni testé.
