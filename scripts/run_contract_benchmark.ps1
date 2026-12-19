param(
    [string]$Model = "qwen2.5:3b",
    [string]$OllamaBaseUrl = "http://127.0.0.1:11434"
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot
$datasetPath = Join-Path $projectRoot "testdata\reference_contracts_v2.json"
$schemaPath = Join-Path $projectRoot "schemas\contract_analysis_v3.schema.json"
$promptPath = Join-Path $projectRoot "prompts\contracts_v4.txt"

function ConvertTo-ComparableText {
    param([string]$Text)

    return (ConvertTo-AsciiText $Text).ToLowerInvariant()
}

function ConvertTo-AsciiText {
    param([string]$Text)

    $normalized = $Text.Normalize([Text.NormalizationForm]::FormD)
    $withoutDiacritics = [regex]::Replace($normalized, "\p{Mn}", "")
    return $withoutDiacritics.Replace([string][char]0x2019, "'").Replace([string][char]0x2013, "-").Replace([string][char]0x2014, "-")
}

foreach ($requiredPath in @($datasetPath, $schemaPath, $promptPath)) {
    if (-not (Test-Path -LiteralPath $requiredPath -PathType Leaf)) {
        throw "Fichier requis introuvable : $requiredPath"
    }
}

try {
    $tags = Invoke-RestMethod -Uri "$OllamaBaseUrl/api/tags" -Method Get -TimeoutSec 5
}
catch {
    throw "Ollama est inaccessible sur $OllamaBaseUrl. Demarrez Ollama puis relancez le script. Detail : $($_.Exception.Message)"
}

$modelAvailable = @($tags.models | Where-Object { $_.name -eq $Model }).Count -gt 0
if (-not $modelAvailable) {
    throw "Modele '$Model' absent d'Ollama. Verifiez avec 'ollama list' ou installez-le avec 'ollama pull $Model'."
}

$dataset = Get-Content -Raw -Encoding UTF8 -LiteralPath $datasetPath | ConvertFrom-Json
$schema = Get-Content -Raw -Encoding UTF8 -LiteralPath $schemaPath | ConvertFrom-Json
$systemPrompt = Get-Content -Raw -Encoding UTF8 -LiteralPath $promptPath
if (-not $dataset.cases[0].excerpt.Contains([string][char]0x00E9) -or
    $dataset.cases[0].excerpt.Contains("Ã")) {
    throw "Le jeu de test n'a pas ete lu correctement en UTF-8. Arret avant l'appel au modele."
}
$allowedCategories = @($schema.properties.findings.items.properties.categories.items.enum)
$results = @()

foreach ($case in $dataset.cases) {
    $inputData = [ordered]@{
        document_id = $case.document_id
        excerpts = @(
            [ordered]@{
                excerpt_id = $case.excerpt_id
                page = $case.page
                text = $case.excerpt
            }
        )
    }

    $sourceText = [string]$case.excerpt
    $normalizedSourceText = ConvertTo-ComparableText $sourceText
    $hasProductWarranty = $normalizedSourceText -match '\bgarantie\s+(?:des?\s+)?produits?\b|\bgarantie de conformite\b'
    $hasProductRemedy = $normalizedSourceText -match '\b(reparation|remplacement)\b'
    $hasFinancialGuarantee = $normalizedSourceText -match '\b(caution|surete|nantissement|garantie financiere|garantie bancaire|premiere demande|se porte garant)\b'
    $hasOtherTargetClause = $normalizedSourceText -match '\b(resiliation|penalite|indemnite|changement de controle|remboursement anticipe|duree ferme|reconduction|engagement ferme)\b'
    $hasNegatedWarranty = $normalizedSourceText -match '\b(ne garantit pas|ne garantira pas|sans garantie|aucune garantie)\b'
    $deterministicProductExclusion = $hasProductWarranty -and $hasProductRemedy -and
        -not $hasFinancialGuarantee -and -not $hasOtherTargetClause -and -not $hasNegatedWarranty
    if ($deterministicProductExclusion) {
        Write-Host "Filtre deterministe de garantie produit pour $($case.case_id)..."
    } else {
        Write-Host "Analyse de $($case.case_id) avec $Model..."
    }

    $modelExcerptText = ConvertTo-AsciiText $sourceText
    $modelInputData = [ordered]@{
        document_id = $case.document_id
        excerpts = @(
            [ordered]@{
                excerpt_id = $case.excerpt_id
                page = $case.page
                text = $modelExcerptText
            }
        )
    }

    $responseDurationNs = 0
    if ($deterministicProductExclusion) {
        $executionMode = "deterministic_product_warranty_exclusion"
        $rawOutput = '{"findings":[],"no_target_clause_found":true,"uncertain_excerpts":[]}'
        $analysis = $rawOutput | ConvertFrom-Json
    } else {
        $executionMode = "ollama_llm"
        $userContent = "Analyse les extraits suivants :`n" + ($modelInputData | ConvertTo-Json -Depth 10)
        $fullPrompt = "SYSTEM:`n$systemPrompt`n`nUSER:`n$userContent"
        $requestBody = [ordered]@{
            model = $Model
            prompt = $fullPrompt
            format = "json"
            stream = $false
            options = [ordered]@{
                temperature = 0
                num_predict = 512
            }
        }

        $response = Invoke-RestMethod `
            -Uri "$OllamaBaseUrl/api/generate" `
            -Method Post `
            -ContentType "application/json" `
            -Body ($requestBody | ConvertTo-Json -Depth 30) `
            -TimeoutSec 300

        $rawOutput = [string]$response.response
        $responseDurationNs = $response.total_duration
        $analysis = $null
    }
    $jsonValid = $true
    $parseError = $null
    if ($executionMode -eq "ollama_llm") {
        try {
            $analysis = $rawOutput | ConvertFrom-Json -ErrorAction Stop
        }
        catch {
            $jsonValid = $false
            $parseError = $_.Exception.Message
        }
    }

    $shapeValid = $jsonValid
    if ($jsonValid) {
        $requiredTopLevel = @("findings", "no_target_clause_found", "uncertain_excerpts")
        $allowedTopLevel = $requiredTopLevel
        $topLevelNames = @($analysis.PSObject.Properties.Name)
        if (@($requiredTopLevel | Where-Object { $_ -notin $topLevelNames }).Count -gt 0 -or
            @($topLevelNames | Where-Object { $_ -notin $allowedTopLevel }).Count -gt 0 -or
            $analysis.findings -isnot [System.Array] -or
            $analysis.no_target_clause_found -isnot [bool] -or
            $analysis.uncertain_excerpts -isnot [System.Array]) {
            $shapeValid = $false
        }

        foreach ($finding in @($analysis.findings)) {
            $requiredFindingFields = @(
                "categories", "excerpt_id", "extracted_fields", "rationale"
            )
            $findingFieldNames = @($finding.PSObject.Properties.Name)
            $findingCategories = @($finding.categories)
            if (@($requiredFindingFields | Where-Object { $_ -notin $findingFieldNames }).Count -gt 0 -or
                @($findingFieldNames | Where-Object { $_ -notin $requiredFindingFields }).Count -gt 0 -or
                $finding.categories -isnot [System.Array] -or
                $findingCategories.Count -eq 0 -or
                @($findingCategories | Where-Object { $_ -notin $allowedCategories }).Count -gt 0 -or
                [string]::IsNullOrWhiteSpace([string]$finding.excerpt_id) -or
                $finding.extracted_fields -isnot [System.Management.Automation.PSCustomObject] -or
                [string]::IsNullOrWhiteSpace([string]$finding.rationale)) {
                $shapeValid = $false
            }

            if ($finding.extracted_fields -is [System.Management.Automation.PSCustomObject]) {
                foreach ($field in $finding.extracted_fields.PSObject.Properties) {
                    if ($null -ne $field.Value -and $field.Value -isnot [string]) {
                        $shapeValid = $false
                    }
                }
            }
        }
    }

    $findings = @()
    if ($jsonValid -and $null -ne $analysis.findings) {
        $findings = @($analysis.findings)
    }

    $expectedCategories = @($case.expected.clause_categories | Sort-Object -Unique)
    $actualCategories = @($findings | ForEach-Object { $_.categories } | Sort-Object -Unique)
    $categoryMatch = $jsonValid -and
        $expectedCategories.Count -eq $actualCategories.Count -and
        @($expectedCategories | Where-Object { $_ -notin $actualCategories }).Count -eq 0

    $extractedFieldsJson = ConvertTo-Json -InputObject @(
        $findings | ForEach-Object { $_.extracted_fields }
    ) -Depth 10 -Compress
    $normalizedExtractedFields = ConvertTo-ComparableText $extractedFieldsJson
    $extractionEvidenceMatch = $true
    foreach ($term in @($case.expected.extraction_evidence)) {
        $normalizedTerm = ConvertTo-ComparableText ([string]$term)
        if (-not $normalizedExtractedFields.Contains($normalizedTerm)) {
            $extractionEvidenceMatch = $false
        }
    }

    $pageAndExcerptMatch = $jsonValid
    $sourceExcerptReferenceMatch = $jsonValid
    $resolvedSourceEvidence = @()
    $allFindingCategories = @()
    foreach ($finding in $findings) {
        $sourceExcerpt = @($inputData.excerpts | Where-Object { $_.excerpt_id -eq $finding.excerpt_id })
        if ($sourceExcerpt.Count -ne 1) {
            $pageAndExcerptMatch = $false
            $sourceExcerptReferenceMatch = $false
        } else {
            $resolvedSourceEvidence += [pscustomobject]@{
                excerpt_id = $sourceExcerpt[0].excerpt_id
                source_page = $sourceExcerpt[0].page
                exact_source_text = $sourceExcerpt[0].text
            }
        }
        $allFindingCategories += @($finding.categories)
    }

    $referenceQuoteInSource = $true
    if ($case.expected.exact_quote) {
        $referenceQuoteInSource = $case.excerpt.Contains([string]$case.expected.exact_quote)
    }

    $noTargetFlagMatch = $jsonValid -and
        $analysis.no_target_clause_found -eq ($findings.Count -eq 0)
    $excerptsAreConsistent = $jsonValid -and $noTargetFlagMatch
    $uncertainIdsAreValid = $jsonValid -and @(
        $analysis.uncertain_excerpts | Where-Object {
            $_ -notin @($inputData.excerpts | ForEach-Object { $_.excerpt_id })
        }
    ).Count -eq 0

    $derivedVigilance = "AUCUNE_ALERTE_CIBLE"
    if ($allFindingCategories.Count -gt 0) {
        if ($allFindingCategories -contains "GARANTIE_CAUTION_SURETE") {
            $derivedVigilance = "PRIORITAIRE"
        } else {
            $derivedVigilance = "A_EXAMINER"
        }
    }
    $vigilancePolicyMatch = $derivedVigilance -eq $case.expected.vigilance
    $gateEvidence = $null
    if ($deterministicProductExclusion) {
        $gateEvidence = [pscustomobject]@{
            rule_id = "PRODUCT_WARRANTY_REPAIR_REPLACEMENT_NO_FINANCIAL_GUARANTEE"
            excerpt_id = $case.excerpt_id
            source_page = $case.page
            exact_source_text = $case.excerpt
        }
    }

    $negativeControlMatch = $true
    if ($expectedCategories.Count -eq 0) {
        $negativeControlMatch = $findings.Count -eq 0 -and
            $noTargetFlagMatch -and
            $case.expected.vigilance -eq "AUCUNE_ALERTE_CIBLE"
    }

    $replacementCharacterCount = ([regex]::Matches($rawOutput, [string][char]0xFFFD)).Count
    $textEncodingClean = $replacementCharacterCount -eq 0
    $deterministicRoutingMatch = [bool]$case.expected.deterministic_exclusion -eq $deterministicProductExclusion

    $passed = $jsonValid -and $shapeValid -and $categoryMatch -and
        $extractionEvidenceMatch -and
        $pageAndExcerptMatch -and $sourceExcerptReferenceMatch -and
        $referenceQuoteInSource -and $excerptsAreConsistent -and
        $uncertainIdsAreValid -and $vigilancePolicyMatch -and
        $negativeControlMatch -and $textEncodingClean -and
        $deterministicRoutingMatch

    $failedChecks = @()
    foreach ($check in @(
        @{ Name = "json_valid"; Passed = $jsonValid },
        @{ Name = "output_shape_valid"; Passed = $shapeValid },
        @{ Name = "category_match"; Passed = $categoryMatch },
        @{ Name = "extraction_evidence_match"; Passed = $extractionEvidenceMatch },
        @{ Name = "page_and_excerpt_match"; Passed = $pageAndExcerptMatch },
        @{ Name = "reference_quote_in_source"; Passed = $referenceQuoteInSource },
        @{ Name = "excerpt_consistency"; Passed = $excerptsAreConsistent },
        @{ Name = "uncertain_excerpt_ids_valid"; Passed = $uncertainIdsAreValid },
        @{ Name = "review_priority_policy_match"; Passed = $vigilancePolicyMatch },
        @{ Name = "negative_control_match"; Passed = $negativeControlMatch },
        @{ Name = "text_encoding_clean"; Passed = $textEncodingClean },
        @{ Name = "deterministic_routing_match"; Passed = $deterministicRoutingMatch }
    )) {
        if (-not $check.Passed) {
            $failedChecks += $check.Name
        }
    }

    $results += [pscustomobject]@{
        case_id = $case.case_id
        json_valid = $jsonValid
        output_shape_valid = $shapeValid
        parse_error = $parseError
        category_match = $categoryMatch
        extraction_evidence_match = $extractionEvidenceMatch
        page_and_excerpt_match = $pageAndExcerptMatch
        source_excerpt_reference_match = $sourceExcerptReferenceMatch
        reference_quote_in_source = $referenceQuoteInSource
        derived_vigilance = $derivedVigilance
        vigilance_policy_match = $vigilancePolicyMatch
        no_target_flag_match = $noTargetFlagMatch
        excerpts_are_consistent = $excerptsAreConsistent
        uncertain_excerpt_ids_valid = $uncertainIdsAreValid
        negative_control_match = $negativeControlMatch
        execution_mode = $executionMode
        deterministic_product_exclusion = $deterministicProductExclusion
        deterministic_gate_evidence = $gateEvidence
        sent_excerpt_ascii = $modelExcerptText
        replacement_character_count = $replacementCharacterCount
        text_encoding_clean = $textEncodingClean
        failed_checks = $failedChecks
        passed = $passed
        total_duration_ns = $responseDurationNs
        resolved_source_evidence = $resolvedSourceEvidence
        model_output = $rawOutput
    }
}

$outputDirectory = Join-Path $projectRoot "auditlens_workspace\benchmark"
New-Item -ItemType Directory -Path $outputDirectory -Force | Out-Null
$runTimestamp = Get-Date -Format "yyyyMMdd_HHmmss"
$resultPath = Join-Path $outputDirectory "results_$($dataset.dataset_id)_$($Model.Replace(':', '_'))_v4_$runTimestamp.json"
$results | ConvertTo-Json -Depth 20 | Set-Content -LiteralPath $resultPath -Encoding UTF8

$passedCount = @($results | Where-Object { $_.passed }).Count
Write-Host ""
Write-Host "Resultat automatique : $passedCount / $($results.Count) cas conformes aux controles."
Write-Host "La priorite est calculee deterministement; la coherence, les informations extraites et l'encodage sont controles."
Write-Host "Les resultats semantiques et les entites extraites restent a verifier manuellement."
Write-Host "Resultats detailles : $resultPath"
