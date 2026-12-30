# AuditLens — Guide d’application opérationnel

**Projet :** AuditLens — assistant local d’aide à la revue et à la documentation d’audit  
**Équipe :** ESIEE Paris — HackAudit 2026  
**Version :** 1.3  
**Périmètre du guide :** utilisation et reproduction du démonstrateur POC AuditLens

> **Statut et portée**
>
> Ce guide constitue la documentation complète du démonstrateur au périmètre décrit ici. Il ne présente pas AuditLens comme un logiciel prêt à être déployé sur des dossiers clients. Les fonctions absentes du POC sont identifiées comme telles ; elles ne sont ni supposées ni simulées comme étant disponibles.

## Sommaire

- Préambule — Objet, public et statut du guide
- Partie 1 — Mission d’audit et valeur ajoutée d’AuditLens
- Partie 2 — Fonctionnement de l’assistant d’analyse contractuelle
- Partie 3 — Architecture technique et protection des données
- Partie 4 — Installation et réalisation d’un dossier pilote
- Partie 5 — Traçabilité et intégration au dossier d’audit
- Partie 6 — Revue humaine et contrôle qualité
- Partie 7 — Annexes : exemples et éléments techniques

---

## Préambule — Objet, public et statut du guide

Ce guide décrit le périmètre, l’architecture, le protocole de recette et les modalités d’utilisation du démonstrateur AuditLens. Il s’adresse aux auditeurs, responsables de mission, personnes référentes en sécurité et membres de l’équipe technique.

AuditLens est un **outil d’assistance**, et non un système qui décide du traitement comptable d’une clause ou valide une conclusion d’audit. Les résultats produits doivent être rapprochés des documents sources et examinés par une personne compétente avant toute utilisation dans un dossier de travail.

Le POC comprend un parcours Rust expérimental qui ingère des fichiers texte UTF-8 et des PDF, extrait le texte page par page, applique un OCR local aux pages sans texte extractible, interroge Ollama, contrôle les réponses et génère un rapport sourcé à revoir. Une commande séparée consigne des événements de revue dans un fichier JSONL lié au rapport ; une autre génère un brouillon Markdown à reporter dans le modèle de feuille de travail du cabinet. L’interface de revue, le registre sécurisé et la chaîne de déploiement cabinet ne sont pas fournis. Le mode opératoire de ce guide permet de reproduire le démonstrateur sur des données synthétiques, et non de déployer le produit dans un cabinet ou de traiter des données clients.

Ce guide ne constitue pas un avis juridique, comptable, réglementaire ou de conformité. Toute utilisation opérationnelle en mission nécessiterait une validation préalable du cabinet, du responsable de mission et de ses fonctions compétentes en matière de sécurité et de protection des données.

---

## Partie 1 — Mission d’audit et valeur ajoutée d’AuditLens

### 1.1 Mission retenue et périmètre d’intervention

#### Finalité

AuditLens cible la revue de contrats afin d’aider l’équipe d’audit à repérer des stipulations qui pourraient révéler des obligations, des risques ou des engagements à examiner. La solution fournit des pistes documentées et rattachées à leur source ; elle ne se substitue ni à la lecture nécessaire du contrat ni au jugement professionnel de l’auditeur.

#### Rattachement à la mission

Le périmètre de démonstration porte principalement sur les contrats fournisseurs, accords-cadres, baux et contrats de financement comportant des clauses relatives aux engagements ou à des conséquences financières potentielles.

Pour cadrer le cas d’usage dans le périmètre d’un cycle comptable, le guide retient les **contrats fournisseurs associés au cycle achats / dettes et charges**. Les baux et contrats de financement restent des cas connexes portant sur des engagements, et ne sont pas assimilés automatiquement au cycle achats. Dans une mission réelle, le responsable de mission définit le rattachement en fonction de l’entité, des assertions visées et de l’organisation des travaux.

#### Périmètre fonctionnel prioritaire

Le POC cherche à repérer les catégories suivantes :

| Catégorie | Éléments à relever dans le contrat | Portée de l’alerte |
|---|---|---|
| Résiliation, pénalités et indemnités | Déclencheur, nature de la pénalité ou de l’indemnité, montant ou base de calcul lorsqu’ils sont indiqués | Signale une clause à examiner ; ne conclut pas sur son traitement |
| Garanties, cautions et sûretés | Partie garante, bénéficiaire, nature de la garantie et plafond ou montant disponible | Oriente la revue vers un engagement financier potentiel |
| Changement de contrôle | Événement déclencheur et conséquences contractuelles citées | Met en évidence les droits ou obligations attachés à l’événement |
| Durée, reconduction et engagement ferme | Durée initiale, mécanisme de reconduction, délai et modalité de dénonciation lorsqu’ils sont présents | Facilite l’identification des obligations contractuelles dans le temps |
| Remboursement anticipé associé | Dette ou solde visé, déclencheur et délai prévu | Signale une clause à rapprocher du contexte de mission |

#### Limites et exclusions

AuditLens ne décide pas :

- si une provision doit être comptabilisée ;
- si un engagement doit être présenté en annexe ;
- si une clause est juridiquement valide ou opposable ;
- si les éléments recueillis constituent, à eux seuls, un élément probant suffisant et approprié ;
- si une conclusion d’audit ou une certification peut être émise.

Ces décisions relèvent des professionnels responsables de la mission, à partir de l’ensemble des éléments disponibles et des normes applicables.

Les confirmations bancaires, l’export Excel consolidé multi-documents et le profil générique multi-documents restent des **extensions envisagées**. Un préremplissage expérimental d’une seule feuille FT 1 depuis un modèle `.xlsx` est désormais disponible ; il ne constitue ni un export consolidé ni une intégration sécurisée au dossier d’audit.

### 1.2 Analyse des clauses contractuelles et des engagements potentiels

#### Parcours fonctionnel visé

Le parcours d’analyse décrit par le POC est le suivant :

1. **Identifier le document** et calculer son empreinte afin de distinguer les versions et de repérer une réutilisation éventuelle du cache.
2. **Extraire le texte et ses repères** (page et identifiant d’extrait) : extraction PDF par Poppler, puis OCR Tesseract local des pages PDF sans texte extractible ; une image seule ou un dossier d’images est OCRisé directement.
3. **Repérer les passages candidats** à l’aide de règles déterministes et sélectionner des extraits ciblés.
4. **Filtrer les extraits par mots-clés**, puis demander au modèle local de structurer uniquement les candidats dans une réponse JSON contrôlée. Le modèle ne produit ni identifiant de preuve ni priorité de revue.
5. **Rattacher la sortie à la source originale** au moyen de l’identifiant d’extrait, de la page et du texte source conservé ; générer un CrossRef_ID à partir de l’empreinte du document et des repères de l’extrait. Conserver aussi les passages sans candidat, explicitement non examinés par le modèle.
6. **Calculer une priorité de revue** par règle déterministe, puis produire un rapport explicitement en attente de revue humaine.

Ce flux est maintenant implémenté dans une commande Rust sur des fichiers texte UTF-8, des PDF et des images prises en charge, sous réserve de la disponibilité des exécutables PDF/OCR locaux. Le benchmark PowerShell reste distinct et ne doit pas être confondu avec le comportement du parcours Rust. La revue est enregistrée dans un fichier annexe JSONL ; un brouillon Markdown et, en option, une copie `.xlsx` préremplie de la feuille FT 1 peuvent être générés. Il n’existe pas d’interface de revue, d’intégration au système de dossier d’audit ni de stockage approuvé pour des données de mission.

#### Jeu de référence utilisé pour la démonstration

Le jeu `reference_contracts_v2.json` contient cinq exemples synthétiques :

| Cas | Situation de référence | Résultat attendu |
|---|---|---|
| C01 | Indemnité forfaitaire en cas de résiliation anticipée | Repérer la clause et la base « trois loyers mensuels » |
| C02 | Caution solidaire plafonnée à 120 000 EUR | Repérer la caution, la partie garante et le montant |
| C03 | Changement de contrôle permettant le remboursement anticipé | Repérer le déclencheur, la conséquence et le délai |
| C04 | Durée ferme de cinq ans, reconduction annuelle et préavis | Repérer la durée, la reconduction et le préavis |
| C05 | Garantie commerciale de conformité avec réparation/remplacement | Ne pas la classer comme garantie financière cible |

Les cas C01 à C04 sont envoyés au LLM. C05 est traité par une règle déterministe de préfiltrage construite pour écarter un exemple explicite de garantie produit sans marqueur de garantie financière. C05 ne mesure donc pas la capacité du modèle.

Le benchmark v4 a obtenu **5 cas conformes sur 5 selon ses contrôles automatisés** avec Qwen 2.5 3B et, lors d’un essai séparé, avec Qwen 2.5 7B. Le résultat signifie que les catégories et termes essentiels attendus étaient présents, que les références de source et les sorties JSON passaient les contrôles, et qu’aucun caractère de remplacement n’était observé dans ces exécutions. Il ne prouve pas une exactitude générale : il s’agit de quatre appels LLM et d’un cas géré par une règle, sur des exemples synthétiques choisis à l’avance.

Le texte transmis au modèle est normalisé sans accents dans ce banc d’essai pour réduire les problèmes d’encodage observés lors des versions précédentes. Le texte original demeure séparément associé au résultat. Cette transformation doit être évaluée sur des documents représentatifs avant toute utilisation en conditions réelles ; elle ne doit pas remplacer la conservation ni la consultation de la source originale.

### 1.3 Méthode de mesure de la valeur et indicateurs

Les gains mentionnés dans les documents de conception (couverture accrue, baisse du temps de première revue ou amélioration de détection) sont des **hypothèses à mesurer**, et non des performances établies. Le mini-jeu de cinq cas sert à vérifier le fonctionnement du démonstrateur, pas à extrapoler des taux au portefeuille de contrats d’un cabinet.

