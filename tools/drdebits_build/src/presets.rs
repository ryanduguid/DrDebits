// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Focused privacy, confidentiality and engagement-letter AI audit checklists
//! derived directly from `src/data/ai-vendor-assurance.yaml`.

use std::collections::BTreeMap;

use clap::{Args as ClapArgs, ValueEnum};

use crate::builder::{self, Sources};
use crate::error::Fail;
use crate::model::Row;
use crate::pyjson::{self, Json};

/// Framework-focused audit preset to extract from the vendor assurance register.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum Preset {
    /// Privacy Act 1988 APP 1.7-1.9 ADM transparency, APP 5/6/8/11 and TFN Rule checks.
    #[value(name = "app-1-7-adm")]
    App17Adm,
    /// APES 110 confidentiality (R114.1-R114.4), competence and technology reliance checks.
    #[value(name = "apes-110-confidentiality")]
    Apes110Confidentiality,
    /// TASA Code item 6, Code Determination ss 30/35/40 and TPB(GS) 55/2026 checks.
    #[value(name = "tpb-gs55-disclosure")]
    TpbGs55Disclosure,
    /// Non-legal draft client engagement-letter AI and ADM disclosure checklist and template.
    #[value(name = "engagement-clause")]
    EngagementClause,
}

/// Output format for `audit-checklist`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum Format {
    /// Human-readable Markdown report.
    Markdown,
    /// Machine-readable JSON report.
    Json,
}

/// Command-line arguments for `drdebits_build audit-checklist`.
#[derive(ClapArgs, Debug)]
pub struct Args {
    /// Which statutory or professional preset to emit.
    #[arg(long, value_enum)]
    pub preset: Preset,
    /// Output format (`markdown` or `json`).
    #[arg(long, value_enum, default_value_t = Format::Markdown)]
    pub format: Format,
}

/// One extracted vendor-assurance question bound to a preset.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChecklistItem {
    /// Vendor-assurance identifier (for example `VA-37`).
    pub id: String,
    /// Vendor-assurance section heading.
    pub section: String,
    /// Due-diligence question posed to the supplier or firm.
    pub question: String,
    /// Evidence expected to answer the question.
    pub evidence: String,
    /// Statutory, Code or professional obligation mapped to the item.
    pub obligation: String,
    /// Control action if the evidence is absent.
    pub if_absent: String,
}

/// Rendered audit checklist report for one preset.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChecklistReport {
    /// Stable CLI slug for the preset.
    pub preset: &'static str,
    /// Human-readable report title.
    pub title: &'static str,
    /// Scope and non-legal-advice notice for the report.
    pub scope_note: &'static str,
    /// Guide version read from `src/data/metadata.yaml`.
    pub guide_version: String,
    /// Key practitioner checks for the preset.
    pub guidance_points: Vec<&'static str>,
    /// Optional non-legal draft clause text (populated for `engagement-clause`).
    pub draft_clause: Option<&'static str>,
    /// Extracted vendor-assurance items in preset order.
    pub items: Vec<ChecklistItem>,
}

struct PresetSpec {
    slug: &'static str,
    title: &'static str,
    scope_note: &'static str,
    item_ids: &'static [&'static str],
    guidance_points: &'static [&'static str],
    draft_clause: Option<&'static str>,
}

const APP_1_7_SPEC: PresetSpec = PresetSpec {
    slug: "app-1-7-adm",
    title: "Privacy Act 1988 APP 1.7-1.9 ADM and privacy audit preset",
    scope_note: "Structured practitioner triage checklist only; not legal advice. Confirm APP entity status and legal conclusions with the firm's authorised privacy lead.",
    item_ids: &[
        "VA-05", "VA-06", "VA-08", "VA-09", "VA-10", "VA-11", "VA-37", "VA-54",
    ],
    guidance_points: &[
        "Determine APP entity coverage under Privacy Act 1988 ss 6D ($3,000,000 turnover test and exceptions), 6E(1A) (AML/CTF reporting entity activities) and 6EA (opt-in).",
        "From 10 December 2026, assess under APP 1.7 and 1.9 whether the firm arranged for a computer program using personal information to make, or do a thing substantially and directly related to making, a decision reasonably expected to significantly affect an individual's rights or interests.",
        "Where APP 1.7 applies, record APP 1.8 privacy-policy disclosures: kinds of personal information used, kinds of decisions made solely by the program and kinds of decisions where it performs a substantially and directly related step.",
        "Confirm pre-persistence TFN and banking-identifier masking (Privacy (Tax File Number) Rule 2015) and APP 8 cross-border disclosure controls before client data enters any model or connector.",
    ],
    draft_clause: None,
};

