param(
    [string]$Model = "qwen2.5:3b"
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot
$datasetPath = Join-Path $projectRoot "testdata\reference_contracts_v2.json"
$timestamp = Get-Date -Format "yyyyMMdd_HHmmss_fff"
$runWorkspace = Join-Path $projectRoot "auditlens_workspace\benchmark\rust_$timestamp"
$reportsDirectory = Join-Path $runWorkspace "reports"
$inputDirectory = Join-Path $runWorkspace "input"

if (-not (Test-Path -LiteralPath $datasetPath -PathType Leaf)) {
    throw "Jeu de reference introuvable : $datasetPath"
}

$dataset = Get-Content -Raw -Encoding UTF8 -LiteralPath $datasetPath | ConvertFrom-Json
$previousWorkspace = $env:AUDITLENS_WORKSPACE
$previousModel = $env:AUDITLENS_MODEL
$results = @()
$locationPushed = $false

try {
    New-Item -ItemType Directory -Path $inputDirectory -Force | Out-Null
    $env:AUDITLENS_WORKSPACE = $runWorkspace
    $env:AUDITLENS_MODEL = $Model
    Push-Location -LiteralPath $projectRoot
    $locationPushed = $true

    foreach ($case in $dataset.cases) {
        Write-Host "Analyse Rust de $($case.case_id) avec $Model..."
        $sourcePath = Join-Path $inputDirectory "$($case.case_id).txt"
        $pagePrefix = ([string][char]0x0C) * ($case.page - 1)
        [System.IO.File]::WriteAllText(
            $sourcePath,
            $pagePrefix + [string]$case.excerpt,
            (New-Object System.Text.UTF8Encoding($false))
        )

        $output = & cargo run --quiet --manifest-path (Join-Path $projectRoot "Cargo.toml") -- analyze $sourcePath 2>&1
        if ($LASTEXITCODE -ne 0) {
            throw "Echec de la commande Rust pour $($case.case_id) : $($output -join "`n")"
        }

        $reportFile = Get-ChildItem -LiteralPath $reportsDirectory -Filter "*.json" |
            Sort-Object LastWriteTimeUtc -Descending |
            Select-Object -First 1
        if ($null -eq $reportFile) {
            throw "Rapport Rust absent pour $($case.case_id)."
        }
        $report = Get-Content -Raw -Encoding UTF8 -LiteralPath $reportFile.FullName | ConvertFrom-Json

        $expectedCategories = @($case.expected.clause_categories | Sort-Object -Unique)
        $actualCategories = @(
            $report.findings |
                ForEach-Object { $_.categories } |
                Sort-Object -Unique
        )
        $categoryMatch = $expectedCategories.Count -eq $actualCategories.Count -and
            @($expectedCategories | Where-Object { $_ -notin $actualCategories }).Count -eq 0
        $sourceHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $sourcePath).Hash.ToLowerInvariant()
        $sourceHashMatch = $report.document.sha256 -eq $sourceHash
        $noTargetMatch = $report.no_target_clause_found -eq ($expectedCategories.Count -eq 0)
        $expectedMode = if ($case.expected.deterministic_exclusion) {
            "deterministic_product_exclusion"
        } else {
            "ollama_generate"
        }
        $executionModeMatch = @(
            $report.executions | Where-Object { $_.mode -eq $expectedMode }
        ).Count -eq 1
        $unreviewedExcerptCount = @($report.unreviewed_excerpt_ids).Count
        $modelDurations = @(
            $report.executions |
                Where-Object { $null -ne $_.total_duration_ns } |
                ForEach-Object { [long]$_.total_duration_ns }
        )
        $modelDurationNs = 0L
        if ($modelDurations.Count -gt 0) {
            $modelDurationNs = ($modelDurations | Measure-Object -Sum).Sum
        }
        $sourceEvidenceMatch = $true
        if ($expectedCategories.Count -gt 0) {
            $sourceEvidenceMatch = @(
                $report.source_excerpts | Where-Object {
                    $_.exact_source_text -ceq [string]$case.excerpt -and
                    $_.crossref_id -match ('-P{0:D4}-E{1:D4}$' -f $case.page, 1)
                }
            ).Count -gt 0
        } elseif ($case.expected.deterministic_exclusion) {
            $sourceEvidenceMatch = @(
                $report.source_excerpts | Where-Object {
                    $_.exact_source_text -ceq [string]$case.excerpt -and
                    $_.crossref_id -match ('-P{0:D4}-E{1:D4}$' -f $case.page, 1)
                }
            ).Count -eq 1
        }
        $passed = $categoryMatch -and $sourceHashMatch -and $noTargetMatch -and
            $executionModeMatch -and $sourceEvidenceMatch -and
            $unreviewedExcerptCount -eq 0

        $results += [pscustomobject]@{
            case_id = $case.case_id
            passed = $passed
            category_match = $categoryMatch
            source_hash_match = $sourceHashMatch
            no_target_flag_match = $noTargetMatch
            source_evidence_match = $sourceEvidenceMatch
            execution_mode_match = $executionModeMatch
            unreviewed_excerpt_count = $unreviewedExcerptCount
            model_call_count = $modelDurations.Count
            model_duration_ns = $modelDurationNs
            expected_categories = $expectedCategories
            actual_categories = $actualCategories
            report_path = $reportFile.FullName
        }
    }

    $passedCount = @($results | Where-Object { $_.passed }).Count
    $summary = [pscustomobject]@{
        dataset_id = $dataset.dataset_id
        model = $Model
        run_at = (Get-Date).ToString("o")
        passed = $passedCount
        total = $results.Count
        total_model_call_count = ($results | Measure-Object -Property model_call_count -Sum).Sum
        total_model_duration_ns = ($results | Measure-Object -Property model_duration_ns -Sum).Sum
        total_unreviewed_excerpt_count = ($results | Measure-Object -Property unreviewed_excerpt_count -Sum).Sum
        results = $results
    }
    $summaryPath = Join-Path $runWorkspace "summary.json"
    $summary | ConvertTo-Json -Depth 20 |
        Set-Content -LiteralPath $summaryPath -Encoding UTF8

    Write-Host ""
    Write-Host "Recette Rust : $passedCount / $($results.Count) cas conformes aux controles."
    Write-Host "Rapports et synthese : $runWorkspace"
    if ($passedCount -ne $results.Count) {
        throw "Un ou plusieurs cas de reference ont echoue. Examiner summary.json et les rapports associes."
    }
}
finally {
    if ($locationPushed) {
        Pop-Location
    }
    if ($null -eq $previousWorkspace) {
        Remove-Item Env:AUDITLENS_WORKSPACE -ErrorAction SilentlyContinue
    } else {
        $env:AUDITLENS_WORKSPACE = $previousWorkspace
    }
    if ($null -eq $previousModel) {
        Remove-Item Env:AUDITLENS_MODEL -ErrorAction SilentlyContinue
    } else {
        $env:AUDITLENS_MODEL = $previousModel
    }
}