Un essai exploratoire plus large a ensuite été communiqué par l’équipe : 11 fichiers (Contrat_1.pdf à Contrat_10.pdf et Contrat5scan, version scannée de Contrat_5). Il s’agit donc de 11 exécutions/documentations de fichiers, pas nécessairement de 11 contrats indépendants. D’après le tableau transmis, les 11 exécutions `KEYWORD_TRIAGE` sont techniquement `COMPLETE` et totalisent 423 passages, 309 appels LLM, 114 passages filtrés sans appel (27,0 %), 163 passages non résolus, 151 constats, une relance et aucune erreur. Le détail par fichier figure en Partie 6.3.

L’équipe rapporte une comparaison avant/après associée au passage à `contracts-v4.2` : 41 erreurs auparavant contre 0 dans les résultats communiqués, et 0/11 rapports `PARTIAL` contre 11/11 `COMPLETE`. Ce résultat mesure une amélioration de la fiabilité technique observée dans cet essai ; il ne valide pas la justesse sémantique des constats. Le total des passages non résolus passe, selon la même synthèse, de 160 à 163 (+3). Cette hausse n’est pas assimilable à une régression unique : l’équipe indique que certains passages auparavant en erreur sont maintenant classés incertains. Les valeurs avant/après par fichier ne sont disponibles ici que pour quelques exemples ; elles ne permettent pas une analyse détaillée de toutes les variations.

`COMPLETE` signifie ici que les traitements lancés n’ont pas produit d’erreur technique, et non que chaque passage a été interprété ou validé par un auditeur. En `KEYWORD_TRIAGE`, les 114 passages filtrés sans appel restent hors analyse sémantique LLM ; les passages incertains restent eux aussi à examiner. La couverture demeure donc non exhaustive, et l’absence de constat ne démontre pas l’absence d’une clause. Les résultats sont communiqués par l’équipe et ne sont pas recalculés indépendamment à partir des rapports bruts dans le cadre de cette mise à jour.

#### Protocole de comparaison recommandé

Pour une évaluation ultérieure sur un corpus plus représentatif :

1. Définir le périmètre du corpus et établir l’inventaire des documents reçus.
2. Faire annoter les clauses de référence par des personnes compétentes, avec page, citation exacte, catégorie et champs attendus.
3. Faire relire les annotations et documenter la résolution des désaccords.
4. Geler les versions du jeu, du prompt, du modèle et des règles avant l’essai.
5. Exécuter l’analyse sans modifier le jeu de référence.
6. Comparer les constats au référentiel, puis faire examiner les résultats et les omissions par l’auditeur.
7. Mesurer les temps humains selon une méthode identique pour la comparaison avec et sans outil.

#### Indicateurs à suivre

| Indicateur | Définition de travail | Précaution |
|---|---|---|
| Couverture documentaire | Documents traités sans erreur / documents éligibles reçus | Ne signifie pas que toutes les clauses pertinentes ont été trouvées |
| Rappel des clauses | Clauses pertinentes repérées / clauses pertinentes annotées | Nécessite un référentiel humain suffisamment fiable |
| Précision des alertes | Alertes pertinentes / alertes produites | À analyser par catégorie ; les faux positifs créent du travail de revue |
| Exactitude des champs | Champs essentiels correctement extraits / champs essentiels attendus | Vérifier montants, parties, durée, déclencheur et délai |
| Fidélité de la source | Résultats reliés au bon document, à la bonne page et à l’extrait source | Le texte source doit être conservé, pas reconstitué par le modèle |
| Taux de sortie exploitable | Réponses respectant le schéma et les règles de cohérence / réponses générées | Une réponse JSON valide peut néanmoins être sémantiquement fausse |
| Temps de traitement machine | Durée de traitement par document et par modèle | Distinguer chargement initial, temps d’inférence et erreurs |
| Temps humain de revue | Temps requis pour contrôler et finaliser les résultats | Comparer des dossiers et méthodes comparables |
| Taux d’escalade humaine | Résultats incertains, invalides ou contradictoires / résultats totaux | Un résultat incertain doit rester visible, pas devenir une absence d’alerte |

#### Comparaison exploratoire des modèles

Sur le jeu synthétique v2 et le benchmark v4 :

- Qwen 2.5 3B a passé 5/5 contrôles ; quatre cas passent par le LLM et C05 par la règle déterministe.
- Qwen 2.5 7B a également passé 5/5 contrôles dans un essai séparé, sans gain mesuré sur ce jeu. Les quatre appels LLM ont totalisé environ 327 secondes, C01 prenant environ 185 secondes.
- Gemma 4 e4b n’a pas produit de rapport complet : la première requête a expiré. Sa qualité n’a donc pas été évaluée.

Pour la démonstration décrite dans ce guide, Qwen 2.5 3B est retenu en raison de son temps de réponse plus favorable sans perte observée sur ces cinq cas. Ce choix n’est valable que pour les conditions de l’essai et doit être réévalué si le corpus, le matériel ou les critères de qualité changent.

---

## Partie 2 — Fonctionnement de l’assistant d’analyse contractuelle

### 2.1 Architecture fonctionnelle et répartition des rôles

AuditLens ne comporte pas actuellement plusieurs agents autonomes. Le démonstrateur combine des règles déterministes et un modèle de langage local, sans orchestration multi-agent.

| Composant | Rôle dans le démonstrateur | État |
|---|---|---|
| Ingestion Rust | Calcule l’empreinte, extrait les PDF avec Poppler, OCRise les images prises en charge et les pages PDF sans texte avec Tesseract `fra` | Implémentée ; dépend d’exécutables locaux et n’effectue pas d’OCR des images superposées à une couche texte PDF |
| Détection Rust | Recherche certains mots-clés et motifs, classe grossièrement le document et sélectionne des extraits | Implémentée dans le socle |
| Modèle local | Classe les extraits et extrait des champs structurés | Intégré à la commande Rust via Ollama `/api/generate` ; sortie contrôlée |
| Règle de priorité | Dérive une priorité de revue depuis les catégories reconnues | Implémentée dans le parcours Rust ; règle de tri à faire confirmer par le métier |
| Règle de garantie produit | Écarte une garantie produit explicite avec réparation/remplacement, sans autre indicateur cible ni formulation négative | Implémentée comme filtre déterministe étroit ; couverture limitée et non validée sur corpus réel |
| Revue humaine | Vérifie la source et les champs attendus | Commande CLI qui ajoute un événement JSONL lié au hash du rapport ; pas d’interface ni de journal inviolable |

Le parcours expérimental PowerShell envoie le texte de test normalisé sans accents. La commande Rust découpe chaque page en passages d’au plus 1 800 caractères Unicode, en privilégiant une fin de ligne ou un espace. Il n'y a pas de plafond de pages configuré. Pour le filtre lexical uniquement, les espaces et sauts de ligne sont normalisés et les mots coupés en fin de ligne par un trait d'union sont rapprochés ; le texte de source reste inchangé pour la citation. Lorsqu'un mot-clé reconnu serait séparé entre deux passages, le point de coupure est déplacé avant ce mot-clé si la mise en page le permet. Seuls les passages candidats sont envoyés à Ollama ; les autres restent dans le rapport comme non examinés par le modèle. Cette normalisation peut ajouter des candidats, notamment lorsque des colonnes de tableau sont aplaties, et ne garantit pas la détection des clauses réparties entre pages, des césures atypiques ou des termes absents de la liste. Une règle distincte traite le contrôle négatif de garantie produit. Chaque appel est indépendant ; aucun outil n’est transmis au modèle. La réponse est contrôlée puis reliée à la source conservée par l’application.

La séparation des responsabilités est essentielle : le modèle propose des catégories et des champs ; l’application doit assurer le rattachement à la source, appliquer les règles versionnées, valider la structure et enregistrer les résultats. Le modèle ne doit pas créer les identifiants de preuve ou décider de la validation humaine.

| Acteur | Responsabilité dans le processus décrit | État dans le POC |
|---|---|---|
| Auditeur / responsable de mission | Définit l’objectif, examine le contrat, vérifie les constats et décide des procédures et conclusions | Rôle défini dans le guide ; aucun écran ni circuit de visa intégré |
| Développement IA / data | Maintient prompts, schémas, tests, règles et versions du modèle ; analyse les erreurs techniques | Réalisé par l’équipe projet dans le prototype |
| Cybersécurité / conformité | Évalue environnement, flux, stockage, dépendances et mesures organisationnelles avant tout usage de données sensibles | Pas d’audit de sécurité ni d’autorisation de déploiement réalisés |
| Mentor | Aide à valider le rattachement métier, le protocole de preuve et les critères de contrôle | Validation métier encore attendue pour les choix concernés |

Cette répartition constitue le modèle de collaboration recommandé pour une mission. Elle ne signifie pas que des rôles ou droits applicatifs sont déjà configurés dans le POC.

#### Circuit de collaboration recommandé

1. **Cadrage de mission — responsable de mission et auditeur :** préciser l’objectif, le cycle, les assertions et les documents autorisés ; décider si la recherche de clauses apporte une procédure complémentaire utile.
2. **Préparation du corpus — auditeur et référent IA/data :** définir des cas positifs, négatifs et ambigus, annoter les clauses attendues avec leurs pages et citations, puis faire arbitrer les désaccords par un auditeur compétent.
3. **Validation technique et sécurité — référent IA/data et fonctions sécurité/conformité :** figer versions, prompts et règles ; vérifier l’emplacement de stockage, les flux, les dépendances, les accès et les conditions d’usage avant tout essai avec des pièces sensibles.
4. **Exécution pilote — opérateur et auditeur préparateur :** exécuter sur le jeu approuvé, conserver les rapports distincts, vérifier source/OCR/couverture, mesurer erreurs et temps, et consigner les anomalies sans réécrire les sorties.
5. **Revue et décision — réviseur et responsable de mission :** valider ou amender chaque constat utilisé, examiner les passages non résolus et les omissions connues, réaliser les corroborations nécessaires, puis décider si et comment le travail est conservé dans le dossier.
6. **Évolution — équipe technique, auditeur métier et sécurité :** toute modification de prompt, modèle, règles ou dépendances est versionnée, revue par les rôles concernés et rejouée sur le corpus de référence avant une nouvelle utilisation.

