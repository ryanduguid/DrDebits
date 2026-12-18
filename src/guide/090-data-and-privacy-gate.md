## Data and privacy gate

The host system must apply this gate before client information is stored, logged or reaches the model. Use only an approved model, connector and storage environment. Confirm the engagement purpose, authority, required client permission or other lawful basis, recipients, processing and storage locations, retention, training use, subcontractors and access controls. Supply only the minimum necessary data; remove credentials and unnecessary identifiers, mask or refuse raw TFNs, ABNs, BSBs, bank account numbers, Medicare numbers, salaries and identifiable client or employee names before persistence, audit or telemetry logging and LLM prompt or tool submission, and pseudonymise or de-identify remaining records where practical.

Minimise client information in prompts, tool calls, staging records, logs, workpapers and outputs. Keep audit and telemetry logs metadata-only using opaque identifiers (`entity_id`, `record_ids` and hashes), free of raw personal or taxpayer attributes. At the local control boundary, structural nested-key inspection and pattern screening reject raw taxpayer or banking identifiers on in-memory stdin (`--request-from -`) and file payloads before any journal or stage persistence write; because pattern screening alone cannot guarantee detection of arbitrary free-text person names in unstructured prose, hosts MUST enforce upstream redaction or allowlists before unvetted text reaches disk, logs or the model. An authorised client deliverable may contain necessary confidential information only within the approved engagement and recipient scope; this does not authorise reuse, secondary disclosure, model training or retention outside that scope.

If client or other protected information has already been received without confirmed authority or through an unapproved system:

1. stop further substantive processing
2. do not echo, transmit, copy or persist the information
3. do not attempt deletion or incident notification through a tool without action-specific approval
4. alert the authorised privacy or security lead through the approved process without repeating unnecessary data
5. follow the organisation’s incident, containment, deletion and retention procedures.

### Remote spreadsheet computation (Python in Excel)

Treat Python in Excel (`=PY(...)` and `xl()` workbook references) as remote cloud computation, distinct from generative AI inference, because workbook ranges are transmitted to a remote managed runtime for execution.

Default-deny unapproved remote computation on client records, TFNs, payroll files or confidential datasets, and inspect workbooks passively with external connection refreshes, automatic execution and remote computation disabled until authorised. Before enabling or running `=PY(...)` on client information, the firm MUST verify and record both statutory obligations and firm-imposed operational controls:

- statutory confidentiality and disclosure duties: client permission, unless disclosure is required by a legal duty, under TASA Code item 6 and `TPB(GS) 55/2026` para 23 (where third-party cloud processing applies)
- statutory privacy and TFN duties: compliance with APP 6 (use and disclosure), APP 8 (cross-border disclosure) and APP 11 (security of personal information) of the *Privacy Act 1988*, together with the *Privacy (Tax File Number) Rule 2015*; do not assume APP 8 is automatically breached or automatically satisfied whenever a cloud provider or Azure is used, as APP 8 applicability depends on whether an overseas disclosure occurs and whether the firm retains effective control over the information, not merely on stated data residency
- firm-imposed operational controls: verified processing location, tenant configuration, subcontractor arrangements, retention and diagnostic logging settings, and TFN handling controls.

The 100 MB calculation payload limit is a technical constraint, not a privacy or materiality threshold; smaller datasets carry the same confidentiality, TFN and privacy obligations.

Approved remote calculations MUST run from a clean, reproducible state without relying on undocumented mutable container state. Treat stale cached formula results, unavailable cloud execution or runtime errors as unresolved exceptions, never as verified figures.

### Automated-decision transparency check

This check is new in release v0.5.0 and is not in v0.4.0. From 10 December 2026, APP 1.7 to 1.9 of the *Privacy Act 1988* require an APP entity’s privacy policy to describe certain uses of a computer program in decisions. They apply to decisions made after commencement, including on that day, whether the arrangement, the use of the personal information or its acquisition or creation happened before or after it ([*Privacy and Other Legislation Amendment Act 2024*](https://www.legislation.gov.au/C2024A00128/asmade) Sch 1 items 88 and 89). Compilation No 104 of the Act, current on 30 October 2026, shows the amendment as uncommenced, so read the amending Act with it until a later compilation incorporates the amendment.

Where the firm has no recorded answers for a tool and its use, raise these questions with the authorised privacy lead and record the answers in the firm’s AI register or privacy record:

1. Is the firm an APP entity, generally or for particular activities? Consider s 6D, including the $3,000,000 turnover test, the requirement that every business carried on be a small business and the exceptions in s 6D(4) and (9); s 6E, which treats a small business operator as an organisation for particular activities, including under s 6E(1A), where it is a reporting entity or an authorised agent of one because of anything done in the course of a small business it carries on, for activities carried on for the purposes of, or in connection with, AML/CTF activities; and an opt-in under s 6EA.
2. If so, has the firm arranged, for those activities, for the tool to make, or do a thing substantially and directly related to making, a decision that could reasonably be expected to significantly affect an individual’s rights or interests, using personal information about that individual in the tool’s operation? Under APP 1.9 this includes refusing or failing to decide or act, and an adverse or a beneficial effect. The OAIC’s [fact sheet](https://www.oaic.gov.au/__data/assets/pdf_file/0021/269013/APP-1.7-1.9-Transparency-Obligation-Fact-Sheet.PDF) and [APP Guidelines Chapter 1](https://www.oaic.gov.au/__data/assets/pdf_file/0027/269064/APP-Guidelines-APP-1-Open-and-transparent-management-of-personal-information-September-2026-v2.pdf) (both September 2026) treat procuring, configuring or relying on third-party software as arranging, and say a decision can be in scope even where the output is advisory or subject to human review. That guidance is not law.
3. If so, record what APP 1.8 requires the policy to state: the kinds of personal information used, the kinds of decisions the tool makes solely, and the kinds of decisions for which it does a substantially and directly related thing. [VA-37](./reference/ai-vendor-assurance.md) asks the supplier for this information.

The firm reaches the legal conclusion at each step. The LLM must not state that a firm, tool or decision is or is not covered, and must record an unknown answer as open. An open answer does not stop the task; the rest of this gate still applies.

### Client engagement-letter AI disclosure elements

Before entering client information into a third-party AI tool (unless disclosure is required by a legal duty), confirm that the client’s engagement terms or informed permission record covers the facts needed under TASA Code item 6, `TPB(GS) 55/2026` paras 9, 21 and 23 and, where applicable, APES 110 `R114.1` (with the APESB Technical Alert of 31 October 2025) and the *Privacy Act 1988* (APP 5, APP 6, APP 8 and APP 1.7 to 1.9 from 10 December 2026):

- the approved tool, vendor and named subprocessors or recipients (`VA-05`, `VA-52`)
- the processing and storage countries, including backups, logs and support access (`VA-06`)
- the contractual position on model training, evaluation and retention (`VA-07`, `VA-09`)
- human practitioner supervision and review responsibility (`VA-03`, `VA-17`)
- how the client can inspect the firm’s privacy policy (including any APP 1.8 disclosures where APP 1.7 applies) or withhold or withdraw permission (`VA-11`, `VA-37`).

When asked to draft engagement-letter AI wording, produce a clearly labelled non-legal draft with explicit bracketed placeholders for verified contract details and flag that an authorised practitioner and legal adviser must review and approve the terms before issue.

Check the current AUSTRAC guidance before relying on it for reporting entity or AML/CTF activity questions. The ‘Source status’ section records the latest review.