const APES_110_SPEC: PresetSpec = PresetSpec {
    slug: "apes-110-confidentiality",
    title: "APES 110 confidentiality and technology reliance audit preset",
    scope_note: "Maps DrDebits vendor controls to APES 110 (July 2025 compilation) and the APESB Technical Alert (31 October 2025). Verify operative text directly at apesb.org.au.",
    item_ids: &["VA-03", "VA-05", "VA-07", "VA-13", "VA-36", "VA-52"],
    guidance_points: &[
        "Verify contractual non-training and subprocessor restrictions across the complete data lifecycle (APES 110 R114.1, R114.2, AUST R114.3, R114.4).",
        "Confirm deterministic code calculation versus model-generated arithmetic and independent reperformance (APES 110 R220.8, 220.8 A1, R320.11, 320.11 A1).",
        "Confirm role-based competence training on documented tool limitations and failure modes (APES 110 R113.1-R113.3; APES 320 para 4.30(b), 4.31(f)).",
        "Disable or disclose fallback model providers before client data is sent; never present unreviewed AI output as reviewed or approved (APES 110 R111.1-R111.3; APESB Technical Alert 31 October 2025).",
    ],
    draft_clause: None,
};

const TPB_GS55_SPEC: PresetSpec = PresetSpec {
    slug: "tpb-gs55-disclosure",
    title: "TPB(GS) 55/2026 and TASA Code AI governance audit preset",
    scope_note: "Maps DrDebits controls to TASA Code items 6, 7 and 10, Code Determination ss 30, 35 and 40, and TPB(GS) 55/2026. Confirm current TPB guidance before reliance.",
    item_ids: &[
        "VA-01", "VA-02", "VA-05", "VA-06", "VA-07", "VA-09", "VA-11", "VA-12", "VA-15", "VA-39",
        "VA-41", "VA-43", "VA-44", "VA-45", "VA-46", "VA-52",
    ],
    guidance_points: &[
        "Obtain informed client permission before disclosing client information to a third-party AI tool, unless a legal duty requires disclosure (TASA Code item 6; TPB(GS) 55/2026 paras 21 and 23).",
        "Document due diligence over storage locations, subcontractors, training prohibitions, workspace sharing and meeting recording consent (TPB(GS) 55/2026 paras 8, 9 and 25).",
        "Keep connectors read-only by default, require per-user sign-in and retain auditable verification records for at least 5 years (Code Determination ss 30, 35 and 40; TPB(GS) 55/2026 paras 6 and 16).",
    ],
    draft_clause: None,
};

const ENGAGEMENT_CLAUSE_DRAFT: &str = "\
DRAFT FOR PRACTITIONER AND LEGAL REVIEW — NOT LEGAL ADVICE

Use of artificial intelligence and technology tools

1. Scope of use: [Firm Name] may use approved artificial intelligence and software tools ([AI Tool / Vendor Name]) to assist with drafting, research, document extraction and reconciliation support for your engagement. A qualified practitioner reviews and remains responsible for all professional work and advice (TASA Code item 7 and, where applicable, APES 110 R113.1-R113.3 and the APESB Technical Alert of 31 October 2025).
2. Recipients, locations and training: Where client information is processed by [AI Tool / Vendor Name] and its subprocessors ([Subprocessors / Recipients]), processing and storage occur in [Processing & Storage Countries]. Under our current vendor terms, your information is [not used / describe exact contract position] to train or improve external models and is retained for [Retention Period] before deletion, subject to statutory record-keeping duties (TASA Code item 6; TPB(GS) 55/2026 paras 9, 21 and 23; Code Determination s 30; and, where applicable, APES 110 R114.1).
3. Privacy and automated-decision transparency: Personal information is handled under our privacy policy at [Privacy Policy URL] (Privacy Act 1988 APP 5, APP 6 and APP 8, where applicable). Where APP 1.7 to 1.9 apply to our firm from 10 December 2026, our privacy policy sets out the kinds of personal information used in computer programs and any covered automated or assisted decisions (APP 1.8).
4. Prior permission and withdrawal: We will only process client information through the approved third-party AI tools above with your separately recorded informed permission (or where disclosure is required by a legal duty). You may withhold or withdraw permission at any time by writing to [Contact Email], in which case we will handle your engagement without those third-party tools or agree alternative terms.";

const ENGAGEMENT_SPEC: PresetSpec = PresetSpec {
    slug: "engagement-clause",
    title: "Draft client engagement-letter AI and ADM disclosure template",
    scope_note: "Starting draft only; not legal advice. Complete every bracketed placeholder from verified vendor contracts and have an authorised practitioner and legal adviser approve wording before issuing to clients.",
    item_ids: &[
        "VA-03", "VA-05", "VA-06", "VA-07", "VA-09", "VA-11", "VA-17", "VA-37", "VA-52",
    ],
    guidance_points: &[
        "Replace every bracketed field using verified vendor contract terms (VA-05 to VA-09 and VA-52), never marketing summaries.",
        "Confirm human practitioner supervision and deterministic calculation controls (VA-03, VA-17) and whether APP 1.7-1.9 apply before adopting clause 3 (VA-37).",
        "Obtain and record separate informed client permission before entering client information into any third-party AI system (VA-11; TASA Code item 6; TPB(GS) 55/2026 para 23).",
    ],
    draft_clause: Some(ENGAGEMENT_CLAUSE_DRAFT),
};