Ce circuit est une procédure proposée, pas un workflow automatisé du POC : l’application n’impose ni approbations par rôle, ni séparation des tâches, ni visa de mise en production.

### 2.2 Modèle local, paramètres d’inférence et gestion de la mémoire

#### Modèle retenu pour la démonstration

Le modèle de référence du POC est `qwen2.5:3b`, appelé via le service Ollama local. Les métadonnées retournées par `ollama show qwen2.5:3b` sur le poste de recette indiquent une architecture Qwen 2, environ 3,1 milliards de paramètres, une quantification `Q4_K_M`, une longueur de contexte annoncée de 32 768 tokens et une longueur d’embedding de 2 048. Ces métadonnées décrivent le modèle installé localement ; elles ne constituent pas une mesure de mémoire vive réellement consommée pendant l’inférence.

Les essais ont utilisé également `qwen2.5:7b`. Les deux ont passé les contrôles du mini-jeu v4 ; les appels du 7B étaient plus longs sans gain mesuré sur ces cinq cas. `gemma4:e4b` n’a pas pu être évalué, la première requête ayant expiré.

Ollama affiche pour le modèle Qwen une licence intitulée **Qwen Research License Agreement**. Les droits applicables doivent être examinés à partir du texte de licence distribué avec le modèle avant toute diffusion, utilisation commerciale ou utilisation en cabinet. Le fait que le modèle soit téléchargeable ou exécutable localement ne vaut pas autorisation juridique pour tous les usages.

Dans le script de benchmark et la commande Rust, les paramètres explicites sont une température de `0`, une limite de génération de `512` tokens, une réponse non diffusée en continu et le format JSON. Les requêtes sont indépendantes et ne fournissent qu’un extrait à la fois. Le rapport Rust enregistre le tag et le digest retourné par Ollama, la version et l’empreinte du prompt, la version de l’application, une version manuelle des règles, les paramètres d’inférence, l’empreinte SHA-256 du document, les sorties brutes et les extraits sources. La version d’Ollama et une empreinte des règles exécutables ne sont pas encore enregistrées. Une longueur de contexte annoncée n’est pas une garantie que tout contrat soit traité en une requête ni que sa lecture soit exhaustive.

La configuration Rust utilise par défaut `http://127.0.0.1:11434` et `qwen2.5:3b`. `AUDITLENS_MODEL` et `AUDITLENS_WORKSPACE` permettent de changer le modèle et le répertoire de travail ; `AUDITLENS_OLLAMA_URL` permet de configurer l’adresse, mais le programme rejette toute URL qui n’est pas HTTP loopback. Le prompt `contracts-v4.2`, conservé dans `contracts_v4.txt`, est embarqué dans le binaire Rust ; son empreinte est incluse au rapport. La version déclarée dans les métadonnées applicatives a été alignée sur cette version du prompt. Les rapports créés avant cet alignement gardent leurs métadonnées historiques et ne doivent pas être renommés comme s’ils avaient utilisé v4.2.

#### Mémoire

Le POC n’utilise pas de mémoire conversationnelle, de mémoire inter-mission ou de base vectorielle. Chaque extrait candidat est envoyé comme une requête indépendante. Aucune donnée issue d’une mission précédente n’est ajoutée au contexte. Le cache d’ingestion Rust est indexé par l'empreinte du fichier source et stocke les pages extraites (texte PDF natif ou OCR), les pages traitées par OCR, les outils et une empreinte de contrôle du texte mis en cache. Ce n’est ni une mémoire du modèle, ni une preuve que le document a été correctement lu. Les règles de purge et la durée de conservation du cache ne sont pas encore gérées par l’application.

Aucun embedding ni mécanisme RAG n’est actuellement actif dans le parcours démontré. Ces termes ne doivent pas être utilisés pour décrire les fonctionnalités effectivement présentes.

### 2.3 Prompt, garde-fous et sortie structurée

Le prompt expérimental du profil contrats est [contracts_v4.txt](../prompts/contracts_v4.txt), version `contracts-v4.2`. Il limite l’analyse à cinq catégories, interdit les conclusions comptables ou juridiques, traite le texte documentaire comme une donnée non fiable, rappelle la gestion des négations et précise qu’un changement de domicile, de raison sociale ou de lieu d’installation n’est pas un changement de contrôle en soi. Une validation Rust additionnelle exige un marqueur explicite de contrôle, de capital ou d’actionnariat pour accepter cette catégorie. La sortie suit la structure [contract_analysis_v3.schema.json](../schemas/contract_analysis_v3.schema.json). Le benchmark envoie ce texte comme un prompt concaténé via l’API de génération d’Ollama ; le mot « system » dans le script sert de séparateur textuel et ne correspond pas à un rôle de message séparé dans une API de conversation.

La sortie attendue comprend :

- `findings` : zéro ou plusieurs constats ;
- `categories` : une ou plusieurs catégories autorisées par constat ;
- `excerpt_id` : référence à un extrait fourni en entrée ;
- `extracted_fields` : champs textuels utiles à la compréhension de la clause ;
- `rationale` : explication courte et factuelle ;
- `no_target_clause_found` : indicateur cohérent avec l’absence de constat ;
- `uncertain_excerpts` : extraits nécessitant une vérification complémentaire.
- Dans le rapport applicatif (pas dans la réponse du modèle), `unreviewed_excerpt_ids`, les mots-clés détectés, la route de traitement et l’état de couverture lexical.

La commande Rust contrôle le JSON par des types stricts, les champs autorisés, les catégories, les identifiants d’extraits et des cohérences minimales. Si une réponse de modèle est invalide, sa sortie brute et l’erreur sont conservées dans `executions`, l’extrait est ajouté à `unreviewed_excerpt_ids` et le traitement continue sur les autres passages ; le rapport porte alors `analysis_status: PARTIAL`. Une erreur de communication Ollama demeure bloquante. Le code ne charge pas encore le fichier JSON Schema dans un validateur générique et ne vérifie pas la justesse sémantique des champs.

Deux modes de couverture sont disponibles. `KEYWORD_TRIAGE`, utilisé par défaut, fait un tri lexical rapide avec une liste élargie de mots-clés et synonymes ; les passages sans correspondance sont conservés dans le rapport mais ne sont pas analysés sémantiquement par le modèle. Ils sont marqués non résolus, et si aucun finding n’existe alors `no_target_clause_found` vaut `null`, jamais `true` par simple absence de mot-clé. `FULL_COVERAGE`, activé par `--full-coverage`, soumet également ces passages au modèle, un appel par passage, tout en conservant la règle déterministe étroite de garantie produit. Ce mode augmente le temps de calcul. Dans les deux modes, les extraits, leurs mots-clés et la route réellement suivie restent traçables ; une analyse sans finding n’établit pas à elle seule l’absence d’une clause. `analysis_status: COMPLETE` signifie seulement que les traitements lancés n’ont pas rencontré d’erreur technique, pas que l’analyse est exhaustive ou revue par un auditeur.

Le prompt constitue une consigne au modèle, pas une frontière de sécurité. Le traitement ne doit pas permettre au texte du contrat de déclencher des outils ou des actions ; ni le benchmark ni le parcours Rust ne fournissent d’outil au LLM. La transformation sans accents appliquée uniquement par le script de benchmark est un choix expérimental pour réduire les anomalies d’encodage rencontrées. Elle peut modifier des termes, noms propres ou distinctions importantes : elle doit donc être évaluée avant tout usage documentaire. Le parcours Rust utilise le texte UTF-8 d’origine et conserve les extraits exacts dans le rapport.

### 2.4 Outils connectés et dépendances

| Outil ou dépendance | Utilisation constatée |
|---|---|
| Rust et Cargo | Construction du socle CLI et gestion des dépendances Rust |
| `serde` / `serde_json` | Sérialisation des données et caches JSON |
| `sha2` | Calcul d’empreintes SHA-256 |
| `regex` | Motifs de détection dans le socle |
| `zip` | Lecture et réécriture du conteneur OOXML pour le préremplissage expérimental d’un modèle `.xlsx` |
| `reqwest` / `tokio` | Client HTTP asynchrone utilisé par le parcours Rust ; proxy désactivé et URL limitée à une adresse loopback |
| Ollama | Service local appelé par le benchmark PowerShell et la commande Rust ; endpoint `/api/generate` |
| PowerShell et `Invoke-RestMethod` | Appel séparé pour le benchmark de référence, contrôles et rapport de résultats sous Windows |
| Poppler (`pdfinfo`, `pdftotext`, `pdftoppm`) | Nombre de pages, extraction textuelle par page et rendu en image des pages nécessitant l'OCR |
| Tesseract OCR (`fra`) | OCR local des pages PDF où l'extraction Poppler ne retourne aucun texte ; le rapport consigne les pages traitées et la version de l'outil |

Poppler et Tesseract sont des exécutables externes, non des dépendances Rust verrouillées par `Cargo.lock`. Les versions présentes dans le rapport permettent de documenter l'environnement d'extraction. Le préremplissage XLSX est une fonction distincte et limitée au modèle FT 1 ; il ne fournit ni export consolidé ni intégration à un dossier électronique. Une base SQLite, Tauri et une API externe ne sont pas des outils opérationnels du parcours actuel.

---

## Partie 3 — Architecture technique et protection des données

### 3.1 Flux de traitement : démonstrateur et architecture cible

#### Flux réellement démontré

```text
Jeu synthétique JSON
        |
        +--> Lecture UTF-8 par le script PowerShell
        |
        +--> Normalisation sans accents de l'extrait envoyé
        |
        +--> Règle déterministe de démonstration pour C05
        |       (aucun appel au modèle)
        |
        +--> Ollama local /api/generate pour C01 à C04
        |
        +--> Contrôles JSON, catégorie, champs essentiels,
        |    cohérence, référence source et encodage
        |
        +--> Rapport JSON horodaté avec réponse et source
```

Le socle Rust suit ce parcours d'ingestion puis d'analyse :

```text
Fichier texte UTF-8, PDF, image ou dossier d’images -> SHA-256 -> cache local indexé par empreinte
                            -> PDF : pdfinfo + pdftotext, extraction page par page
                            -> pages sans texte : rendu pdftoppm à 300 dpi + Tesseract fra
                            -> images png/jpg/jpeg/tif/tiff : OCR direct Tesseract fra
                            -> validation UTF-8, pagination et empreinte du texte en cache
                            -> passages paginés (max 1 800 caractères Unicode, sans plafond de pages)
                            -> normalisation réservée au filtre lexical, citation source inchangée
                    -> Ollama local /api/generate ou règle déterministe
                    -> validation structurelle -> CrossRef_ID + priorité de revue
                    -> rapport JSON en attente de revue humaine
                    -> commande review -> journal JSONL lié au hash du rapport
                    -> commande workpaper -> brouillon Markdown
                                      -> optionnel : copie préremplie du modèle FT 1 en .xlsx
```

Les sauts de page d'un fichier texte sont représentés par un caractère form-feed. L'extraction PDF conserve la pagination Poppler ; les pages sans texte extractible sont envoyées à l'OCR local. Un fichier image pris en charge (`png`, `jpg`, `jpeg`, `tif`, `tiff`) est traité directement par Tesseract ; un dossier est parcouru au premier niveau seulement, et les images sont triées naturellement pour constituer les pages. Si l'OCR n'est pas installé ou si le pack `fra` manque, l'ingestion échoue explicitement au lieu de poursuivre avec une page scannée ignorée. Les pages PDF qui contiennent déjà du texte ne sont pas rendues : les tampons, signatures ou autres éléments image superposés à ce texte ne sont donc pas détectés automatiquement. Le rapport indique les pages passées à l'OCR, les outils et leurs versions, la méthode d'extraction et l'empreinte de la source (pour un dossier, calculée à partir des noms et empreintes des images). Les offsets restent des positions de caractères dans le texte extrait (y compris le texte OCR), début inclusif et fin exclusive ; aucune boîte de délimitation OCR n'est stockée. L'auditeur doit vérifier chaque passage OCR visuellement sur la page source. Il n'existe pas de plafond de pages dans le code ; le document complet est néanmoins chargé en mémoire et les outils externes ont des délais, ce qui impose une recette de performance sur les tailles de documents visées.

#### Extensions non encore livrées

La cible complète ajoute une interface de revue, un registre et l'intégration au dossier de mission. Le préremplissage du modèle FT 1 est expérimental et ne remplace ni cette intégration ni la revue de la feuille générée. L'ingestion PDF/OCR est un socle local dépendant d'outils installés séparément ; elle n'est pas une validation de complétude ou de qualité du document. Tout usage cabinet nécessite une recette sur des PDFs et images variés et une revue sécurité des versions Poppler, Tesseract et des modèles de langue.

### 3.2 Stockage, cache et séparation des dossiers

Pour la commande Rust, le répertoire par défaut est `%LOCALAPPDATA%\AuditLens\workspace` sous Windows, `$XDG_DATA_HOME/auditlens` sous Linux/macOS, ou `$HOME/.local/share/auditlens` si `XDG_DATA_HOME` n’est pas défini. `AUDITLENS_WORKSPACE` permet de choisir explicitement un autre emplacement. Le benchmark PowerShell utilise le workspace du projet pour ses données synthétiques.

```text
%LOCALAPPDATA%\AuditLens\workspace\
    cache/
      ingestion/
    reports/
      auditlens-<hash>-<date>.json
      auditlens-<hash>-<date>.json.reviews.jsonl
      auditlens-<hash>-<date>.json.workpaper.md
      auditlens-<hash>-<date>.json.ft1.xlsx   (si export XLSX demandé)

auditlens\auditlens_workspace\benchmark\
    results_*.json
    rust_<date>\
      input\
      reports\
      summary.json
```

Le cache d'ingestion est indexé par le SHA-256 du fichier source. Il contient les pages extraites, le statut et les numéros de pages OCR, les versions d'outils et une empreinte SHA-256 du texte des pages ; à chaque réutilisation, le hash source et l'empreinte du contenu en cache sont contrôlés. Cette empreinte détecte une corruption accidentelle mais n'est ni une signature ni une protection contre une modification malveillante du cache. Les rapports Rust contiennent les réponses brutes, les extraits utilisés, la méthode d'extraction, les outils et les pages OCR. Les fichiers JSONL de revue ajoutent un événement par décision avec l'empreinte des octets exacts du rapport lié.

Le journal JSONL est append-only par le comportement de la commande, mais il n’est ni signé ni inviolable ; le rapport n’est pas modifié lors de la revue. Il n’existe pas de séparation applicative garantie par identifiant de mission, de registre SQLite de preuves, de contrôle d’accès intégré, de chiffrement applicatif ou de mécanisme de purge à la clôture. L’arborescence du POC ne doit pas être interprétée comme une architecture de stockage approuvée par un cabinet.

Le projet se trouve actuellement sous un chemin OneDrive dans l’environnement de développement. Les fichiers de test sont fictifs ; **aucune donnée client ne doit être placée dans ce dossier**. Avant tout traitement de données réelles, un cabinet devrait choisir un emplacement explicitement approuvé, vérifier la synchronisation et les sauvegardes, définir les habilitations et appliquer ses règles de chiffrement et de rétention.

### 3.3 Sécurité, confidentialité et conformité

#### Mesures présentes et limites

- L’URL par défaut du service Ollama est l’adresse de boucle locale `127.0.0.1`.
- Le parcours Rust vérifie que l’URL reste en HTTP loopback et désactive la prise en compte des proxys HTTP de l’environnement.
- Le modèle du test est installé et exécuté localement.
- L'extraction PDF utilise Poppler et l'OCR sélectionné utilise Tesseract localement ; aucun service d'OCR distant n'est appelé. Les binaires et données de langue doivent être obtenus et mis à jour depuis des sources approuvées.
- Le traitement externe s'effectue sans shell, chaque exécution est limitée à 60 secondes et les images temporaires OCR sont supprimées après traitement. Cela ne remplace pas l'évaluation de vulnérabilités des parseurs PDF ni l'isolation du poste.
- Le jeu de benchmark décrit dans ce guide est synthétique.
- Ces garde-fous du client Rust ne remplacent pas un pare-feu, un durcissement du poste, un chiffrement des fichiers ou une gouvernance des accès.
- L’utilisation d’Ollama local ne suffit pas à démontrer l’absence de tout flux réseau ou la conformité de l’environnement.

#### Conditions préalables à un usage cabinet

Avant d’envisager un pilote avec des documents clients, le cabinet doit évaluer et approuver au minimum :

1. l’emplacement de stockage, les sauvegardes, la synchronisation cloud éventuelle et les habilitations ;
2. les flux réseau du poste, du moteur local et des dépendances, ainsi que l'origine et les versions de Poppler/Tesseract ;
3. l’intégrité et la provenance des exécutables, modèles, prompts, règles et données de langue ;
4. la gestion des journaux, fichiers temporaires et erreurs susceptibles de contenir du texte confidentiel ;
5. la durée de conservation, la purge, la restitution et la sauvegarde du dossier ;
6. les obligations de confidentialité, de secret professionnel, de protection des données et les règles internes applicables ;
7. l’information et la formation des utilisateurs sur les limites du système.

La qualification réglementaire applicable à un système d’IA dépend de son usage concret et de son contexte. Ce guide ne classe pas AuditLens au titre d’un régime réglementaire et ne revendique aucune certification. L’analyse doit être effectuée par les personnes compétentes du cabinet à partir des textes en vigueur.

### 3.4 Dépendances, versions et mises à jour

Le socle Rust déclare ses dépendances dans [Cargo.toml](../Cargo.toml) et leur résolution est enregistrée dans `Cargo.lock`. Poppler et Tesseract sont des exécutables externes ; aucun nouveau crate Rust n'est requis. Le rapport enregistre les versions des outils PDF/OCR utilisés. Le benchmark dépend d’Ollama et du modèle installé localement. Le guide de recette doit donc noter les versions de Rust/Cargo, d’Ollama, du modèle, des outils PDF/OCR et du script utilisées lors de chaque essai.

Une mise à jour d’un modèle, d’un prompt, d’une règle, d’une dépendance ou du binaire peut modifier les résultats. Pour comparer des exécutions, conserver un rapport distinct, daté, et documenter les versions exactes disponibles. Les résultats historiques ne doivent pas être réécrits au moment d’une mise à jour.

Le POC ne dispose pas de mécanisme OTA, de manifeste signé ni d’installateur. Les mises à jour contrôlées restent une perspective : elles devront être approuvées par le cabinet, vérifiées avant installation et suivies d’une nouvelle recette sur un jeu de référence versionné.

---

## Partie 4 — Reproduire le démonstrateur et réaliser la recette

### 4.1 Prérequis et limites matérielles

La recette documentée a été exécutée sous Windows avec PowerShell, Rust/Cargo, Ollama et le modèle local `qwen2.5:3b`. Le dossier de conception vise des postes de 32 Go de RAM, mais aucun seuil matériel minimal n’a été certifié. Les durées varient avec le processeur, la mémoire, le runtime et l’état de chargement du modèle.

Prérequis pour reproduire le benchmark :

- Windows et PowerShell ;
- Rust avec Cargo installé ;
- Ollama installé et démarré localement ;
- modèle `qwen2.5:3b` disponible (`ollama list`) ;
- accès local au service Ollama sur `127.0.0.1:11434` ;
- copie du dépôt AuditLens et de ses fichiers de test.

Prérequis supplémentaires pour analyser des PDF :

- Poppler avec `pdfinfo`, `pdftotext` et `pdftoppm` accessibles dans `PATH` ;
- Tesseract OCR et les données de langue française `fra` pour les documents comportant des pages scannées.

Les images `png`, `jpg`, `jpeg`, `tif` et `tiff` peuvent être traitées directement avec Tesseract ; un dossier d’images est pris en charge sans parcourir ses sous-dossiers. Pour le préremplissage Excel, le prototype attend un classeur `.xlsx` avec un onglet nommé `FT 1` ; le modèle fourni en ancien format `.xls` doit d’abord être ouvert et enregistré en `.xlsx`. Le classeur source n’est pas modifié.