fn spec_for(preset: Preset) -> &'static PresetSpec {
    match preset {
        Preset::App17Adm => &APP_1_7_SPEC,
        Preset::Apes110Confidentiality => &APES_110_SPEC,
        Preset::TpbGs55Disclosure => &TPB_GS55_SPEC,
        Preset::EngagementClause => &ENGAGEMENT_SPEC,
    }
}

fn item_from_row(row: &Row) -> ChecklistItem {
    ChecklistItem {
        id: row.get("id").to_string(),
        section: row.get("section").to_string(),
        question: row.get("question").to_string(),
        evidence: row.get("evidence").to_string(),
        obligation: row.get("obligation").to_string(),
        if_absent: row.get("if_absent").to_string(),
    }
}

/// Extract one preset's checklist items directly from loaded DrDebits sources.
pub fn build_checklist(sources: &Sources, preset: Preset) -> Result<ChecklistReport, Fail> {
    let spec = spec_for(preset);
    let by_id: BTreeMap<&str, &Row> = sources
        .vendor
        .entries
        .iter()
        .map(|row| (row.get("id"), row))
        .collect();
    let mut items = Vec::with_capacity(spec.item_ids.len());
    for id in spec.item_ids {
        let Some(row) = by_id.get(id) else {
            return Err(Fail::Model(format!(
                "audit-checklist preset '{}' references missing vendor assurance entry {id}",
                spec.slug
            )));
        };
        items.push(item_from_row(row));
    }
    Ok(ChecklistReport {
        preset: spec.slug,
        title: spec.title,
        scope_note: spec.scope_note,
        guide_version: sources.meta("guide_version").to_string(),
        guidance_points: spec.guidance_points.to_vec(),
        draft_clause: spec.draft_clause,
        items,
    })
}

/// Render a preset checklist as human-readable Markdown.
pub fn render_markdown(report: &ChecklistReport) -> String {
    use std::fmt::Write as _;

    let mut out = format!(
        "# {}\n\nDrDebits `{}` — preset `{}`.\n\n> {}\n\n## Key checks\n\n",
        report.title, report.guide_version, report.preset, report.scope_note
    );
    for point in &report.guidance_points {
        let _ = writeln!(out, "- {point}");
    }
    if let Some(clause) = report.draft_clause {
        out.push_str("\n## Draft engagement-letter wording\n\n```text\n");
        out.push_str(clause);
        out.push_str("\n```\n");
    }
    out.push_str("\n## Mapped vendor-assurance controls\n\n");
    out.push_str("| ID | Section | Question | Evidence | Obligation | If absent |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- |\n");
    let cell = |s: &str| s.replace('|', "\\|");
    for item in &report.items {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} |",
            cell(&item.id),
            cell(&item.section),
            cell(&item.question),
            cell(&item.evidence),
            cell(&item.obligation),
            cell(&item.if_absent)
        );
    }
    out
}

/// Render a preset checklist as canonical JSON.
pub fn render_json(report: &ChecklistReport) -> String {
    let items: Vec<Json> = report
        .items
        .iter()
        .map(|item| {
            Json::Object(vec![
                ("id".into(), Json::str_obj(&item.id)),
                ("section".into(), Json::str_obj(&item.section)),
                ("question".into(), Json::str_obj(&item.question)),
                ("evidence".into(), Json::str_obj(&item.evidence)),
                ("obligation".into(), Json::str_obj(&item.obligation)),
                ("if_absent".into(), Json::str_obj(&item.if_absent)),
            ])
        })
        .collect();
    let guidance: Vec<Json> = report
        .guidance_points
        .iter()
        .map(|p| Json::str_obj(p))
        .collect();
    let draft = report.draft_clause.map_or(Json::Null, Json::str_obj);
    let doc = Json::Object(vec![
        ("preset".into(), Json::str_obj(report.preset)),
        ("title".into(), Json::str_obj(report.title)),
        ("guide_version".into(), Json::str_obj(&report.guide_version)),
        ("scope_note".into(), Json::str_obj(report.scope_note)),
        ("guidance_points".into(), Json::Array(guidance)),
        ("draft_clause".into(), draft),
        ("items".into(), Json::Array(items)),
    ]);
    format!("{}\n", pyjson::dumps(&doc, false))
}

/// CLI entrypoint for `drdebits_build audit-checklist`.
pub fn main(root: Option<&str>, args: Args) -> u8 {
    let result = (|| -> Result<String, Fail> {
        let root_path = crate::root_for(root)?;
        let sources = builder::load_sources(&root_path)?;
        let report = build_checklist(&sources, args.preset)?;
        Ok(match args.format {
            Format::Markdown => render_markdown(&report),
            Format::Json => render_json(&report),
        })
    })();
    match result {
        Ok(rendered) => {
            crate::stdio::print(rendered.trim_end_matches('\n'));
            0
        }
        Err(error) => {
            errln!("audit-checklist: {error}");
            1
        }
    }
}