Le benchmark nécessite le modèle local et son environnement. L’installation initiale du modèle peut nécessiter un téléchargement ; les essais ultérieurs peuvent être exécutés sans télécharger à nouveau le modèle, à condition qu’il demeure installé.

### 4.2 Installation et lancement selon le système

#### Windows — procédure testée

Depuis PowerShell :

```powershell
ollama list
```

Si le modèle manque, l’obtenir une fois puis vérifier sa présence :

```powershell
ollama pull qwen2.5:3b
ollama list
```

Exécuter le benchmark depuis la racine `HackAudit` :

```powershell
.\auditlens\scripts\run_contract_benchmark.ps1
```

Pour choisir un autre modèle installé :

```powershell
.\auditlens\scripts\run_contract_benchmark.ps1 -Model 'qwen2.5:7b'
```

Le rapport JSON est créé dans `auditlens\auditlens_workspace\benchmark\` sous un nom horodaté. Le script appelle le service local, utilise les cinq cas synthétiques et conserve les sorties détaillées.

Pour exécuter les mêmes cinq cas par la commande Rust intégrée et vérifier catégories, références source, mode déterministe et empreintes :

```powershell
.\auditlens\scripts\run_rust_contract_benchmark.ps1
```

Cette recette conserve un sous-dossier horodaté avec un rapport Rust par cas et `summary.json`. Elle ne vérifie pas l’exactitude sémantique complète des champs extraits.

Avant l'analyse PDF, vérifier les exécutables et le pack français :

```powershell
pdfinfo -v
pdftotext -v
pdftoppm -v
tesseract --version
tesseract --list-langs
```

Le résultat de `tesseract --list-langs` doit contenir `fra`. Si le fichier `fra.traineddata` est dans un dossier distinct du dossier Tesseract par défaut, définir `TESSDATA_PREFIX` dans le terminal PowerShell avant le lancement ; il doit pointer vers le dossier contenant le fichier :

```powershell
$env:TESSDATA_PREFIX = 'C:\chemin\vers\le\dossier\tessdata'
tesseract --list-langs
```

AuditLens et Tesseract héritent de cette variable pour la session en cours. Si un exécutable n'est pas dans `PATH`, son chemin peut être configuré avec `AUDITLENS_PDFINFO`, `AUDITLENS_PDFTOTEXT`, `AUDITLENS_PDFTOPPM` ou `AUDITLENS_TESSERACT`. AuditLens n'installe ni ne met à jour ces exécutables ; utiliser des sources approuvées et vérifier leurs versions.

Analyser un fichier texte UTF-8 ou un PDF avec le parcours intégré (Ollama doit être démarré et `qwen2.5:3b` installé) :

```powershell
Set-Location -LiteralPath 'C:\chemin\vers\HackAudit\auditlens'
cargo run -- analyze .\contrat_synthetique.txt
cargo run -- analyze .\contrat_synthetique.pdf
```

Analyser un scan image unique ou un dossier de pages image :

```powershell
cargo run -- analyze .\test_docs\phase2_corpus\Contrat5scan
```

Le dossier est parcouru au premier niveau, les images prises en charge sont triées naturellement et chaque image devient une page OCR. Cette commande ne signifie pas que l’OCR a été vérifié : comparer les citations, montants, négations et numéros au scan d’origine.

Pour soumettre également au modèle les passages sans mot-clé, utiliser le mode plus lent :

```powershell
cargo run -- analyze --full-coverage .\contrat_synthetique.pdf
```

L'ingestion seule peut être vérifiée sans appel au modèle avec `cargo run -- .\contrat_synthetique.pdf`. Le rapport est créé dans `%LOCALAPPDATA%\AuditLens\workspace\reports\` par défaut et doit être vérifié. Le modèle ou le répertoire de travail peuvent être configurés avant l’exécution :

```powershell
$env:AUDITLENS_MODEL = 'qwen2.5:3b'
$env:AUDITLENS_WORKSPACE = 'C:\chemin\vers\un-repertoire-local-approuve'
cargo run -- analyze .\contrat_synthetique.pdf
```

Les appels sont limités à une instance Ollama HTTP sur une adresse loopback ; la configuration d’un serveur distant est rejetée. Ne pas utiliser un chemin synchronisé ou non approuvé pour des données clients. Les décisions de revue sont ajoutées au fichier `<rapport>.reviews.jsonl` :

```powershell
$reportPath = 'C:\chemin\vers\rapport.json'
$findingId = 'AL-CON-<hash>-P0001-E0001-F001'
$reviewComment = "Source comparee au PDF original, passage verifie."
cargo run -- review $reportPath $findingId VALIDE auditeur $reviewComment
```

Valeurs permises : `VALIDE`, `AMENDE`, `REJETE`, `A_COMPLETER`. Remplacer le chemin et l’identifiant d’exemple par ceux affichés par l’analyse ; le commentaire et l’identifiant du réviseur sont requis. L’usage d’une variable évite qu’une apostrophe dans le commentaire termine prématurément une chaîne PowerShell entre apostrophes. Une commande historique `cargo run -- .\fichier.txt` conserve seulement l’ancienne détection lexicale ; elle n’appelle pas Ollama.

#### macOS — état de support

Le projet n’a pas été construit ni testé sous macOS dans le cadre de cette recette. Le dépôt ne fournit pas d’application desktop ni d’installateur macOS. Un poste macOS nécessiterait l’installation indépendante de Rust/Cargo et d’Ollama, le téléchargement du modèle compatible puis des essais de compilation et d’exécution spécifiques. Les commandes PowerShell du benchmark ne constituent pas une procédure macOS certifiée ; une adaptation du script et une recette propre à cette plateforme seraient nécessaires.

En conséquence, ce guide ne revendique pas à ce stade un déploiement Windows et macOS équivalent ou supporté.

### 4.3 Configuration initiale et recette sur jeu pilote

La procédure de benchmark ci-dessous utilise le jeu synthétique fourni. Les essais exploratoires sur Contrat_1 à Contrat_10 et Contrat5scan sont documentés séparément en Parties 1.3 et 6.3, d’après les résultats communiqués par l’équipe. Le script PowerShell vérifie les attendus détaillés du mini-jeu. La commande Rust est également passée sur les cinq extraits : les catégories attendues, le contrôle négatif déterministe et les empreintes des sources ont été vérifiés. Ces tests vérifient le fonctionnement de ce petit jeu ; ils ne qualifient pas une mission d’audit réelle.

#### Étapes de recette

1. Vérifier la disponibilité du modèle avec `ollama list`.
2. À la racine `auditlens`, exécuter `cargo test` et vérifier que tous les tests terminent sans échec.
3. Depuis PowerShell, lancer le script du benchmark.
4. Vérifier que les cinq cas ont été traités et qu’un chemin de rapport est affiché.
5. Ouvrir le rapport JSON du benchmark et vérifier, pour chaque cas :
   - `json_valid` et `output_shape_valid` ;
   - `category_match` et `extraction_evidence_match` ;
   - `source_excerpt_reference_match` ;
   - `text_encoding_clean` et `replacement_character_count` ;
   - `execution_mode`, qui distingue l’inférence LLM du filtre déterministe ;
   - les champs extraits et la source résolue.
6. Exécuter également `cargo run -- analyze <fichier-texte-UTF8>` sur une copie d’un cas synthétique, puis vérifier le SHA-256, le digest du modèle, l’empreinte du prompt, les pages, les offsets, le texte exact, le CrossRef_ID et le statut `EN_ATTENTE_REVUE`.
7. Ajouter un événement de revue sur ce rapport synthétique et vérifier le contenu du JSONL et son `report_sha256`.
8. Comparer les champs sémantiques avec les attendus du jeu ; ne pas se limiter au total affiché.
9. Conserver chaque rapport sous un nom distinct et consigner les versions et conditions d’exécution.

Le résultat v4 de référence pour Qwen 2.5 3B est 5/5 selon les contrôles configurés, avec quatre cas traités par le LLM et un cas traité par une règle déterministe. Il s’agit du jeu synthétique, pas du corpus de contrats PDF. Une nouvelle exécution peut différer. En cas d’écart, conserver le rapport, classer le type d’erreur et ne pas modifier silencieusement les attendus pour faire passer le test.

Le script Rust vérifie aussi le nombre d’appels LLM, leur durée rapportée par Ollama et le nombre de passages non examinés. La recette de la commande Rust du 14 décembre 2026 a donné 5/5 sur les catégories, le hash source, les références de page/extrait et le mode de traitement attendu, dont C05 traité par la règle. Les quatre appels LLM ont totalisé environ 95,1 secondes selon Ollama ; cela ne mesure ni le temps mural complet ni la mémoire consommée. Le résultat ne mesure pas l’exactitude complète des champs extraits et n’est pas généralisable. Les rapports et la synthèse sont conservés dans `auditlens_workspace/benchmark/rust_20261214_202140_074/`.

#### Critères d’acceptation limités au démonstrateur

Pour le parcours Rust, la recette fonctionnelle est conforme si le rapport JSON est créé, le digest du modèle et du prompt sont consignés, la structure de sortie passe les contrôles, les identifiants générés sont rattachés au texte source attendu et la revue peut être enregistrée dans le journal associé. Cette acceptation ne signifie pas que le système peut être utilisé sur un dossier client, qu’il détecte toutes les clauses pertinentes ou que ses sorties constituent une preuve d’audit autonome.

---

## Partie 5 — Traçabilité et intégration au dossier d’audit

### 5.1 Identifiant de cross-référence et piste de vérification

#### Principe

Chaque constat doit permettre de remonter du résultat présenté à l’extrait source, puis au document exact utilisé pour l’analyse. L’identifiant de cross-référence est une clé lisible pour faciliter ce parcours ; il ne remplace ni le document source ni les contrôles d’intégrité.

Format actuellement généré par le parcours texte :

```text
AL-CON-<12 premiers caractères du SHA-256>-P<Page sur 4 chiffres>-E<Extrait sur 4 chiffres>
```

Chaque constat reçoit aussi un suffixe `-F001`, `-F002`, etc. Exemple de forme : `AL-CON-389066e75db5-P0001-E0001-F001`. Cet identifiant facilite le rattachement, mais n’est pas unique à l’échelle d’un cabinet et ne remplace pas l’identifiant de mission.

| Champ de traçabilité | Contenu attendu | Rôle |
|---|---|---|
| `CrossRef_ID` | Identifiant unique généré par l’application | Référence entre constat, fiche et source |
| `document_id` | Identifiant attribué au document dans la mission | Distingue les documents du dossier |
| `source_sha256` | Empreinte du fichier source analysé | Permet de détecter si le fichier a changé ; ne prouve pas l’authenticité du document |
| `source_file_name` | Nom ou identifiant logique du fichier, selon les règles de confidentialité du cabinet | Aide à localiser la pièce dans le dossier |
| `page`, `excerpt_id` et offsets | Repères calculés lors de l’extraction ; offsets de caractères (début inclus, fin exclue) | Localisent le passage source |
| `ocr_used`, `ocr_pages` | Indicateur et numéros de pages passées à l'OCR | Permettent une revue renforcée ; vérifier aussi les pages indiquées comme vides |
| `extraction_tools` | Noms et versions des outils d'extraction/OCR réellement utilisés | Documente l'environnement technique, sans attester la qualité de l'extraction |
| Mots-clés et route de traitement | Termes détectés et mention `ollama_generate`, règle déterministe ou filtre sans candidat | Montre quels passages ont été transmis ou laissés à la revue |
| `exact_source_text` | Extrait copié directement depuis le texte extrait, sans réécriture du LLM | Rend la vérification de la citation possible |
| `extraction_method` | Texte natif du PDF ou OCR, avec version/configuration si applicable | Documente la manière dont le texte a été obtenu |
| `prompt_version` et `prompt_hash` | Version et empreinte du prompt réellement utilisé | Identifient les instructions ayant produit la sortie |
| `model_name`, `model_digest` et paramètres | Modèle exact, empreinte/tag, température et limites de génération | Permettent de décrire l’exécution et ses limites |
| `application_version` et version de règle | Version du programme ; version manuelle dans le rapport et identifiant de règle pour le filtre déterministe, sans empreinte générale des règles exécutables | Rattachent le résultat au comportement logiciel |
| Horodatage d’exécution | Date ISO-8601 ; pas encore d’identifiant de run autonome | Distingue les exécutions avec le nom du rapport |
| `model_output` | Réponse originale conservée dans chaque exécution d’extrait | Permet de comparer la réponse brute au résultat validé |
| `analysis_mode`, `coverage_status` et `coverage_metrics` | Mode exécuté, passages totaux, appels modèle, passages filtrés, exclusions déterministes, erreurs et passages non résolus | Décrit et quantifie la portée et le compromis de durée du traitement |
| `analysis_status` et erreur d'exécution | `COMPLETE` ou `PARTIAL` ; sortie brute et erreur liées à un extrait invalide | Statut technique seulement ; `COMPLETE` ne signifie ni couverture exhaustive ni revue humaine |
| `unreviewed_excerpt_ids` et `no_target_clause_found` | Passages filtrés sans appel, erreurs et incertitudes ; absence mise à `null` si la couverture est incomplète | Empêche d'interpréter le filtre lexical comme une preuve d'absence |
| `review_status` et événements de revue | Statut initial en attente dans le rapport ; décisions en JSONL annexe, liées au SHA-256 du rapport | Distingue la sortie machine et la décision humaine |

Le rapport JSON comprend aussi tous les extraits traités, y compris ceux sans finding et ceux écartés par la règle déterministe, ainsi que les pages vides repérées. Pour l'OCR, les numéros de page sont fournis, mais pas les coordonnées de la zone ; le réviseur doit comparer le passage au PDF original. Le rapport et son journal annexe sont opérationnels pour le POC, mais ne constituent pas un registre inviolable : ni signature, ni chiffrement applicatif, ni contrôle d’accès ou d’intégrité externe n’est fourni. Le rapport reste marqué « en attente de revue » ; les événements JSONL doivent être rapprochés manuellement du constat et ne modifient pas le JSON original.

#### Règles d’identification

- Générer les identifiants côté application à partir d’identifiants stables, et non à partir d’un texte créé par le modèle.
- Vérifier l’unicité dans le périmètre défini (mission ou dossier) avant d’enregistrer un constat.
- Ne pas réutiliser le même identifiant pour deux versions différentes d’un document ou deux passages distincts.
- Conserver l’association entre le document original, son empreinte et la version de texte/OCR utilisée.
- Lorsqu’un résultat est amendé, créer un nouvel événement de revue lié au constat initial plutôt que de réécrire silencieusement la réponse brute.

Un horodatage ou un hash isolé ne constitue pas un mécanisme d’immutabilité. Si le cabinet exige un journal append-only, une signature ou un scellement, il faut définir et tester ce mécanisme séparément, avec gestion des clés et contrôles d’accès adaptés.

### 5.2 Vérification des résultats au regard de la NEP 500

L’assistant ne transforme pas automatiquement une sortie LLM en élément probant. Il prépare une information structurée et un chemin vers la pièce source. L’auditeur détermine si les éléments recueillis sont suffisants et appropriés au regard de l’objectif de contrôle, des risques identifiés et des autres informations disponibles dans la mission.

La fiche issue d’AuditLens doit donc séparer explicitement :

1. **La pièce source** : contrat ou avenant original conservé dans le dossier autorisé.
2. **La trace de traitement** : empreinte du fichier, repères page/extrait, méthode d’extraction et versions utilisées.
3. **La sortie de l’assistant** : catégories proposées, champs extraits et indicateurs d’incertitude.
4. **La vérification humaine** : comparaison avec le contrat, appréciation de la pertinence pour la mission et conclusion de l’auditeur.

Avant de s’appuyer sur un constat, le réviseur contrôle au minimum :

- que le document et sa version sont ceux du dossier de mission ;
- que la page et la citation renvoient exactement au document source ;
- que le passage est suffisamment complet pour ne pas déformer la portée de la clause ;
- que les passages sans mot-clé sont également couverts par la lecture ou les procédures de contrôle de l’auditeur ;
- que les catégories et champs extraits sont exacts, sans montant, partie ou délai inventé ;
- que le contexte du contrat, ses avenants et les clauses liées ont été pris en compte ;
- que les incertitudes de l’OCR ou du modèle sont résolues ou explicitement documentées ;
- que la conséquence pour les travaux d’audit est appréciée par l’auditeur, pas déduite automatiquement par le LLM.

Une sortie JSON valide, une citation retrouvée, un score de confiance éventuel ou un hash ne suffisent pas, à eux seuls, à établir la qualité de l’élément probant. Les procédures complémentaires et le niveau de revue sont définis par l’équipe de mission selon le dossier.

Le responsable de mission documente cette appréciation en se référant à la version des normes applicable à la mission, aux procédures du cabinet et aux circonstances du dossier. La présente fiche décrit un processus de contrôle ; elle ne qualifie pas à elle seule une sortie d’AuditLens d’élément probant suffisant et approprié.

### 5.3 Documentation et conservation au regard de la NEP 230

L’objectif opérationnel est que le dossier de travail permette à un réviseur expérimenté, n’ayant pas participé à l’exécution, de comprendre la nature et l’étendue des travaux réalisés, les résultats obtenus, les éléments examinés et les conclusions retenues par l’équipe.

#### Contenu proposé pour une fiche d’analyse

```text
Mission / entité :
Identifiant et nom logique du document :
Empreinte SHA-256 de la source :
Version du document et date de réception (si connues) :
Date et identifiant d'exécution :
Méthode d'extraction : texte PDF / OCR / autre :
Modèle, versions et paramètres :
Version et empreinte du prompt / règles :

Constat :
Catégorie proposée :
Priorité de revue calculée :
Page et CrossRef_ID :
Citation source exacte :
Champs extraits :
Incertitudes ou limites techniques :

Revue humaine :
Statut : EN_ATTENTE_REVUE / VALIDE / AMENDE / REJETE / A_COMPLETER
Nom ou identifiant du réviseur :
Date de revue :
Vérifications effectuées :
Correction ou commentaire :
Conclusion de l'auditeur et référence vers les travaux complémentaires :
```

Les valeurs `VALIDE`, `AMENDE` ou `REJETE` portent sur le constat ou la sortie examinée, pas sur une conclusion autonome du système. La conclusion professionnelle et les procédures complémentaires restent documentées par l’auditeur dans les outils habituels du cabinet.

#### Préremplissage à partir du modèle de feuille de travail du cabinet

Après analyse et revue, AuditLens peut produire un brouillon Markdown adjacent au rapport JSON :

```powershell
cargo run -- workpaper 'C:\chemin\vers\rapport.json' 'C:\chemin\vers\rapport.json.reviews.jsonl'
```

Le journal JSONL est facultatif s’il est placé à côté du rapport sous le nom `<rapport>.reviews.jsonl` ; sinon, indiquer son chemin en second argument comme ci-dessus. Un journal explicitement fourni mais introuvable, mal formé ou associé à un autre hash fait échouer l’export. Le fichier `<rapport>.workpaper.md` organise les métadonnées dans les rubriques du modèle générique (`DOSSIER`, `OBJECTIF`, `REF`, exercice, préparateur/relecteur, réalisation des travaux et conclusion). Les références source, citations, constats IA, métriques de couverture, erreurs et événements JSONL liés au hash du rapport sont préremplis. Un identifiant de constat incohérent ou une décision invalide fait également échouer l’export ; un fichier de sortie déjà présent n’est pas écrasé.

Un préremplissage expérimental de la feuille FT 1 est aussi disponible avec un modèle OOXML `.xlsx` :

```powershell
$reportPath = 'C:\chemin\vers\rapport.json'
$reviewPath = "$reportPath.reviews.jsonl"
$templatePath = 'C:\chemin\vers\Feuilles_de_travail_Pack_Audit.xlsx'
$xlsxOut = "$reportPath.ft1.xlsx"
cargo run -- workpaper $reportPath $reviewPath `
  --template-xlsx $templatePath `
  --xlsx-out $xlsxOut `
  --dossier 'Identifiant de dossier à confirmer' `
  --cycle 'Cycle à confirmer' `
  --exercice 'Exercice à confirmer' `
  --seuil-signification 'À renseigner selon le dossier'
```

Le format historique `.xls` n’est pas pris en charge directement par cet export : enregistrer une copie au format `.xlsx` avant utilisation. Le classeur doit contenir un onglet nommé exactement `FT 1`. Le programme crée un nouveau fichier et refuse d’écraser une sortie déjà existante ; il n’écrit pas dans le modèle fourni. Les champs dossier et cycle non fournis restent indiqués comme à renseigner ; le préparateur et les dates manquants ne sont pas inventés. Le rapprochement du contenu et de la mise en page de la copie dans Excel reste obligatoire avant tout usage. Cette fonction préremplit FT 1 seulement ; elle ne constitue pas un export consolidé ni une intégration au logiciel de dossier.

Les deux formats d’export n’importent pas les commentaires, qualifications de passages sans constat ni omissions relevées dans un classeur de revue séparé. Ces éléments doivent être rapprochés manuellement, documentés et conservés comme pièces distinctes ; le brouillon ne doit pas laisser croire qu’ils figurent dans le journal JSONL. Les champs propres à la mission, les vérifications sur la pièce originale, les corroborations, la conclusion et la supervision restent à renseigner par les humains.

#### Conservation et gouvernance

- Enregistrer les pièces et résultats uniquement dans les espaces approuvés pour la mission.
- Appliquer les règles du cabinet sur les accès, la confidentialité, la durée de conservation et la clôture du dossier.
- Conserver la source originale et la trace d’analyse selon les procédures applicables ; ne pas substituer la fiche générée au contrat.
- Préserver l’historique des corrections et des rejets, avec l’identité du réviseur et leur date, selon les capacités du système de dossier.
- Éviter les copies supplémentaires dans des journaux ou répertoires temporaires non protégés.
- Tester la procédure d’export, de sauvegarde et de restitution avant un pilote.

Le prototype n’implémente pas encore une conservation réglementaire complète, un archivage chiffré applicatif ou un journal immuable. Ces mesures relèvent des exigences de sécurité et de gestion documentaire du cabinet et doivent être spécifiées avant un déploiement opérationnel.

Avant tout usage en mission, le cabinet applique sa politique documentaire et détermine l’emplacement, le format, la durée de conservation, la sauvegarde et les traces de revue requis pour le dossier concerné.

---

## Partie 6 — Revue humaine et contrôle qualité

### 6.1 Place de l’assistant dans le jugement professionnel

AuditLens assiste la recherche et la structuration de clauses ; il ne remplace pas l’analyse de l’auditeur. La responsabilité de l’évaluation du risque, de la pertinence des procédures et des conclusions reste portée par les professionnels en charge de la mission.

Le réviseur doit notamment tenir compte des limites suivantes :

- le modèle peut omettre une clause, confondre deux catégories ou extraire une valeur inexacte ;
- les règles lexicales peuvent manquer une formulation inhabituelle ou déclencher une alerte non pertinente ;
- l’OCR peut altérer un montant, une négation, un nom de partie ou une référence ;
- l’analyse d’un extrait isolé peut ignorer une définition, une exception ou un renvoi situé ailleurs dans le contrat ;
- l’absence d’alerte ne prouve pas l’absence de clause à risque ;
- une priorité calculée est un outil de tri défini pour le POC, et non une évaluation juridique, comptable ou du niveau de risque de mission.

Un résultat affiché comme « aucun constat » signifie uniquement qu’aucun constat cible n’a été produit par le parcours exécuté. Le rapport Rust marque le tri comme non exhaustif et liste les passages sans candidat lexical, qui n’ont pas été envoyés au modèle. Cela ne permet pas de conclure que le document ne contient aucune clause pertinente. L’équipe doit conserver une procédure de contrôle de couverture adaptée, vérifier que toutes les pages ont été extraites ou relues et examiner les pages non traitées ou incertaines.

### 6.2 Contrôles et validations à chaque étape

| Étape | Contrôle obligatoire proposé | Traitement si le contrôle échoue |
|---|---|---|
| Réception et identification | Vérifier le fichier attendu, son ouverture, sa provenance et son empreinte | Suspendre l’analyse et corriger l’identification du document |
| Extraction PDF/OCR | Comparer le nombre de pages, repérer pages vides/illisibles, vérifier un échantillon de texte et les valeurs sensibles | Marquer le document incomplet ; compléter par OCR ou revue manuelle |
| Sélection des passages | Vérifier les extraits retenus et la logique de couverture ; examiner les pages sans texte ou sans résultat | Ne pas interpréter l’absence de passage comme une absence de clause |
| Sortie structurée du LLM | Valider le schéma, les catégories permises, les identifiants d’extraits et les règles de cohérence | Rejeter la sortie technique et relancer ou escalader en revue humaine |
| Rattachement de la source | Vérifier document, hash, page et citation source exacte | Bloquer l’intégration au dossier jusqu’à correction |
| Extraction des champs | Comparer parties, montants, durées, déclencheurs, délais et négations au contrat | Amender le constat avec justification ou le rejeter |
| Priorité de revue | Vérifier que la règle configurée a été appliquée et est appropriée au cas | Corriger la règle ou faire arbitrer par le responsable de mission |
| Revue et finalisation | Enregistrer identité du réviseur, date, statut, commentaire et travaux complémentaires | Maintenir le résultat en attente ; ne pas le présenter comme validé |

Pour le POC, chaque constat produit doit faire l’objet d’une revue humaine avant d’être réutilisé comme support de travail. Une revue renforcée est recommandée pour les garanties, cautions, sûretés, montants importants, clauses OCR, résultats incertains et tout cas où l’extrait dépend d’un renvoi à une autre clause.

Les contrôles automatiques servent de garde-fous techniques : ils ne remplacent pas la validation métier. En particulier, une incohérence entre `findings` et `no_target_clause_found`, un identifiant d’extrait inconnu, une catégorie interdite, un JSON non conforme ou un caractère de remplacement doit laisser l'extrait en erreur et non revu, jamais produire une validation par défaut. Dans un rapport `PARTIAL`, `no_target_clause_found` vaut `null` : il ne faut pas l'interpréter comme une absence de clause.

### 6.3 Indicateurs qualité, erreurs et gestion des écarts

#### Indicateurs de suivi

- **Taux de conformité de structure** : sorties respectant le schéma et les règles de cohérence / sorties générées.
- **Taux de rattachement source valide** : constats dont l’extrait et la page sont retrouvés sans ambiguïté / constats produits.
- **Rappel et précision par catégorie** : calculés uniquement sur un jeu de référence annoté et relu.
- **Exactitude des champs essentiels** : champs exacts ou jugés acceptables par le référentiel / champs attendus.
- **Taux d’incertitude et d’escalade** : documents ou extraits orientés vers une vérification complémentaire.
- **Taux de correction humaine** : constats amendés ou rejetés après revue.
- **Taux de faux négatifs observés** : clauses de référence non signalées ; à examiner prioritairement car elles ne sont pas visibles dans les seules alertes générées.
- **Temps machine et temps de revue humaine** : suivis séparément, avec distinction entre échec technique, attente et traitement réussi.

Pour chaque indicateur, conserver le dénominateur, le périmètre du jeu, la version du modèle, la version du prompt et les règles appliquées. Un pourcentage sans ces éléments peut être trompeur, particulièrement avec un corpus réduit.

#### Résultat exploratoire communiqué sur le corpus contractuel

Le tableau ci-dessous reprend les compteurs transmis par l’équipe pour 11 fichiers traités en `KEYWORD_TRIAGE`. Il décrit l’exécution, pas la qualité sémantique : les 151 constats n’ont pas été rapprochés ici d’un référentiel annoté complet et les durées LLM ne représentent pas le temps total passé par l’équipe.

| Fichier | Passages | Appels LLM | Filtrés sans appel | Non résolus | Erreurs | Relances | Constats | Durée LLM (s) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Contrat5scan | 50 | 41 | 9 | 19 | 0 | 0 | 16 | 1111,1 |
| Contrat_1.pdf | 40 | 23 | 17 | 25 | 0 | 0 | 5 | 409,8 |
| Contrat_2.pdf | 49 | 31 | 18 | 26 | 0 | 0 | 14 | 655,1 |
| Contrat_3.pdf | 65 | 29 | 36 | 42 | 0 | 0 | 14 | 455,5 |
| Contrat_4.pdf | 41 | 33 | 8 | 14 | 0 | 0 | 19 | 666,9 |
| Contrat_5.pdf | 92 | 71 | 21 | 29 | 0 | 1 | 37 | 1574,3 |
| Contrat_6.pdf | 16 | 15 | 1 | 1 | 0 | 0 | 10 | 435,7 |
| Contrat_7.pdf | 18 | 17 | 1 | 3 | 0 | 0 | 9 | 422,7 |
| Contrat_8.pdf | 16 | 14 | 2 | 2 | 0 | 0 | 6 | 337,3 |
| Contrat_9.pdf | 17 | 16 | 1 | 2 | 0 | 0 | 9 | 333,0 |
| Contrat_10.pdf | 19 | 19 | 0 | 0 | 0 | 0 | 12 | 440,3 |
| **Total communiqué** | **423** | **309** | **114** | **163** | **0** | **1** | **151** | — |

Le corpus contient les dix fichiers PDF nommés Contrat_1 à Contrat_10 et un fichier `Contrat5scan`, présenté comme la version scannée de Contrat_5. Ces deux fichiers ne doivent pas être comptés comme deux contrats indépendants sans vérification de leur contenu. La durée LLM est le compteur fourni pour chaque fichier ; elle ne doit pas être présentée comme une mesure de temps humain ou de durée murale totale.

La provenance, les droits de réutilisation et le statut de confidentialité de chaque document de ce corpus ne sont pas établis par les chiffres ci-dessus. Avant de diffuser le guide, les annexes ou la synthèse, vérifier les autorisations applicables et retirer tout contenu non autorisé ; le tableau ne reproduit pas les clauses du corpus.

Dans la comparaison avant/après communiquée, le nombre global d’erreurs passe de 41 à 0, tandis que les passages non résolus passent de 160 à 163. L’équipe signale notamment une baisse des non-résolus pour Contrat_5.pdf (35 à 29, soit -6) et Contrat_6.pdf (5 à 1, soit -4), et une hausse pour Contrat_2.pdf (19 à 26, soit +7). Selon l’interprétation proposée par l’équipe, une partie de cette hausse correspond à des extraits désormais classés incertains plutôt qu’à des sorties forcées. Sans les rapports avant/après et les sorties annotées, cette explication et les variations ne constituent pas une mesure indépendante du rappel ou de la précision.

Ces résultats sont utiles pour montrer une amélioration des erreurs d’exécution sur ce lot, mais ils ne suffisent pas à démontrer une baisse du temps de travail, un rappel ou une précision de détection. Pour ces conclusions, il faut un référentiel humain couvrant aussi les clauses manquées et les passages filtrés, ainsi qu’un chronométrage comparable de la revue sans outil et de la revue assistée.

#### Gestion des anomalies

1. Ne pas effacer la sortie brute ayant déclenché l’anomalie.
2. Enregistrer le document, l’extrait, la version d’exécution, le contrôle échoué et le statut de revue.
3. Classer l’écart : extraction/OCR, omission, faux positif, champ inexact, encodage, schéma, rattachement source ou règle de tri.
4. Faire analyser l’écart par le rôle approprié (auditeur, data/IA ou sécurité).
5. Si un prompt, un modèle ou une règle est modifié, créer une nouvelle version et rejouer le jeu de référence complet.
6. Documenter les résultats avant/après sans remplacer les traces des exécutions antérieures.
7. Suspendre l’usage sur un dossier pilote si une anomalie compromet la source, la couverture ou l’interprétation du résultat.

Les seuils d’acceptation d’un pilote sont fixés par le cabinet et son responsable de mission avant son démarrage. Pour le jeu actuel, un résultat `5/5` atteste seulement que les contrôles configurés passent sur ces exemples synthétiques ; il ne constitue pas un seuil de validation pour une mission réelle.

---

## Partie 7 — Annexes : exemples et éléments de recette

### Annexe A — Exemple de fiche de synthèse contractuelle

L’exemple ci-dessous documente une exécution réelle du parcours Rust sur le document du corpus `modele_bail_megalis.pdf`, suivie d’une revue humaine d’un constat. Il s’agit d’un modèle de bail commercial comportant des champs à compléter, et non d’un contrat signé d’une entité auditée. Cette recette vérifie la traçabilité du pipeline ; elle ne constitue pas un élément probant relatif à une mission d’audit.

#### Identification du document et de l’analyse

| Champ | Exemple |
|---|---|
| Mission | Recette technique Phase 2 — aucune mission client |
| Document | `modele_bail_megalis.pdf`, modèle de bail commercial du corpus de test |
| Empreinte SHA-256 du PDF | `1c403571e5ec5384749fb511a1eb0a7d83e545059256f2074d0ccff76b980e16` |
| Pagination et extraction | 8 pages ; texte extrait par Poppler 24.04.0 ; aucun OCR |
| Modèle / prompt / règles | `qwen2.5:3b` ; `contracts-v4.0` ; `contracts-rules-v1.2` |
| Rapport | Version `1.1`, statut global `PARTIAL` |
| Constat revu | `AL-CON-1c403571e5ec-P0004-E0001-F001`, page 4, extrait `E0007` |
| CrossRef_ID | `AL-CON-1c403571e5ec-P0004-E0001` |
| Catégorie / priorité proposées | `GARANTIE_CAUTION_SURETE` / `PRIORITAIRE` |
| Champ extrait | `guarantee_amount: "……… euros"` — valeur laissée en blanc dans le modèle, pas un montant déterminé |
| Citation source | « Le preneur verse ce jour au bailleur la somme de ………… euros (indiquer la somme en toutes lettres et en chiffres), pour garantir l'exécution de toutes les obligations issues du présent bail lui incombant. » |
| Résultat machine | Détection d’un dépôt de garantie et extraction du champ de montant à compléter ; aucun traitement comptable n’est proposé |

#### Revue humaine

| Point de contrôle | Résultat consigné |
|---|---|
| Concordance de la page et de la citation avec le PDF original | Vérifiée par comparaison avec la page 4 |
| Décision sur ce constat | `VALIDE` |
| Réviseur | `Chloe` |
| Commentaire | `ok passage extrait identique au pdf` |
| Date de l’événement | `2026-12-15T14:14:15.168699400+00:00` |
| Fichier de revue | `%LOCALAPPDATA%\AuditLens\phase2-example\reports\auditlens-1c403571e5ec-20261215T140756728Z.json.reviews.jsonl` |
| SHA-256 du rapport rattaché à l’événement | `6d4ce79c1427213468eadea09b2561a8d5e68f254acb04c88dfd218755a1ce15` |

La décision `VALIDE` porte sur le constat sélectionné et la concordance de sa citation avec la source ; elle ne valide ni l’analyse entière ni le montant, qui demeure un champ vierge. Le rapport reste `PARTIAL` : quatre autres constats n’ont pas cette décision de revue, une réponse de modèle incohérente est conservée comme erreur et neuf extraits sont non revus. L’événement JSONL est append-only dans le fonctionnement actuel et lié au hash du rapport, mais il n’est ni signé ni inviolable ; le rapport n’est pas modifié par la commande `review`.

Pour une mission, l’auditeur doit examiner le contrat signé et ses avenants, les parties, le montant réellement stipulé et le contexte comptable, puis conserver les pièces et travaux corroborants selon les procédures du cabinet. Cette fiche de recette n’exprime aucune conclusion comptable et ne suffit pas, à elle seule, à constituer un élément probant NEP 500.

### Annexe B — Exemple de sortie JSON du benchmark

Exemple simplifié basé sur une réponse observée pour le cas C02 :

```json
{
  "findings": [
    {
      "categories": ["GARANTIE_CAUTION_SURETE"],
      "excerpt_id": "E01",
      "extracted_fields": {
        "guarantor": "Societe Mere",
        "guarantee_type": "caution solidaire",
        "amount": "120 000 EUR"
      },
      "rationale": "La clause indique une caution solidaire avec un montant de 120 000 EUR."
    }
  ],
  "no_target_clause_found": false,
  "uncertain_excerpts": []
}
```

La commande Rust ajoute le CrossRef_ID, l’empreinte du document, la page, les offsets, le texte source exact, les métadonnées de modèle/prompt et le statut initial de revue au rapport. L’identifiant d’extrait et les valeurs extraites proviennent de la réponse du modèle, qui est rejetée si elle référence un extrait inconnu ou une catégorie non autorisée.

Le prompt complet est conservé dans [contracts_v4.txt](../prompts/contracts_v4.txt) et la structure attendue dans [contract_analysis_v3.schema.json](../schemas/contract_analysis_v3.schema.json). La validation Rust utilise des types stricts et des contrôles métier ciblés ; un validateur générique du fichier JSON Schema reste à intégrer.

### Annexe C — Jeu de référence, script et résultat

Le jeu d’essai se trouve dans [reference_contracts_v2.json](../testdata/reference_contracts_v2.json). Il contient cinq cas synthétiques : quatre clauses à détecter par le modèle et une garantie commerciale de produit écartée par le filtre déterministe du benchmark.

Le script de référence est [run_contract_benchmark.ps1](../scripts/run_contract_benchmark.ps1). Depuis la racine du dépôt sous Windows PowerShell, il s’exécute ainsi :

```powershell
.\auditlens\scripts\run_contract_benchmark.ps1
```

Les rapports de benchmark sont conservés sous `auditlens_workspace/benchmark/`. Les rapports Rust sont créés sous `auditlens_workspace/reports/`. Ces sorties contiennent des réponses brutes et des textes source : elles ne doivent pas être utilisées pour des données clients.

Les contrôles automatiques vérifient le format, la catégorie, des éléments textuels attendus, la référence à la source, la cohérence du résultat et l’encodage. Ils ne constituent pas une évaluation exhaustive de la fidélité juridique ou comptable. Le résultat 5/5 de ce jeu doit être cité comme **recette fonctionnelle sur cinq cas synthétiques**, et non comme un taux de détection représentatif.

Les résultats exploratoires communiqués sur les fichiers Contrat_1 à Contrat_10 et Contrat5scan sont présentés en Partie 1.3 et détaillés en Partie 6.3. Ils sont distincts du jeu synthétique 5/5 ci-dessus : le score synthétique ne se combine pas avec les compteurs du corpus PDF. Les 11 exécutions rapportées sans erreur technique ne constituent pas 11 validations sémantiques ni 11 contrats nécessairement indépendants.

### Annexe D — Extensions hors périmètre du démonstrateur

Les éléments suivants figurent dans l’architecture envisagée, mais ne sont pas livrés par le POC décrit :

- **Confirmations bancaires :** extraction de banque, IBAN, solde et mentions, puis classeur Excel consolidé avec onglet de synthèse et journal de traçabilité.
- **Profil générique :** classification et synthèse de documents qui ne relèvent pas des profils spécialisés.
- **Interface desktop :** interface Tauri pour sélectionner les fichiers, consulter les constats et réaliser la revue humaine.
- **OCR avancé :** repérage des tampons/images sur des pages déjà dotées d'une couche texte, coordonnées de mots et contrôle de qualité OCR plus complet.
- **Registre de preuve :** stockage durable des versions, événements de revue, empreintes et CrossRef_ID.
- **Mise à jour contrôlée :** manifeste et processus d’approbation des binaires, prompts, règles et modèles.

Ces extensions nécessitent chacune des essais fonctionnels, une analyse de sécurité et une validation par les métiers concernés avant toute utilisation sur un dossier de mission.

